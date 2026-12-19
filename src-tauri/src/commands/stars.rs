//! GitHub stars: the token, syncing them, and searching them.

use crate::*;

#[tauri::command]
pub(crate) async fn search_stars(
    state: State<'_, AppState>,
    query: String,
    sort: Option<search::RepoSort>,
    limit: Option<usize>,
) -> Result<Vec<SearchResult>, String> {
    let sort = sort.unwrap_or(search::RepoSort::Relevance);
    let limit = limit.unwrap_or(30).min(100);
    let qvec = if query.trim().is_empty() {
        None
    } else {
        let emb = state.embedder.clone();
        let q = query.clone();
        // try_lock: while a bulk embed pass holds the model, degrade to
        // keyword-only instead of stalling every keystroke behind the lock
        tokio::task::spawn_blocking(move || {
            emb.try_lock()
                .ok()
                .and_then(|mut guard| guard.as_mut().map(|e| e.embed_query(&q)))
        })
        .await
        .map_err(err_str)?
        .transpose()
        .map_err(err_str)?
    };
    let Some(conn) = take_state_search_conn(&state).await else {
        return Ok(Vec::new()); // superseded; the frontend drops stale answers
    };
    let store = state.store.lock().unwrap();
    rank_stars(&conn, &store, &query, qvec.as_deref(), sort, limit).map_err(err_str)
}

/// Repo hits as the palette ranks them: hybrid search, then a frecency edge
/// for repos the user actually opens (relevance sort only). Shared with the
/// MCP server so an assistant sees the same order the user does.
pub(crate) fn rank_stars(
    conn: &magpie_core::rusqlite::Connection,
    store: &VectorStore,
    query: &str,
    qvec: Option<&[f32]>,
    sort: search::RepoSort,
    limit: usize,
) -> Result<Vec<SearchResult>> {
    let mut hits = search::search(conn, store, query, qvec, sort, limit)?;
    if matches!(sort, search::RepoSort::Relevance) {
        let f = magpie_core::frecency::factors(conn, "repo", unix_now())?;
        magpie_core::frecency::boost(
            &mut hits,
            &f,
            0.01,
            |h| h.repo.id.to_string(),
            |h| h.score,
            |h, s| h.score = s,
        );
    }
    Ok(hits)
}

#[tauri::command]
pub(crate) async fn set_token(
    app: AppHandle,
    state: State<'_, AppState>,
    token: String,
) -> Result<String, String> {
    let client = GithubClient::new(&token).map_err(err_str)?;
    let login = client.viewer_login().await.map_err(err_str)?;
    {
        let conn = state.db.lock().await;
        db::meta_set(&conn, "token", token.trim()).map_err(err_str)?;
        db::meta_set(&conn, "username", &login).map_err(err_str)?;
        db::set_token_rejected(&conn, false).map_err(err_str)?;
    }
    // first token → kick off initial sync immediately
    spawn_sync(app);
    Ok(login)
}

/// Forget the GitHub token and everything synced with it (issue #6).
#[tauri::command]
pub(crate) async fn disconnect_github(state: State<'_, AppState>) -> Result<(), String> {
    // hold the sync flag while forgetting: a sync that started in between
    // would have read the old token and written the stars back
    if state.sync_running.swap(true, Ordering::SeqCst) {
        return Err("sync is running; try again when it finishes".into());
    }
    let forgotten = {
        let mut conn = state.db.lock().await;
        db::forget_github(&mut conn).map_err(err_str)
    };
    state.sync_running.store(false, Ordering::SeqCst);
    forgotten?;
    reload_store(&state.db_path, &state.store);
    log::info!("github disconnected");
    Ok(())
}

#[tauri::command]
pub(crate) fn start_sync(app: AppHandle) -> Result<(), String> {
    spawn_sync(app);
    Ok(())
}

#[tauri::command]
pub(crate) fn open_repo(app: AppHandle, url: String) -> Result<(), String> {
    if !url.starts_with("https://") && !url.starts_with("http://") {
        return Err("only http(s) urls".into());
    }
    open_web(&app, &url, "a result or a web search")
}

// ---------- local files ----------

/// Wipe the whole star index (repos, READMEs, vectors) and sync from zero.
#[tauri::command]
pub(crate) async fn rebuild_stars(app: AppHandle, state: State<'_, AppState>) -> Result<(), String> {
    if state.sync_running.load(Ordering::SeqCst) {
        return Err("sync is running; try again when it finishes".into());
    }
    {
        let conn = state.db.lock().await;
        conn.execute("DELETE FROM repos", []).map_err(err_str)?;
    }
    spawn_sync(app);
    Ok(())
}

/// The sync at launch: skipped while GitHub has turned the stored token
/// down, so every start does not send the dead token again and raise the
/// same error. Settings and the stars tab say the token needs replacing; a
/// new token, or a sync the user starts, tries again.
pub(crate) fn spawn_launch_sync(app: AppHandle) {
    let rejected = {
        let state = app.state::<AppState>();
        db::open(&state.db_path).and_then(|c| db::token_rejected(&c))
    };
    match rejected {
        Ok(true) => log::info!("star sync skipped at launch: GitHub rejected the token; waiting for a new one"),
        _ => spawn_sync(app),
    }
}

pub(crate) fn spawn_sync(app: AppHandle) {
    if is_hebrew_local(&app) {
        return;
    }
    let state = app.state::<AppState>();
    if state.sync_running.swap(true, Ordering::SeqCst) {
        return; // already running
    }
    let running = state.sync_running.clone();
    let embedder = state.embedder.clone();
    let db_path = state.db_path.clone();
    let store = state.store.clone();
    tauri::async_runtime::spawn(async move {
        let outcome = run_sync(app.clone(), db_path.clone(), embedder).await;
        reload_store(&db_path, &store);
        running.store(false, Ordering::SeqCst);
        match outcome {
            Ok(v) => {
                let _ = app.emit("sync-done", v);
            }
            // a rejected token is shown from the status, worded for the
            // user, rather than as the error text
            Err(e) if magpie_core::github::is_token_rejected(&e) => {
                log::warn!("star sync failed: {e:#}");
                let _ = app.emit("sync-token-rejected", ());
            }
            Err(e) => {
                log::warn!("star sync failed: {e:#}");
                let _ = app.emit("sync-error", e.to_string());
            }
        }
    });
}

pub(crate) async fn run_sync(
    app: AppHandle,
    db_path: PathBuf,
    embedder: Arc<StdMutex<Option<Embedder>>>,
) -> Result<serde_json::Value> {
    // own connection: WAL lets the search connection keep reading meanwhile
    let mut conn = db::open(&db_path)?;
    let Some(token) = db::meta_get(&conn, "token")? else {
        // fresh install, nothing to sync yet — not an error
        return Ok(json!({ "skipped": "no_token" }));
    };
    let client = GithubClient::new(&token)?;

    let progress_app = app.clone();
    let synced = sync::sync(&mut conn, &client, move |p| {
        let _ = progress_app.emit("sync-progress", &p);
    })
    .await;
    // the verdict belongs to the token this sync used: set_token_rejected_for
    // records it only while that token is still the stored one. Noting it is
    // secondary, but if it fails the UI needs an explicit sync error.
    let report = match synced {
        Err(e) => {
            if magpie_core::github::is_token_rejected(&e) {
                if let Err(w) = db::set_token_rejected_for(&conn, &token, true) {
                    log::warn!("could not note the rejected token: {w:#}");
                    return Err(anyhow::anyhow!("GitHub rejected the token and its status could not be saved"));
                }
            }
            return Err(e);
        }
        Ok(report) => {
            if let Err(w) = db::set_token_rejected_for(&conn, &token, false) {
                log::warn!("could not clear the rejected-token note: {w:#}");
            }
            report
        }
    };
    drop(conn);

    let embedded = {
        let progress_app = app.clone();
        tokio::task::spawn_blocking(move || -> Result<usize> {
            let conn = db::open(&db_path)?;
            // a first sync embeds thousands of READMEs: rounds, so a local
            // index pass waiting for the model gets it in between
            run_yielding(magpie_core::threads::Model::Text, || {
                let mut guard = embedder.lock().unwrap();
                match guard.as_mut() {
                    Some(e) => sync::embed_pending(&conn, e, |p| {
                        let _ = progress_app.emit("sync-progress", &p);
                    }),
                    None => Ok(0), // model not ready; embed_pending reruns after init
                }
            })
        })
        .await??
    };

    Ok(json!({ "report": report, "embedded": embedded }))
}

