//! Web results: browser history and bookmarks, synced and ranked.

use crate::*;

/// Unified web search over bookmarks and/or history. `scope` is one of
/// "all" | "bookmarks" | "history"; results are tagged and merged by score.
#[tauri::command]
pub(crate) async fn search_web(
    state: State<'_, AppState>,
    query: String,
    scope: Option<String>,
    limit: Option<usize>,
) -> Result<Vec<serde_json::Value>, String> {
    let scope = scope.unwrap_or_else(|| "all".into());
    let limit = limit.unwrap_or(40);
    let qvec = if query.trim().is_empty() {
        None
    } else {
        match state.embedder.try_lock() {
            Ok(mut g) => g.as_mut().and_then(|e| e.embed_query(&query).ok()),
            Err(_) => None,
        }
    };
    let Some(conn) = take_state_search_conn(&state).await else {
        return Ok(Vec::new()); // superseded; the frontend drops stale answers
    };
    let store = state.store.lock().unwrap();
    rank_web(&conn, &store, &query, qvec.as_deref(), &scope, limit).map_err(err_str)
}

/// At most this many web hits found by meaning alone, and only when no hit
/// shares a word with the query. e5-small cannot tell a related bookmark
/// from an unrelated one by similarity on short titles (measured with
/// `examples/verify_web_floor.rs`: related median 0.844, unrelated up to
/// 0.854), so these are few, last, and labelled "maybe related".
pub(crate) const WEB_FUZZY_MAX: usize = 3;

/// Bookmark and history hits as the palette ranks them (`scope`: "all",
/// "bookmarks" or "history"). Shared with the MCP server.
pub(crate) fn rank_web(
    conn: &magpie_core::rusqlite::Connection,
    store: &VectorStore,
    query: &str,
    qvec: Option<&[f32]>,
    scope: &str,
    limit: usize,
) -> Result<Vec<serde_json::Value>> {
    let fb = magpie_core::frecency::factors(conn, "bookmark", unix_now()).unwrap_or_default();
    let fh = magpie_core::frecency::factors(conn, "history", unix_now()).unwrap_or_default();
    let mut out: Vec<(f32, bool, serde_json::Value)> = Vec::new(); // (score, fuzzy, hit)
    if scope != "history" {
        for b in search::search_bookmarks(conn, store, query, qvec, limit)? {
            // curated bookmarks get a small edge over raw history at a tie;
            // frecency nudges the ones the user actually reopens
            let bonus = 0.01 * fb.get(&b.url).copied().unwrap_or(0.0);
            let mut v = serde_json::to_value(&b)?;
            v["kind"] = json!("bookmark");
            out.push((b.score + 0.05 + bonus, b.fuzzy, v));
        }
    }
    if scope != "bookmarks" {
        for h in search::search_history(conn, store, query, qvec, limit)? {
            let bonus = 0.01 * fh.get(&h.url).copied().unwrap_or(0.0);
            let mut v = serde_json::to_value(&h)?;
            v["kind"] = json!("history");
            out.push((h.score + bonus, h.fuzzy, v));
        }
    }
    out.sort_by(|a, b| b.0.total_cmp(&a.0));
    let cap = if out.iter().any(|(_, fuzzy, _)| !fuzzy) {
        out.retain(|(_, fuzzy, _)| !fuzzy);
        limit
    } else {
        limit.min(WEB_FUZZY_MAX)
    };
    Ok(out.into_iter().take(cap).map(|(_, _, v)| v).collect())
}

/// Re-read every browser's bookmark and history store and refresh vectors.
pub(crate) fn spawn_bookmark_sync(app: AppHandle) {
    let state = app.state::<AppState>();
    let embedder = state.embedder.clone();
    let db_path = state.db_path.clone();
    tauri::async_runtime::spawn(async move {
        let outcome = tokio::task::spawn_blocking(move || -> Result<serde_json::Value> {
            let conn = db::open(&db_path)?;
            let report = bookmarks::sync_bookmarks(&conn)?;
            let hist_report = history::sync_history(&conn)?;
            let embedded = match embedder.try_lock() {
                Ok(mut guard) => match guard.as_mut() {
                    Some(e) => {
                        let b = bookmarks::embed_pending_bookmarks(&conn, e, |_, _| {})?;
                        let h = history::embed_pending_history(&conn, e, |_, _| {})?;
                        b + h
                    }
                    None => 0, // model not ready; catch-up covers it
                },
                Err(_) => 0, // busy embedding elsewhere; next sync catches up
            };
            Ok(json!({ "report": report, "history": hist_report, "embedded": embedded }))
        })
        .await;
        match outcome {
            Ok(Ok(v)) => {
                {
                    let state = app.state::<AppState>();
                    reload_store(&state.db_path, &state.store);
                }
                let _ = app.emit("bookmarks-done", v);
            }
            Ok(Err(e)) => {
                log::warn!("bookmark sync failed: {e:#}");
                let _ = app.emit("bookmarks-error", e.to_string());
            }
            Err(e) => {
                log::warn!("bookmark sync task panicked: {e}");
                let _ = app.emit("bookmarks-error", e.to_string());
            }
        }
    });
}

/// The browsers the Web tab reads, with how many bookmarks and history pages
/// each contributed, most first (Settings › Web).
#[tauri::command(async)]
pub(crate) fn web_sources(state: State<'_, AppState>) -> Result<Vec<serde_json::Value>, String> {
    let conn = db::open(&state.db_path).map_err(err_str)?;
    let mut stmt = conn
        .prepare(
            "SELECT browser, SUM(b), SUM(h) FROM (
                 SELECT browser, COUNT(*) AS b, 0 AS h FROM bookmarks GROUP BY browser
                 UNION ALL
                 SELECT browser, 0, COUNT(*) FROM history GROUP BY browser)
             GROUP BY browser ORDER BY SUM(b) + SUM(h) DESC, browser",
        )
        .map_err(err_str)?;
    let rows = stmt
        .query_map([], |r| {
            Ok(json!({
                "browser": r.get::<_, String>(0)?,
                "bookmarks": r.get::<_, i64>(1)?,
                "history": r.get::<_, i64>(2)?,
            }))
        })
        .map_err(err_str)?;
    rows.collect::<Result<Vec<_>, _>>().map_err(err_str)
}

#[tauri::command]
pub(crate) fn sync_bookmarks_now(app: AppHandle) -> Result<(), String> {
    spawn_bookmark_sync(app);
    Ok(())
}

#[cfg(test)]
mod web_rank_tests {
    use super::*;

    /// issue #5: with three unrelated bookmarks every query used to list all
    /// three. Meaning-only hits now show only when nothing shares a word
    /// with the query, at most WEB_FUZZY_MAX of them.
    #[test]
    fn web_shows_meaning_only_hits_only_without_keyword_hits() {
        let conn = db::open_in_memory().expect("in-memory db");
        let mut values = Vec::new();
        for i in 1..=5 {
            values.push(format!("({i}, 'https://site{i}.example/', 'Page number {i}', '', 'chrome', 1)"));
        }
        values.push("(6, 'https://www.bilibili.com/', 'bilibili', '', 'chrome', 1)".into());
        conn.execute_batch(&format!(
            "INSERT INTO bookmarks (id, url, title, folder, browser, added_at) VALUES {};",
            values.join(",")
        ))
        .unwrap();
        let mut store = VectorStore::empty();
        store.bookmarks = (1..=6).map(|id| (id, vec![1.0, 0.0])).collect();
        let q = [1.0f32, 0.0];
        let urls = |hits: &[serde_json::Value]| -> Vec<String> {
            hits.iter().map(|h| h["url"].as_str().unwrap().to_string()).collect()
        };

        // a keyword hit exists: it is the whole list
        let hits = rank_web(&conn, &store, "bili", Some(&q), "all", 40).unwrap();
        assert_eq!(urls(&hits), vec!["https://www.bilibili.com/"]);
        assert_eq!(hits[0]["fuzzy"], false);
        assert_eq!(hits[0]["browsers"], json!(["chrome"]));

        // nothing shares a word: a few meaning-only hits, marked
        let hits = rank_web(&conn, &store, "zzqx", Some(&q), "all", 40).unwrap();
        assert_eq!(hits.len(), WEB_FUZZY_MAX);
        assert!(hits.iter().all(|h| h["fuzzy"] == true));

        // and without the model, nothing at all
        assert!(rank_web(&conn, &store, "zzqx", None, "all", 40).unwrap().is_empty());
    }
}

