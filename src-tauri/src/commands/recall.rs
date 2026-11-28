//! Notes, recently changed files, and the daily recall line.

use crate::*;

/// The notes file: the user's choice, or notes.md next to the database.
pub(crate) fn note_path_from(conn: &magpie_core::rusqlite::Connection, db_path: &std::path::Path) -> PathBuf {
    db::meta_get(conn, "note_path")
        .ok()
        .flatten()
        .filter(|s| !s.trim().is_empty())
        .map(PathBuf::from)
        .unwrap_or_else(|| {
            magpie_core::notes::default_path(db_path.parent().unwrap_or(std::path::Path::new(".")))
        })
}

/// `note buy milk` → one timestamped line appended to the notes file.
/// Returns the file it wrote to, for the confirmation row.
#[tauri::command]
pub(crate) async fn append_note(state: State<'_, AppState>, text: String) -> Result<String, String> {
    let path = {
        let conn = state.db.lock().await;
        note_path_from(&conn, &state.db_path)
    };
    magpie_core::notes::append(&path, &text).map_err(err_str)?;
    Ok(path.to_string_lossy().into_owned())
}

/// The newest notes, for a query of one of the list words alone (`note`,
/// `笔记`, …; #26); nothing for any other query. Scored with the workspace
/// list (0.95) on the local tab.
#[derive(serde::Serialize)]
pub(crate) struct NoteHit {
    #[serde(flatten)]
    pub(crate) entry: magpie_core::notes::Entry,
    /// how many notes the file holds, for the row that opens it
    pub(crate) total: usize,
    pub(crate) path: String,
    pub(crate) score: f32,
}

/// How many notes the list shows; the rest are a click away in the file.
pub(crate) const NOTES_LISTED: usize = 20;

#[tauri::command]
pub(crate) async fn search_notes(state: State<'_, AppState>, query: String) -> Result<Vec<NoteHit>, String> {
    if !magpie_core::notes::is_list_query(&query) {
        return Ok(Vec::new());
    }
    let path = {
        let conn = state.db.lock().await;
        note_path_from(&conn, &state.db_path)
    };
    let (list, total) = magpie_core::notes::recent(&path, NOTES_LISTED).map_err(err_str)?;
    let shown = path.to_string_lossy().into_owned();
    Ok(list
        .into_iter()
        .map(|entry| NoteHit { entry, total, path: shown.clone(), score: 0.95 })
        .collect())
}

/// Choose the notes file; an empty path goes back to the default. Returns the
/// path now in effect.
#[tauri::command]
pub(crate) async fn set_note_path(state: State<'_, AppState>, path: String) -> Result<String, String> {
    let conn = state.db.lock().await;
    db::meta_set(&conn, "note_path", path.trim()).map_err(err_str)?;
    Ok(note_path_from(&conn, &state.db_path).to_string_lossy().into_owned())
}

/// Open the notes file in whatever handles markdown; created empty if it does
/// not exist yet, so the click always lands somewhere.
#[tauri::command]
pub(crate) async fn open_note_file(state: State<'_, AppState>) -> Result<(), String> {
    let path = {
        let conn = state.db.lock().await;
        note_path_from(&conn, &state.db_path)
    };
    if !path.exists() {
        if let Some(parent) = path.parent() {
            std::fs::create_dir_all(parent).map_err(err_str)?;
        }
        std::fs::write(&path, "").map_err(err_str)?;
    }
    open_default(&path, "the note file")
}

/// How far back a file's last change still counts as recent for the empty
/// box: a week covers "the thing I saved on Monday".
pub(crate) const CHANGED_WITHIN_SECS: i64 = 7 * 86_400;

/// What the user opened most recently from one source tab, newest first.
/// Backs the empty-query list when that setting is on. Identities come from
/// hit_stats and are resolved back into full rows; anything since deleted or
/// uninstalled simply drops out. The local tab also lists files in the
/// indexed folders that changed lately (saved, downloaded, screenshotted),
/// whether or not they were ever opened through magpie.
#[tauri::command]
pub(crate) async fn recent_hits(
    state: State<'_, AppState>,
    source: String,
    limit: Option<usize>,
) -> Result<Vec<serde_json::Value>, String> {
    let limit = limit.unwrap_or(12).min(50);
    let kinds: &[&str] = match source.as_str() {
        "local" => &["file", "video", "app"],
        "github-stars" => &["repo"],
        "web" => &["bookmark", "history"],
        _ => return Ok(Vec::new()),
    };
    let Some(conn) = take_state_search_conn(&state).await else {
        return Ok(Vec::new());
    };
    let apps = state.apps.lock().unwrap();
    let opened = recent_rows_timed(&conn, &apps, kinds, limit).map_err(err_str)?;
    if source != "local" {
        return Ok(opened.into_iter().map(|(_, _, v)| v).collect());
    }
    let now = unix_now();
    let changed = files::changed_between(&conn, now - CHANGED_WITHIN_SECS, now + 300, limit)
        .map_err(err_str)?
        .into_iter()
        .filter_map(|(t, f)| {
            let path = f.path.clone();
            let mut v = serde_json::to_value(&f).ok()?;
            v["kind"] = serde_json::Value::from("file");
            Some((t, path, v))
        })
        .collect();
    Ok(magpie_core::frecency::blend(opened, changed, limit))
}

/// The rows behind the most recently opened hits of the given kinds, newest
/// first, tagged for the mixed result list. Shared with the MCP server.
pub(crate) fn recent_rows(
    conn: &magpie_core::rusqlite::Connection,
    apps: &[magpie_core::apps::AppEntry],
    kinds: &[&str],
    limit: usize,
) -> Result<Vec<serde_json::Value>> {
    Ok(recent_rows_timed(conn, apps, kinds, limit)?.into_iter().map(|(_, _, v)| v).collect())
}

/// `recent_rows` with each row's last_used time and identity, for blending.
pub(crate) fn recent_rows_timed(
    conn: &magpie_core::rusqlite::Connection,
    apps: &[magpie_core::apps::AppEntry],
    kinds: &[&str],
    limit: usize,
) -> Result<Vec<(i64, String, serde_json::Value)>> {
    let keys = magpie_core::frecency::recent(conn, kinds, limit * 2)?;
    let mut out = Vec::with_capacity(limit);
    for (kind, key, last_used) in keys {
        if let Some(v) = hit_row(conn, apps, &kind, &key)? {
            out.push((last_used, key, v));
            if out.len() >= limit {
                break;
            }
        }
    }
    Ok(out)
}

/// One result row from a stable identity (the hit_stats kinds and keys:
/// file/video → path, app → target, repo → id, bookmark/history → url),
/// tagged for the mixed list. None when it no longer exists.
pub(crate) fn hit_row(
    conn: &magpie_core::rusqlite::Connection,
    apps: &[magpie_core::apps::AppEntry],
    kind: &str,
    key: &str,
) -> Result<Option<serde_json::Value>> {
    let tag = |mut v: serde_json::Value, kind: &str| {
        v["kind"] = serde_json::Value::from(kind);
        if v.get("score").is_none() {
            v["score"] = serde_json::Value::from(0.0);
        }
        v
    };
    Ok(match kind {
        // a video opened from a shot comes back as its file row: the shot
        // itself is not a stable identity, the path is
        "file" | "video" => files::file_by_path(conn, key)?
            .and_then(|f| serde_json::to_value(&f).ok())
            .map(|v| tag(v, "file")),
        "app" => apps
            .iter()
            .find(|a| a.target == key)
            .and_then(|a| serde_json::to_value(a).ok())
            .map(|v| tag(v, "app")),
        "repo" => key
            .parse::<i64>()
            .ok()
            .and_then(|id| db::repos_by_ids(conn, &[id]).ok())
            .and_then(|mut r| r.pop())
            .and_then(|r| serde_json::to_value(&r).ok())
            .map(|v| tag(v, "repo")),
        "bookmark" => bookmarks::bookmark_by_url(conn, key)?
            .and_then(|b| serde_json::to_value(&b).ok())
            .map(|v| tag(v, "bookmark")),
        "history" => history::history_by_url(conn, key)?
            .and_then(|h| serde_json::to_value(&h).ok())
            .map(|v| tag(v, "history")),
        _ => None,
    })
}

/// The daily recall card (recall.rs) as a result row, with `recall` saying
/// why it is there. Days are local: `MAGPIE_TEST_NOW` stands in for the
/// clock, as for the solar-term reminder. On the main connection: it writes
/// the day's choice, and the search connection's ticket would cancel the
/// recent list asked for at the same moment.
#[tauri::command]
pub(crate) async fn recall_today(state: State<'_, AppState>, source: String) -> Result<Vec<serde_json::Value>, String> {
    // each tab its own kind (#13): bookmarks on Web, repos on Stars, both
    // on the local tab, which every summon opens on
    let kinds: &[&str] = match source.as_str() {
        "local" => &["bookmark", "repo"],
        "web" => &["bookmark"],
        "github-stars" => &["repo"],
        _ => &[],
    };
    let conn = state.db.lock().await;
    let (day, now, tz) = magpie_core::recall::local_clock();
    let mut out = Vec::new();
    for kind in kinds {
        let Some(pick) = magpie_core::recall::today(&conn, kind, day, now, tz).map_err(err_str)? else { continue };
        let row = {
            let apps = state.apps.lock().unwrap();
            hit_row(&conn, &apps, &pick.kind, &pick.key).map_err(err_str)?
        };
        if let Some(mut row) = row {
            row["recall"] = serde_json::to_value(&pick.why).map_err(err_str)?;
            out.push(row);
        }
    }
    Ok(out)
}

// ---------- script commands (scripts.rs) ----------

/// Today for the empty search box (#13): the date, the weekday (1 =
/// Monday) and the Chinese-calendar day.
/// The clock is the one tests set in `MAGPIE_TEST_NOW`, as for the recall
/// card and the solar-term reminder.
#[tauri::command]
pub(crate) fn today_line() -> magpie_core::chinese_calendar::TodayLine {
    magpie_core::chinese_calendar::today_line(magpie_core::chinese_calendar::local_now())
}

/// "Don't show this again" on the recall card.
#[tauri::command]
pub(crate) async fn recall_skip(state: State<'_, AppState>, kind: String, key: String) -> Result<(), String> {
    let conn = state.db.lock().await;
    magpie_core::recall::skip(&conn, &kind, &key).map_err(err_str)
}

/// `dl`: the newest files in the Downloads folder, shaped like file hits.
/// Negative ids keep them apart from indexed files.
#[tauri::command(async)]
pub(crate) fn recent_downloads() -> Vec<serde_json::Value> {
    let Some(dir) = files::downloads_dir() else { return Vec::new() };
    files::newest_in(&dir, 20)
        .into_iter()
        .enumerate()
        .map(|(i, f)| {
            json!({
                "kind": "file", "id": -(i as i64) - 1, "path": f.path, "name": f.name, "ext": f.ext,
                "size": f.size, "mtime": f.mtime, "score": 0.0, "thumb": null, "snippet": null,
            })
        })
        .collect()
}

