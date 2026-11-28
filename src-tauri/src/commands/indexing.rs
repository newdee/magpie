//! Background indexing: videos, worker threads, and the folder watcher and rescans.

use crate::*;

/// Background pass: shot-detect + embed every new/changed video in the
/// indexed folders. Needs the image model; holds its lock per video (search
/// degrades to "busy indexing" exactly like bulk image embedding does).
pub(crate) fn spawn_video_index(app: AppHandle) {
    let state = app.state::<AppState>();
    // shots are found through the image model: without it, decoding (and
    // fetching ffmpeg, ~80 MB) buys nothing. It runs again once the model
    // is up (see spawn_siglip_init), so semantic search off or paused costs
    // nothing here (#8)
    if state.siglip.lock().unwrap().is_none() {
        return;
    }
    if state.video_indexing.swap(true, Ordering::SeqCst) {
        return;
    }
    let db_path = state.db_path.clone();
    let model_dir = state.model_dir.clone();
    let siglip = state.siglip.clone();
    let store = state.store.clone();
    let running = state.video_indexing.clone();
    let note = state.video_note.clone();
    let ffmpeg_status = state.ffmpeg_status.clone();
    std::thread::spawn(move || {
        let result = (|| -> Result<usize> {
            let conn = db::open(&db_path)?;
            let enabled = db::meta_get(&conn, "video_indexing")
                .ok()
                .flatten()
                .map(|v| v != "0")
                .unwrap_or(true);
            if !enabled {
                return Ok(0);
            }
            let pending = magpie_core::videos::pending_videos(&conn)?;
            magpie_core::videos::prune_orphan_shots(&conn)?;
            if pending.is_empty() {
                return Ok(0);
            }
            // resolve ffmpeg once per pass (may download a static build);
            // the settings row mirrors progress via ffmpeg_status
            let fs2 = ffmpeg_status.clone();
            let (_, label) = magpie_core::videos::ensure_ffmpeg_with(&model_dir, &mut move |m| {
                *fs2.lock().unwrap() = m;
            })?;
            log::info!("ffmpeg resolved: {label}");
            *ffmpeg_status.lock().unwrap() = label.to_string();
            let total = pending.len();
            let mut done = 0usize;
            for (file_id, path, mtime) in pending {
                let _ = app.emit(
                    "local-progress",
                    json!({ "stage": "videos", "done": done, "total": total }),
                );
                // hold the model only per video; skip (retry next pass) if a
                // bulk image embed owns it right now
                let opts = decode_opts_from_meta(&conn);
                let indexed = match siglip.try_lock() {
                    Ok(mut guard) => match guard.as_mut() {
                        Some(s) => {
                            magpie_core::videos::index_video(&conn, s, file_id, &path, mtime, opts)
                        }
                        None => return Ok(done), // model gone (reinit) — stop quietly
                    },
                    Err(_) => continue,
                };
                match indexed {
                    Ok(_) => done += 1,
                    Err(e) => {
                        // a broken file must not wedge the queue: record the
                        // attempt at this mtime and move on
                        log::warn!("video index {path}: {e}");
                        let _ = conn.execute(
                            "INSERT INTO video_index (file_id, mtime, duration_ms, shot_count, indexed_at)
                             VALUES (?1, ?2, 0, 0, strftime('%s','now'))
                             ON CONFLICT(file_id) DO UPDATE SET mtime = excluded.mtime",
                            magpie_core::rusqlite::params![file_id, mtime],
                        );
                    }
                }
            }
            Ok(done)
        })();
        match result {
            Ok(n) => {
                *note.lock().unwrap() = String::new();
                if n > 0 {
                    reload_store(&db_path, &store);
                    let _ = app.emit("local-done", json!({ "videos": n }));
                    // fresh shots may need frame OCR (no-op when OCR is off)
                    spawn_ocr_index(app.clone());
                }
            }
            Err(e) => {
                *note.lock().unwrap() = e.to_string();
                log::warn!("video indexing failed: {e:#}");
                let _ = app.emit("local-error", format!("video indexing: {e}"));
            }
        }
        running.store(false, Ordering::SeqCst);
    });
}

/// Resolve ffmpeg early (system → magpie release asset → upstream) when the
/// feature is on and the folders actually contain videos, so the binary is
/// ready before the first index pass. Progress lands in ffmpeg_status.
pub(crate) fn spawn_ffmpeg_check(app: AppHandle) {
    let state = app.state::<AppState>();
    // videos are only searchable with semantic search on (#8)
    if !models_allowed(&state) {
        return;
    }
    let db_path = state.db_path.clone();
    let model_dir = state.model_dir.clone();
    let status = state.ffmpeg_status.clone();
    std::thread::spawn(move || {
        let has_videos = (|| -> Result<bool> {
            let conn = db::open(&db_path)?;
            let enabled = db::meta_get(&conn, "video_indexing")?
                .map(|v| v != "0")
                .unwrap_or(true);
            if !enabled {
                return Ok(false);
            }
            let exts = magpie_core::videos::VIDEO_EXTS
                .iter()
                .map(|e| format!("'{e}'"))
                .collect::<Vec<_>>()
                .join(",");
            Ok(conn.query_row(
                &format!("SELECT EXISTS(SELECT 1 FROM files WHERE lower(ext) IN ({exts}))"),
                [],
                |r| r.get(0),
            )?)
        })()
        .unwrap_or(false);
        if !has_videos {
            return; // nothing to decode — never download 80 MB for nothing
        }
        let status2 = status.clone();
        match magpie_core::videos::ensure_ffmpeg_with(&model_dir, &mut move |msg| {
            *status2.lock().unwrap() = msg;
        }) {
            Ok((_, label)) => *status.lock().unwrap() = label.to_string(),
            Err(e) => *status.lock().unwrap() = format!("missing: {e}"),
        }
    });
}

/// Decode limits from meta (threads default 2, hwaccel default off).
pub(crate) fn decode_opts_from_meta(conn: &magpie_core::rusqlite::Connection) -> magpie_core::videos::DecodeOpts {
    let threads = db::meta_get(conn, "video_decode_threads")
        .ok()
        .flatten()
        .and_then(|v| v.parse::<u32>().ok())
        .unwrap_or(2);
    let hwaccel = db::meta_get(conn, "video_hwaccel")
        .ok()
        .flatten()
        .map(|v| v == "1")
        .unwrap_or(false);
    magpie_core::videos::DecodeOpts { threads, hwaccel }
}

/// Persist decode limits; they apply from the next decode onwards.
#[tauri::command]
pub(crate) fn set_video_decode(state: State<'_, AppState>, threads: u32, hwaccel: bool) -> Result<(), String> {
    let conn = db::open(&state.db_path).map_err(err_str)?;
    db::meta_set(&conn, "video_decode_threads", &threads.to_string()).map_err(err_str)?;
    db::meta_set(&conn, "video_hwaccel", if hwaccel { "1" } else { "0" }).map_err(err_str)?;
    Ok(())
}

/// Toggle video shot indexing; enabling kicks a pass immediately.
#[tauri::command]
pub(crate) fn set_video_indexing(app: AppHandle, state: State<'_, AppState>, enabled: bool) -> Result<(), String> {
    let conn = db::open(&state.db_path).map_err(err_str)?;
    db::meta_set(&conn, "video_indexing", if enabled { "1" } else { "0" }).map_err(err_str)?;
    drop(conn);
    if enabled {
        spawn_ffmpeg_check(app.clone());
        spawn_video_index(app);
    }
    Ok(())
}

/// Prune linked git worktrees whose main checkout is indexed (default on).
/// Either way the next scan applies it: switching on drops the worktrees'
/// rows as unseen files, switching off walks them again.
#[tauri::command]
pub(crate) fn set_skip_worktrees(app: AppHandle, state: State<'_, AppState>, enabled: bool) -> Result<(), String> {
    let conn = db::open(&state.db_path).map_err(err_str)?;
    db::meta_set(&conn, "skip_worktrees", if enabled { "1" } else { "0" }).map_err(err_str)?;
    drop(conn);
    spawn_local_index(app);
    Ok(())
}

/// The thread cap the model sessions load with (see `magpie_core::threads`).
/// A database that will not open falls back to the default cap rather than
/// to every core: the polite choice is the safe one.
pub(crate) fn index_threads(db_path: &std::path::Path) -> usize {
    db::open(db_path)
        .map(|c| magpie_core::threads::from_meta(&c))
        .unwrap_or(magpie_core::threads::DEFAULT)
}

/// Re-create a loaded model so a load-time setting (the thread cap) applies
/// now rather than after a restart. A load in flight gets one rerun queued
/// through its reinit flag; a model that is off or failed is left alone and
/// picks the setting up whenever it next loads.
///
/// `stop` runs first on both paths, before anything is spawned or queued,
/// so that a load is always in flight once the passes have been told to
/// stop: every load ends in a resume, and a stop can never be left behind
/// with nobody to lift it. Returns whether a reload was started or queued.
pub(crate) fn reload_loaded(
    initing: &AtomicBool,
    reinit: &AtomicBool,
    status: &StdMutex<String>,
    stop: impl FnOnce(),
    spawn: impl FnOnce(),
) -> bool {
    if initing.load(Ordering::SeqCst) {
        stop();
        reinit.store(true, Ordering::SeqCst);
        // the load may have ended between the check and the flag, in which
        // case nobody is left to consume it: consume it here
        if !initing.load(Ordering::SeqCst) && reinit.swap(false, Ordering::SeqCst) {
            spawn();
        }
        return true;
    }
    if *status.lock().unwrap() == "ready" {
        stop();
        spawn();
        return true;
    }
    false
}

/// Cap the CPU threads each model session (text, image, OCR) may use while
/// indexing; 0 = every core. Persisted, then the loaded models are reloaded
/// so the cap applies to the next embed pass, not to the next launch.
#[tauri::command]
pub(crate) async fn set_index_threads(
    app: AppHandle,
    state: State<'_, AppState>,
    threads: u32,
) -> Result<(), String> {
    {
        let conn = state.db.lock().await;
        db::meta_set(&conn, magpie_core::threads::META_KEY, &threads.to_string())
            .map_err(err_str)?;
    }
    apply_index_threads(&app, state.inner());
    Ok(())
}

/// Reload whichever models are loaded so the stored thread cap applies now.
/// The text and image passes hold their model for a whole run, so a reload
/// on its way also tells those passes to end at their next item: the new
/// session swaps in within seconds instead of after the run, and the
/// reload's catch-up pass carries on from where the run stopped. OCR takes
/// its engine per item, so a swap there needs no such help.
pub(crate) fn apply_index_threads(app: &AppHandle, state: &AppState) {
    use magpie_core::threads::{self as th, Model};
    reload_loaded(
        &state.model_initing,
        &state.model_reinit,
        &state.model_status,
        || th::stop(Model::Text),
        || spawn_model_init(app.clone()),
    );
    reload_loaded(
        &state.siglip_initing,
        &state.siglip_reinit,
        &state.siglip_status,
        || th::stop(Model::Image),
        || spawn_siglip_init(app.clone()),
    );
    reload_loaded(
        &state.ocr_initing,
        &state.ocr_reinit,
        &state.ocr_status,
        || {},
        || spawn_ocr_init(app.clone()),
    );
}

// ---------- MCP server for AI assistants ----------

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

/// Watch every registered folder. Events land in `pending`; the ticker
/// turns them into scoped re-indexes. Called at startup and whenever the
/// folder list or the switch changes: a fresh watcher replaces the old one
/// each time, and switching off simply drops it.
pub(crate) fn rewatch(app: &AppHandle) {
    use notify::Watcher;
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
    rewatch(&app);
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

