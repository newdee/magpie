//! Local files: searching the index, indexing and watching folders, and the folder list.

use crate::*;

#[tauri::command]
pub(crate) async fn search_local(
    state: State<'_, AppState>,
    query: String,
    scope: Option<search::LocalScope>,
    limit: Option<usize>,
) -> Result<Vec<serde_json::Value>, String> {
    let scope = scope.unwrap_or(search::LocalScope::All);
    let limit = limit.unwrap_or(30).min(100);
    let started = std::time::Instant::now();
    // test hook: a slow file search, to check the palette shows apps first
    if let Some(ms) = std::env::var("MAGPIE_TEST_SLOW_LOCAL_MS").ok().and_then(|v| v.parse::<u64>().ok()) {
        tokio::time::sleep(std::time::Duration::from_millis(ms)).await;
    }
    // folders by name (#24): no file content is searched, so no model runs
    if scope == search::LocalScope::Folders {
        let Some(conn) = take_state_search_conn(&state).await else {
            return Ok(Vec::new());
        };
        let dirs = state.dirs.get(&conn).map_err(err_str)?;
        return Ok(magpie_core::dir_search::search(&dirs, &query, limit)
            .into_iter()
            .map(|h| tag_kind(serde_json::to_value(&h).unwrap_or_default(), "folder"))
            .collect());
    }
    // embed the words, not the filter tokens: "ext:pdf invoice" should land
    // near "invoice" in vector space, and search_files strips the same
    // tokens again for the keyword side
    let (_, text) = magpie_core::filters::parse(&query);
    let (qvec, image_qvec, text_ms, image_ms) = if text.trim().is_empty() {
        (None, None, 0, 0)
    } else {
        let emb = state.embedder.clone();
        let sig = state.siglip.clone();
        let q = text.clone();
        // try_lock: while a bulk embed pass holds a model, degrade that vector
        // list instead of stalling every keystroke behind the lock
        tokio::task::spawn_blocking(move || -> Result<_> {
            let t0 = std::time::Instant::now();
            let text = emb
                .try_lock()
                .ok()
                .and_then(|mut g| g.as_mut().map(|e| e.embed_query(&q)))
                .transpose()?;
            let t1 = std::time::Instant::now();
            let image = sig
                .try_lock()
                .ok()
                .and_then(|mut g| g.as_mut().map(|s| s.embed_query(&q)))
                .transpose()?;
            Ok((text, image, (t1 - t0).as_millis(), t1.elapsed().as_millis()))
        })
        .await
        .map_err(err_str)?
        .map_err(err_str)?
    };
    let embedded_at = std::time::Instant::now();
    let Some(conn) = take_state_search_conn(&state).await else {
        return Ok(Vec::new()); // superseded; the frontend drops stale answers
    };
    let ranked_at = std::time::Instant::now();
    let store = state.store.lock().unwrap();
    let hits = rank_local(&conn, &store, &query, qvec.as_deref(), image_qvec.as_deref(), scope, limit)
        .map_err(err_str);
    // a slow file search is logged with where the time went, so a report
    // from a machine we cannot test on shows it (queries themselves are not)
    let total = started.elapsed().as_millis();
    if total > 150 {
        log::info!(
            "slow file search: {total} ms (text model {text_ms} ms, image model {image_ms} ms, waiting {} ms, ranking {} ms)",
            (ranked_at - embedded_at).as_millis(),
            ranked_at.elapsed().as_millis()
        );
    }
    hits
}

/// Local hits as the palette ranks them. The videos scope is its own
/// pipeline (filename + semantic shots, fused); files get a frecency edge on
/// real queries. Shared with the MCP server.
pub(crate) fn rank_local(
    conn: &magpie_core::rusqlite::Connection,
    store: &VectorStore,
    query: &str,
    qvec: Option<&[f32]>,
    image_qvec: Option<&[f32]>,
    scope: search::LocalScope,
    limit: usize,
) -> Result<Vec<serde_json::Value>> {
    if matches!(scope, search::LocalScope::Videos) {
        let vids = search::search_videos_scope(conn, store, query, image_qvec, limit)?;
        return Ok(tag_hits(Vec::new(), vids, false));
    }
    let mut files = search::search_files(conn, store, query, qvec, image_qvec, scope, limit)?;
    if !query.trim().is_empty() {
        let f = magpie_core::frecency::factors(conn, "file", unix_now())?;
        magpie_core::frecency::boost(
            &mut files,
            &f,
            0.01,
            |h| h.path.clone(),
            |h| h.score,
            |h, s| h.score = s,
        );
    }
    Ok(tag_hits(files, Vec::new(), false))
}

/// Tag file/video hits with their kind for the frontend's mixed result list.
pub(crate) fn tag_hits(
    files: Vec<FileHit>,
    videos: Vec<magpie_core::videos::VideoHit>,
    interleave_by_score: bool,
) -> Vec<serde_json::Value> {
    let mut tagged: Vec<(f32, serde_json::Value)> = Vec::new();
    for f in files {
        let s = f.score;
        let mut v = serde_json::to_value(&f).unwrap_or_default();
        v["kind"] = serde_json::Value::from("file");
        tagged.push((s, v));
    }
    let file_count = tagged.len();
    for h in videos {
        let s = h.score;
        let mut v = serde_json::to_value(&h).unwrap_or_default();
        v["kind"] = serde_json::Value::from("video");
        tagged.push((s, v));
    }
    if interleave_by_score {
        // image queries: both lists are cosine similarities — comparable
        tagged.sort_by(|a, b| b.0.total_cmp(&a.0));
    } else {
        // text queries: hybrid file scores and cosine shot scores live on
        // different scales — videos append after files instead
        let _ = file_count;
    }
    tagged.into_iter().map(|(_, v)| v).collect()
}

/// Search indexed images with a query image: a dropped file (`path`) or
/// pasted clipboard bytes (`bytes_b64`). The query image itself does not need
/// to be inside an indexed folder — it is only embedded, never stored.
/// Video shots share the SigLIP space, so matching videos rank in the same
/// list with the exact time range of the best-matching shot.
#[tauri::command]
pub(crate) async fn search_by_image(
    app: AppHandle,
    state: State<'_, AppState>,
    path: Option<String>,
    bytes_b64: Option<String>,
    limit: Option<usize>,
) -> Result<Vec<serde_json::Value>, String> {
    let limit = limit.unwrap_or(30).min(100);
    if semantic_choice(&state) != magpie_core::semantic::Choice::On {
        return Err("searching by image needs semantic search; turn it on in settings".into());
    }
    if state.models_paused.load(Ordering::SeqCst) {
        return Err("semantic search is paused; resume it in the tray menu or settings".into());
    }
    if *state.siglip_status.lock().unwrap() == IMAGE_MODEL_IDLE {
        // idle means no image, video or image clip is indexed, so there is
        // nothing to match against; if that just changed, start the load
        if !ensure_image_model(&app) {
            return Ok(Vec::new());
        }
        return Err("image model not ready yet".into());
    }
    let sig = state.siglip.clone();
    let qvec = tokio::task::spawn_blocking(move || -> Result<Vec<f32>> {
        let mut guard = sig
            .try_lock()
            .map_err(|_| anyhow::anyhow!("image model is busy indexing, try again shortly"))?;
        let s = guard
            .as_mut()
            .ok_or_else(|| anyhow::anyhow!("image model not ready yet"))?;
        match (path, bytes_b64) {
            (Some(p), _) => s.embed_image(std::path::Path::new(&p)),
            (None, Some(b64)) => {
                use base64::Engine;
                let bytes = base64::engine::general_purpose::STANDARD
                    .decode(b64.as_bytes())
                    .map_err(|e| anyhow::anyhow!("bad image data: {e}"))?;
                s.embed_image_bytes(&bytes)
            }
            (None, None) => Err(anyhow::anyhow!("no image given")),
        }
    })
    .await
    .map_err(err_str)?
    .map_err(err_str)?;

    let conn = state.db.lock().await;
    let store = state.store.lock().unwrap();
    let files = search::search_images(&conn, &store, &qvec, limit).map_err(err_str)?;
    let vids = search::search_video_shots(&conn, &store, &qvec, 8).map_err(err_str)?;
    Ok(tag_hits(files, vids, true))
}

#[tauri::command]
pub(crate) async fn get_pinned_folders(state: State<'_, AppState>) -> Result<Vec<String>, String> {
    let conn = state.db.lock().await;
    magpie_core::pins::list(&conn).map_err(err_str)
}

/// The whole list as the settings page has it now (added, removed, moved).
#[tauri::command]
pub(crate) async fn set_pinned_folders(state: State<'_, AppState>, paths: Vec<String>) -> Result<Vec<String>, String> {
    let conn = state.db.lock().await;
    magpie_core::pins::set(&conn, &paths).map_err(err_str)
}

/// The pinned folders that are still there, as rows for the local tab's
/// empty box, in the user's order.
#[tauri::command]
pub(crate) async fn pinned_rows(state: State<'_, AppState>) -> Result<Vec<serde_json::Value>, String> {
    let pins = {
        let conn = state.db.lock().await;
        magpie_core::pins::list(&conn).map_err(err_str)?
    };
    Ok(pins
        .into_iter()
        .filter(|p| Path::new(p).is_dir())
        .map(|p| {
            let name = Path::new(&p).file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_else(|| p.clone());
            json!({ "kind": "folder", "path": p, "name": name, "score": 0.0, "pinned": true })
        })
        .collect())
}

/// Is `path` a folder the palette may open or list: a pinned one (the pins
/// are how a folder outside the indexed ones gets opened at all), or one in
/// an indexed folder (the folders scope, #24)?
pub(crate) fn folder_is_allowed(conn: &magpie_core::rusqlite::Connection, path: &str) -> Result<bool> {
    Ok((magpie_core::pins::is_pinned(conn, path)? || files::path_is_allowed(conn, path)?) && Path::new(path).is_dir())
}

/// Open a folder in the file manager: a pinned one, or one the folders
/// scope found. Anything else is refused, whatever the page sent.
#[tauri::command]
pub(crate) async fn open_folder(app: AppHandle, state: State<'_, AppState>, path: String) -> Result<String, String> {
    let allowed = {
        let conn = state.db.lock().await;
        folder_is_allowed(&conn, &path).map_err(err_str)?
    };
    if !allowed {
        return Err("not a pinned or indexed folder".into());
    }
    if open_dry_run() {
        return Ok(format!("dry run: open folder {path}"));
    }
    open_default(Path::new(&path), "a folder")?;
    hide_palette(&app);
    Ok(String::new())
}

/// The preview of a folder row: the newest indexed files anywhere under it,
/// or when the index has none there (a pinned folder outside it), the newest
/// files straight in it on disk.
#[tauri::command]
pub(crate) async fn folder_files(state: State<'_, AppState>, path: String) -> Result<Vec<serde_json::Value>, String> {
    const SHOWN: usize = 8;
    let conn = state.db.lock().await;
    if !folder_is_allowed(&conn, &path).map_err(err_str)? {
        return Err("not a pinned or indexed folder".into());
    }
    let indexed = magpie_core::dir_search::newest_files(&conn, &path, SHOWN).map_err(err_str)?;
    drop(conn);
    if !indexed.is_empty() {
        return Ok(indexed
            .into_iter()
            .map(|f| json!({ "path": f.path, "name": f.name, "mtime": f.changed }))
            .collect());
    }
    Ok(files::newest_in(Path::new(&path), SHOWN)
        .into_iter()
        .map(|f| json!({ "path": f.path, "name": f.name, "mtime": f.mtime }))
        .collect())
}

#[tauri::command]
pub(crate) async fn list_folders(state: State<'_, AppState>) -> Result<Vec<FolderInfo>, String> {
    let conn = state.db.lock().await;
    files::list_folders(&conn).map_err(err_str)
}

#[tauri::command]
pub(crate) async fn add_folder(
    app: AppHandle,
    state: State<'_, AppState>,
    path: String,
) -> Result<Vec<FolderInfo>, String> {
    // the disk first, without the database lock: on a share that does not
    // answer this takes tens of seconds, and searches wait on that lock
    let canonical = tauri::async_runtime::spawn_blocking(move || files::canonical_dir(&path))
        .await
        .map_err(err_str)?
        .map_err(err_str)?;
    let out = {
        let conn = state.db.lock().await;
        files::register_folder(&conn, &canonical).map_err(err_str)?;
        files::list_folders(&conn).map_err(err_str)?
    };
    rewatch(&app);
    spawn_local_index(app);
    Ok(out)
}

/// Several folders at once ("Add common places"): all are registered before
/// the one index pass starts, so the scan takes them all in together and
/// none waits for another's pass (embedding a big Downloads can take long).
/// A folder that cannot be added is reported; the others still go in.
#[tauri::command]
pub(crate) async fn add_folders(
    app: AppHandle,
    state: State<'_, AppState>,
    paths: Vec<String>,
) -> Result<(Vec<FolderInfo>, Vec<String>), String> {
    // the disk first, without the database lock (see add_folder)
    let checked: Vec<(String, anyhow::Result<String>)> = tauri::async_runtime::spawn_blocking(move || {
        paths.into_iter().map(|p| { let c = files::canonical_dir(&p); (p, c) }).collect()
    })
    .await
    .map_err(err_str)?;
    let (out, failed) = {
        let conn = state.db.lock().await;
        let failed: Vec<String> = checked
            .iter()
            .filter_map(|(p, c)| match c {
                Ok(c) => files::register_folder(&conn, c).err().map(|e| format!("{p}: {e}")),
                Err(e) => Some(format!("{p}: {e}")),
            })
            .collect();
        (files::list_folders(&conn).map_err(err_str)?, failed)
    };
    rewatch(&app);
    spawn_local_index(app);
    Ok((out, failed))
}

/// One entry of the "Add common places" list.
#[derive(serde::Serialize)]
pub(crate) struct CommonPlace {
    pub(crate) kind: &'static str,
    pub(crate) path: String,
    pub(crate) state: magpie_core::places::PlaceState,
    /// files the index would take in, counted up to a cap
    pub(crate) files: usize,
    /// the count stopped early: there are at least this many
    pub(crate) more: bool,
}

/// Where downloads, screenshots and chat apps' received files land on this
/// computer, each with how it relates to the indexed folders and roughly how
/// many files it holds, so the user can tell what ticking it means.
#[tauri::command]
pub(crate) async fn common_places(state: State<'_, AppState>) -> Result<Vec<CommonPlace>, String> {
    let folders: Vec<String> = {
        let conn = state.db.lock().await;
        files::list_folders(&conn).map_err(err_str)?.into_iter().map(|f| f.path).collect()
    };
    tauri::async_runtime::spawn_blocking(move || {
        use magpie_core::places;
        let found: Vec<(&'static str, String)> = places::detect(&places::Roots::from_os())
            .into_iter()
            .filter_map(|p| files::canonical_path(std::path::Path::new(&p.path)).map(|c| (p.kind, c)))
            .collect();
        // counted side by side: a big Downloads should not hold up the rest
        std::thread::scope(|s| {
            let handles: Vec<_> = found
                .iter()
                .map(|(kind, path)| {
                    let folders = &folders;
                    s.spawn(move || {
                        let state = places::place_state(path, folders);
                        let (files, more) = places::count_files(
                            std::path::Path::new(path),
                            50_000,
                            std::time::Duration::from_millis(1500),
                        );
                        CommonPlace { kind, path: path.clone(), state, files, more }
                    })
                })
                .collect();
            handles.into_iter().filter_map(|h| h.join().ok()).collect()
        })
    })
    .await
    .map_err(err_str)
}

#[tauri::command]
pub(crate) async fn remove_folder(
    app: AppHandle,
    state: State<'_, AppState>,
    folder_id: i64,
) -> Result<Vec<FolderInfo>, String> {
    let out = {
        let conn = state.db.lock().await;
        files::remove_folder(&conn, folder_id).map_err(err_str)?;
        files::list_folders(&conn).map_err(err_str)?
    };
    rewatch(&app);
    Ok(out)
}

#[tauri::command]
pub(crate) fn index_local(app: AppHandle) -> Result<(), String> {
    spawn_local_index(app);
    Ok(())
}

/// Wipe one folder's index (files, FTS, vectors, thumbnails) and re-scan it.
#[tauri::command]
pub(crate) async fn rebuild_folder(
    app: AppHandle,
    state: State<'_, AppState>,
    folder_id: i64,
) -> Result<(), String> {
    if state.local_indexing.load(Ordering::SeqCst) {
        return Err("indexing is running; try again when it finishes".into());
    }
    // its own connection on a blocking thread: the check that the folder
    // opens can take tens of seconds on a share that does not answer, and
    // searches wait on the shared connection's lock
    let db_path = state.db_path.clone();
    tauri::async_runtime::spawn_blocking(move || -> anyhow::Result<()> {
        files::clear_folder_files(&db::open(&db_path)?, folder_id)
    })
    .await
    .map_err(err_str)?
    .map_err(err_str)?;
    spawn_local_index(app);
    Ok(())
}

// ---------- application launcher ----------

pub(crate) fn tag_kind(mut v: serde_json::Value, kind: &str) -> serde_json::Value {
    v["kind"] = serde_json::Value::from(kind);
    v
}

/// Minutes between full reconciliation walks when nothing is stored.
pub(crate) const DEFAULT_RESCAN_MINUTES: u64 = 30;

/// How often the full walk runs, in minutes; 0 means never.
pub(crate) fn rescan_minutes(app: &AppHandle) -> u64 {
    let state = app.state::<AppState>();
    db::open(&state.db_path)
        .ok()
        .and_then(|c| db::meta_get(&c, "rescan_minutes").ok().flatten())
        .and_then(|v| v.parse::<u64>().ok())
        .unwrap_or(DEFAULT_RESCAN_MINUTES)
}

/// Rebuild the watcher when it is on but covers fewer folders than the last
/// full walk could open: one could not be watched when it was built (a share
/// offline, a drive not yet mounted) and is back now. Blocks while a watch on a
/// share that still does not answer times out: call it off the async threads.
fn rewatch_if_partial(app: &AppHandle) {
    let state = app.state::<AppState>();
    if state.watch_status.lock().unwrap().as_str() != "watching" {
        return; // off, or the watcher itself failed: nothing to retry here
    }
    let registered = db::open(&state.db_path)
        .ok()
        .and_then(|c| files::list_folders(&c).ok())
        .map_or(0, |f| f.iter().filter(|f| !f.unreachable).count());
    if state.watched_folders.load(Ordering::SeqCst) < registered {
        rewatch_now(app);
    }
}

/// One watcher rebuild at a time, each reading the folder list once it
/// holds this: whichever finishes last read the list last, so the watcher
/// matches the latest list whatever order the rebuilds were asked in.
static REWATCH: std::sync::Mutex<()> = std::sync::Mutex::new(());

/// [`rewatch_now`] on a blocking thread, not waited for: a watch on a share
/// that does not answer waits for the network to give up (tens of seconds),
/// which the app's start and the folder commands must not.
pub(crate) fn rewatch(app: &AppHandle) {
    let app = app.clone();
    tauri::async_runtime::spawn_blocking(move || rewatch_now(&app));
}

/// Watch every registered folder. Events land in `pending`; the ticker
/// turns them into scoped re-indexes. Called at startup and whenever the
/// folder list or the switch changes: a fresh watcher replaces the old one
/// each time, and switching off simply drops it. Blocks (see [`rewatch`]).
fn rewatch_now(app: &AppHandle) {
    use notify::Watcher;
    let _one = REWATCH.lock().unwrap_or_else(|e| e.into_inner());
    let state = app.state::<AppState>();
    let conn = db::open(&state.db_path).ok();
    let enabled = conn
        .as_ref()
        .and_then(|c| db::meta_get(c, "watch_enabled").ok().flatten())
        .map(|v| v != "0")
        .unwrap_or(true);
    if !enabled {
        *state.watcher.lock().unwrap() = None;
        *state.watch_status.lock().unwrap() = String::new();
        state.watched_folders.store(0, Ordering::SeqCst);
        return;
    }
    let folders = conn.as_ref().and_then(|c| files::list_folders(c).ok()).unwrap_or_default();
    let roots: Vec<PathBuf> = folders.iter().map(|f| PathBuf::from(&f.path)).collect();
    let pending = state.pending.clone();
    let built = notify::recommended_watcher(move |res: notify::Result<notify::Event>| match res {
        Ok(ev) => {
            let now = std::time::Instant::now();
            let mut p = pending.lock().unwrap();
            if ev.need_rescan() {
                // the OS dropped events: only a full walk knows what changed
                p.rescan_all(now);
            } else if !matches!(ev.kind, notify::EventKind::Access(_)) {
                // dotfile churn (.git above all) never reaches the index;
                // keep it out of the queue so it cannot force a full walk
                for path in ev.paths.into_iter().filter(|path| !watch::is_noise(path, &roots)) {
                    p.push(path, now);
                }
            }
        }
        Err(e) => log::warn!("file watcher: {e}"),
    });
    let mut watcher = match built {
        Ok(w) => w,
        Err(e) => {
            log::warn!("file watcher unavailable: {e}");
            *state.watcher.lock().unwrap() = None;
            *state.watch_status.lock().unwrap() = format!("failed: {e}");
            state.watched_folders.store(0, Ordering::SeqCst);
            return;
        }
    };
    let mut watched = 0usize;
    for f in &folders {
        match watcher.watch(Path::new(&f.path), notify::RecursiveMode::Recursive) {
            Ok(()) => watched += 1,
            Err(e) => log::warn!("file watcher: cannot watch {}: {e}", f.path),
        }
    }
    log::info!("file watcher on {watched} of {} folders", folders.len());
    state.watched_folders.store(watched, Ordering::SeqCst);
    *state.watch_status.lock().unwrap() = "watching".into();
    // the old watcher (if any) drops here and stops reporting
    *state.watcher.lock().unwrap() = Some(watcher);
}

/// Once a second: when the disk has been quiet, hand the pending changes
/// to a scoped re-index. A pass already running (a full walk, say) keeps
/// them queued for the next tick.
pub(crate) fn spawn_watch_ticker(app: AppHandle) {
    tauri::async_runtime::spawn(async move {
        loop {
            tokio::time::sleep(std::time::Duration::from_secs(1)).await;
            let now = std::time::Instant::now();
            let batch = app.state::<AppState>().pending.lock().unwrap().take_if_quiet(now);
            let Some(batch) = batch else { continue };
            let started = match &batch {
                watch::Batch::All => start_local_index(app.clone(), Scope::All),
                watch::Batch::Paths(paths) => {
                    log::info!("file watcher: re-indexing {} changed path(s)", paths.len());
                    start_local_index(app.clone(), Scope::Paths(paths.clone()))
                }
            };
            if !started {
                app.state::<AppState>().pending.lock().unwrap().put_back(batch, now);
            }
        }
    });
}

/// Switch the file watcher on or off (default on). Persisted, applied now;
/// switching on also runs a full walk, since what changed meanwhile is
/// unknown.
#[tauri::command]
pub(crate) async fn set_watch(app: AppHandle, state: State<'_, AppState>, enabled: bool) -> Result<(), String> {
    {
        let conn = state.db.lock().await;
        db::meta_set(&conn, "watch_enabled", if enabled { "1" } else { "0" }).map_err(err_str)?;
    }
    // waited for, so the status read right after shows the switch applied
    let again = app.clone();
    tauri::async_runtime::spawn_blocking(move || rewatch_now(&again)).await.map_err(err_str)?;
    if enabled {
        spawn_local_index(app);
    }
    Ok(())
}

/// Minutes between full reconciliation walks (0 = never). Read by the
/// periodic loop once a minute, so it applies without a restart.
#[tauri::command]
pub(crate) async fn set_rescan_minutes(state: State<'_, AppState>, minutes: u32) -> Result<(), String> {
    let conn = state.db.lock().await;
    db::meta_set(&conn, "rescan_minutes", &minutes.to_string()).map_err(err_str)?;
    Ok(())
}

// ---------- launch at login ----------

#[tauri::command]
pub(crate) async fn open_file(state: State<'_, AppState>, path: String) -> Result<(), String> {
    let allowed = {
        let conn = state.db.lock().await;
        files::path_is_allowed(&conn, &path).map_err(err_str)?
    };
    if !allowed {
        return Err("path is outside indexed folders".into());
    }
    // reveal in Explorer / Finder rather than executing the file
    tauri_plugin_opener::reveal_item_in_dir(&path).map_err(err_str)
}

/// What a local index pass looks at.
pub(crate) enum Scope {
    /// Every registered folder: the full walk, which also prunes what is gone.
    All,
    /// Only these paths, as the file watcher reported them (see `watch`).
    Paths(Vec<PathBuf>),
}

/// A full walk, now or right after the pass that is running: that pass may
/// have read the folder list before this request (two folders added in a
/// row, say), so the request is queued, not dropped. The watch ticker runs
/// it once the indexer is free.
pub(crate) fn spawn_local_index(app: AppHandle) {
    if !start_local_index(app.clone(), Scope::All) {
        app.state::<AppState>().pending.lock().unwrap().rescan_all(std::time::Instant::now());
    }
}

/// Scan (full or scoped), then hand the vectors to the embed worker. One
/// pass at a time: returns false when one is already running, so a caller
/// with changes to report can queue them for later.
///
/// The pass used to embed too, and held the index for as long as that took:
/// 43 hours for a first index of 3 GB of text. Every change the watcher saw
/// meanwhile was turned away (and logged) each second, and none reached the
/// index. A scan takes seconds; the worker embeds behind it.
pub(crate) fn start_local_index(app: AppHandle, scope: Scope) -> bool {
    let state = app.state::<AppState>();
    if state.local_indexing.swap(true, Ordering::SeqCst) {
        return false;
    }
    let running = state.local_indexing.clone();
    let full = matches!(scope, Scope::All);
    let db_path = state.db_path.clone();
    let store = state.store.clone();
    tauri::async_runtime::spawn(async move {
        let app2 = app.clone();
        let outcome = tokio::task::spawn_blocking(move || -> Result<serde_json::Value> {
            let conn = db::open(&db_path)?;
            let scan_app = app2.clone();
            let progress = move |scanned| {
                let _ = scan_app.emit("local-progress", json!({ "stage": "scan", "done": scanned }));
            };
            let report = match &scope {
                Scope::All => files::index_folders(&conn, progress)?,
                Scope::Paths(paths) => files::index_changed(&conn, paths, progress)?,
            };
            // files the scan removed take their vectors with them: out of
            // the store now, not after the embed worker's next batch
            refresh_store(&db_path, &store, false);
            Ok(json!({ "report": report }))
        })
        .await;
        running.store(false, Ordering::SeqCst);
        match outcome {
            Ok(Ok(v)) => {
                // the pass may have brought the first images or videos in;
                // the model's own catch-up then embeds them
                ensure_image_model(&app);
                spawn_file_embed(app.clone());
                if full {
                    // a share that was offline when the watcher started is
                    // watched once a full walk finds it back
                    let again = app.clone();
                    tauri::async_runtime::spawn_blocking(move || rewatch_if_partial(&again));
                }
                let _ = app.emit("local-done", v);
            }
            Ok(Err(e)) => {
                log::warn!("local index failed: {e:#}");
                let _ = app.emit("local-error", e.to_string());
            }
            Err(e) => {
                log::warn!("local index task panicked: {e}");
                let _ = app.emit("local-error", e.to_string());
            }
        }
    });
    true
}

/// Embed what the scans left: text files (from the embed queue), then
/// images. In the background, one worker at a time; a call while it runs
/// makes it go round once more. The store takes each batch as it is
/// written, so new files turn up in meaning searches as they are embedded
/// (before, only when the whole pass was done). Gives the model to any pass
/// that waits for it (`threads::want`) and takes it back after.
pub(crate) fn spawn_file_embed(app: AppHandle) {
    let state = app.state::<AppState>();
    state.file_embed_again.store(true, Ordering::SeqCst);
    if state.file_embedding.swap(true, Ordering::SeqCst) {
        return; // the running worker sees `again` and goes round once more
    }
    let running = state.file_embedding.clone();
    let again = state.file_embed_again.clone();
    tauri::async_runtime::spawn_blocking(move || loop {
        again.store(false, Ordering::SeqCst);
        match embed_files_round(&app) {
            // only a round that showed progress closes it; an idle round
            // after every watcher pass would refresh the results again
            Ok((v, shown)) => {
                if shown {
                    let _ = app.emit("local-done", v);
                }
            }
            Err(e) => {
                log::warn!("file embedding failed: {e:#}");
                let _ = app.emit("local-error", e.to_string());
            }
        }
        if again.load(Ordering::SeqCst) {
            continue;
        }
        running.store(false, Ordering::SeqCst);
        // a call that came between the check and the store saw the worker
        // running and left: take its turn here
        if !again.load(Ordering::SeqCst) || running.swap(true, Ordering::SeqCst) {
            break;
        }
    });
}

/// One round of [`spawn_file_embed`]. Blocking. Also says whether it showed
/// any progress.
fn embed_files_round(app: &AppHandle) -> Result<(serde_json::Value, bool)> {
    use magpie_core::threads::Model;
    let state = app.state::<AppState>();
    let (db_path, store) = (state.db_path.clone(), state.store.clone());
    let conn = db::open(&db_path)?;
    let shown = std::cell::Cell::new(false);
    let show = |stage: &str, done: usize, total: usize| {
        if total > 0 {
            shown.set(true);
            let _ = app.emit("local-progress", json!({ "stage": stage, "done": done, "total": total }));
        }
    };
    let embedded = run_yielding(Model::Text, || {
        let mut guard = state.embedder.lock().unwrap();
        let Some(e) = guard.as_mut() else { return Ok(0) }; // the model's catch-up calls again
        files::embed_pending_files(
            &conn,
            e,
            |done, total| show("embed", done, total),
            || refresh_store(&db_path, &store, false),
        )
    })?;
    let images = run_yielding(Model::Image, || {
        let mut guard = state.siglip.lock().unwrap();
        let Some(s) = guard.as_mut() else { return Ok(0) }; // its catch-up runs after its init
        files::embed_pending_images(&conn, s, |done, total| show("embed-images", done, total))
    })?;
    refresh_store(&db_path, &store, false);
    Ok((json!({ "embedded": embedded, "images": images }), shown.get()))
}

// ---------- sync orchestration ----------

