//! Local models and the indexers they run: semantic, OCR, image and video search.

use crate::*;

/// Switch the model download endpoint (e.g. hf-mirror.com for regions where
/// huggingface.co is unreachable). Retries any failed model init immediately.
#[tauri::command]
pub(crate) async fn set_hf_endpoint(
    app: AppHandle,
    state: State<'_, AppState>,
    endpoint: String,
) -> Result<(), String> {
    let endpoint = endpoint.trim().trim_end_matches('/').to_string();
    if !endpoint.starts_with("https://") {
        return Err("endpoint must be an https:// URL".into());
    }
    {
        let conn = state.db.lock().await;
        db::meta_set(&conn, "hf_endpoint", &endpoint).map_err(err_str)?;
    }
    std::env::set_var("HF_ENDPOINT", &endpoint);
    // retry model init unless the model is already usable. If an init is
    // still running (e.g. wedged against the old endpoint), the spawn guard
    // skips and the reinit flag queues one fresh attempt for when it ends.
    if *state.model_status.lock().unwrap() != "ready" {
        state.model_reinit.store(true, Ordering::SeqCst);
        spawn_model_init(app.clone());
    }
    // an idle image model has nothing to do yet; it loads, from the new
    // endpoint, once something needs it
    let image = state.siglip_status.lock().unwrap().clone();
    if image != "ready" && image != IMAGE_MODEL_IDLE {
        state.siglip_reinit.store(true, Ordering::SeqCst);
        spawn_siglip_init(app);
    }
    Ok(())
}

/// Set by a local user action only. Settings imports cannot select a program.
#[tauri::command(async)]
pub(crate) fn set_tesseract_path(
    app: AppHandle,
    state: State<'_, AppState>,
    path: String,
) -> Result<(), String> {
    let conn = db::open(&state.db_path).map_err(err_str)?;
    let mut engine = state.ocr.lock().unwrap();
    db::meta_set(&conn, "tesseract_path", path.trim()).map_err(err_str)?;
    if db::meta_get(&conn, "ocr_model").map_err(err_str)?.as_deref() == Some("tesseract")
        && db::meta_get(&conn, "ocr_enabled").map_err(err_str)?.as_deref() == Some("1")
    {
        state.ocr_generation.fetch_add(1, Ordering::SeqCst);
        *engine = None;
        drop(engine);
        spawn_ocr_init(app);
    }
    Ok(())
}

/// Background pass: shot-detect + embed every new/changed video in the
/// indexed folders. Needs the image model; holds its lock per video (search
/// degrades to "busy indexing" exactly like bulk image embedding does).
pub(crate) fn spawn_video_index(app: AppHandle) {
    let state = app.state::<AppState>();
    // shots are found through the image model: without it, decoding (and
    // fetching ffmpeg, ~80 MB) buys nothing. It runs again once the model
    // is up (see spawn_siglip_init), so semantic search off or paused costs
    // nothing here (#8)
    if image_blocked(&app, &state).is_some()
        || state.siglip.lock().unwrap().is_none()
        || !selected_image_model(&state.db_path).is_default()
    {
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
                if magpie_core::threads::stopping(magpie_core::threads::Model::Image) {
                    break;
                }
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
                             SELECT ?1, ?2, 0, 0, strftime('%s','now')
                             WHERE EXISTS (SELECT 1 FROM files WHERE id = ?1 AND mtime = ?2 AND path = ?3)
                             ON CONFLICT(file_id) DO UPDATE SET mtime = excluded.mtime",
                            magpie_core::rusqlite::params![file_id, mtime, path],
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

/// The thread cap the model sessions load with (see `magpie_core::threads`).
/// A database that will not open falls back to the default cap rather than
/// to every core: the polite choice is the safe one.
pub(crate) fn index_threads(db_path: &std::path::Path) -> usize {
    db::open(db_path)
        .map(|c| magpie_core::threads::from_meta(&c))
        .unwrap_or(magpie_core::threads::DEFAULT)
}

/// Text model status while semantic search is off or not chosen yet (#8).
pub(crate) const MODEL_OFF: &str = "off";
/// Text model status while semantic search is paused to free memory.
pub(crate) const MODEL_PAUSED: &str = "paused";

/// Semantic search on, off, or not chosen yet (a fresh install before the
/// welcome screen). Read each time: a switch in settings applies at once.
pub(crate) fn semantic_choice(state: &AppState) -> magpie_core::semantic::Choice {
    db::open(&state.db_path)
        .ok()
        .and_then(|c| magpie_core::semantic::choice(&c, &state.model_dir).ok())
        .unwrap_or(magpie_core::semantic::Choice::On)
}

pub(crate) fn image_enabled(state: &AppState) -> bool {
    let text = semantic_choice(state);
    db::open(&state.db_path)
        .and_then(|c| magpie_core::semantic::image_enabled(&c, text))
        .unwrap_or(false)
}

pub(crate) fn text_blocked(app: &AppHandle, state: &AppState) -> Option<&'static str> {
    if semantic_choice(state) != magpie_core::semantic::Choice::On
        || (is_hebrew_local(app)
            && std::env::var("MAGPIE_HEBREW_LOCAL_TEXT_SEMANTIC").as_deref() != Ok("1"))
    {
        Some(MODEL_OFF)
    } else if state.models_paused.load(Ordering::SeqCst) {
        Some(MODEL_PAUSED)
    } else {
        None
    }
}

pub(crate) fn image_blocked(app: &AppHandle, state: &AppState) -> Option<&'static str> {
    if !image_enabled(state)
        || (is_hebrew_local(app)
            && std::env::var("MAGPIE_HEBREW_LOCAL_IMAGE_SEMANTIC").as_deref() != Ok("1"))
    {
        Some(MODEL_OFF)
    } else if state.image_paused.load(Ordering::SeqCst) {
        Some(MODEL_PAUSED)
    } else {
        None
    }
}

fn apply_text(app: &AppHandle) {
    use magpie_core::threads::{self as th, Model};
    let state = app.state::<AppState>();
    if let Some(blocked) = text_blocked(app, &state) {
        th::stop(Model::Text);
        let mut slot = lock_model(&state.embedder, Model::Text);
        *slot = None;
        *state.model_status.lock().unwrap() = blocked.into();
        let _ = app.emit("model-status", blocked);
    } else if *state.model_status.lock().unwrap() != "ready" {
        spawn_model_init(app.clone());
    }
    refresh_tray(app);
}

pub(crate) fn apply_image(app: &AppHandle) {
    use magpie_core::threads::{self as th, Model};
    let state = app.state::<AppState>();
    if let Some(blocked) = image_blocked(app, &state) {
        th::stop(Model::Image);
        let mut slot = lock_model(&state.siglip, Model::Image);
        *slot = None;
        *state.siglip_status.lock().unwrap() = blocked.into();
        let _ = app.emit("model-status", "image");
    } else {
        let mut status = state.siglip_status.lock().unwrap();
        if matches!(status.as_str(), MODEL_OFF | MODEL_PAUSED) || status.starts_with("failed") {
            *status = IMAGE_MODEL_IDLE.into();
        }
        drop(status);
        ensure_image_model(app);
    }
    refresh_tray(app);
}

pub(crate) fn pause_models_now(app: &AppHandle, pause: bool) {
    app.state::<AppState>().models_paused.store(pause, Ordering::SeqCst);
    apply_text(app);
}

/// The tray's "free memory" covers both embedding models.
pub(crate) fn pause_all_models_now(app: &AppHandle, pause: bool) {
    app.state::<AppState>().image_paused.store(pause, Ordering::SeqCst);
    apply_image(app);
    pause_models_now(app, pause);
}

/// Whether the tray offers pause/resume, and whether every enabled model is paused.
pub(crate) fn tray_pause_state(state: &AppState) -> Option<bool> {
    let text = semantic_choice(state) == magpie_core::semantic::Choice::On;
    let image = image_enabled(state);
    (text || image).then(|| {
        (!text || state.models_paused.load(Ordering::SeqCst))
            && (!image || state.image_paused.load(Ordering::SeqCst))
    })
}

#[tauri::command(async)]
pub(crate) fn pause_semantic(app: AppHandle, pause: bool) -> Result<(), String> {
    pause_models_now(&app, pause);
    Ok(())
}

#[tauri::command(async)]
pub(crate) fn pause_image_semantic(app: AppHandle, pause: bool) -> Result<(), String> {
    app.state::<AppState>().image_paused.store(pause, Ordering::SeqCst);
    apply_image(&app);
    Ok(())
}

#[tauri::command(async)]
pub(crate) fn set_image_semantic(app: AppHandle, state: State<'_, AppState>, enabled: bool) -> Result<(), String> {
    let conn = db::open(&state.db_path).map_err(err_str)?;
    db::meta_set(&conn, magpie_core::semantic::IMAGE_META_KEY, if enabled { "1" } else { "0" })
        .map_err(err_str)?;
    state.image_paused.store(false, Ordering::SeqCst);
    apply_image(&app);
    Ok(())
}

#[tauri::command(async)]
pub(crate) fn set_semantic(app: AppHandle, state: State<'_, AppState>, enabled: bool) -> Result<(), String> {
    let conn = db::open(&state.db_path).map_err(err_str)?;
    let previous = magpie_core::semantic::choice(&conn, &state.model_dir).map_err(err_str)?;
    magpie_core::semantic::set_text_independently(&conn, previous, enabled).map_err(err_str)?;
    state.models_paused.store(false, Ordering::SeqCst);
    apply_text(&app);
    if previous == magpie_core::semantic::Choice::Undecided {
        apply_image(&app);
    }
    Ok(())
}

pub(crate) fn selected_text_model(db_path: &Path) -> &'static magpie_core::models::TextModel {
    db::open(db_path)
        .ok()
        .and_then(|c| magpie_core::models::selected_text(&c).ok())
        .unwrap_or_else(magpie_core::models::default_text)
}

pub(crate) fn selected_image_model(db_path: &Path) -> &'static magpie_core::models::ImageModel {
    db::open(db_path)
        .ok()
        .and_then(|c| magpie_core::models::selected_image(&c).ok())
        .unwrap_or_else(magpie_core::models::default_image)
}

/// The isolated build fetches pinned snapshots only when asked to.
fn hebrew_local_downloads() -> bool {
    std::env::var("MAGPIE_HEBREW_LOCAL_MODEL_DOWNLOADS").as_deref() == Ok("1")
}

/// Download reads poll cancellation per buffer; the check opens the
/// database, so it runs at most four times a second and latches.
fn throttled(check: impl Fn() -> bool) -> impl Fn() -> bool {
    let next = std::cell::Cell::new(std::time::Instant::now());
    let stop = std::cell::Cell::new(false);
    move || {
        if !stop.get() && std::time::Instant::now() >= next.get() {
            next.set(std::time::Instant::now() + std::time::Duration::from_millis(250));
            stop.set(check());
        }
        stop.get()
    }
}

/// A new selection drops the loaded session, shows the new space at once
/// (keyword-only until its model is ready) and loads the replacement. A
/// load still running for the old choice cancels itself and is discarded.
pub(crate) fn switch_text_model(app: &AppHandle) {
    use magpie_core::threads::{self as th, Model};
    let state = app.state::<AppState>();
    th::stop(Model::Text);
    *lock_model(&state.embedder, Model::Text) = None;
    *state.model_status.lock().unwrap() = "loading".into();
    reload_store(&state.db_path, &state.store);
    apply_text(app);
}

pub(crate) fn switch_image_model(app: &AppHandle) {
    use magpie_core::threads::{self as th, Model};
    let state = app.state::<AppState>();
    th::stop(Model::Image);
    *lock_model(&state.siglip, Model::Image) = None;
    *state.siglip_status.lock().unwrap() = IMAGE_MODEL_IDLE.into();
    reload_store(&state.db_path, &state.store);
    apply_image(app);
    let _ = app.emit("model-status", "image");
}

#[tauri::command(async)]
pub(crate) fn set_text_model(app: AppHandle, state: State<'_, AppState>, key: String) -> Result<(), String> {
    let spec = magpie_core::models::text_model(&key).ok_or("unknown text model")?;
    let conn = db::open(&state.db_path).map_err(err_str)?;
    if magpie_core::models::selected_text(&conn).map_err(err_str)?.key == spec.key {
        return Ok(());
    }
    db::meta_set(&conn, magpie_core::models::TEXT_MODEL_META, spec.key).map_err(err_str)?;
    switch_text_model(&app);
    Ok(())
}

#[tauri::command(async)]
pub(crate) fn set_image_model(app: AppHandle, state: State<'_, AppState>, key: String) -> Result<(), String> {
    let spec = magpie_core::models::image_model(&key).ok_or("unknown image model")?;
    let conn = db::open(&state.db_path).map_err(err_str)?;
    if magpie_core::models::selected_image(&conn).map_err(err_str)?.key == spec.key {
        return Ok(());
    }
    db::meta_set(&conn, magpie_core::models::IMAGE_MODEL_META, spec.key).map_err(err_str)?;
    switch_image_model(&app);
    Ok(())
}

/// Catalog rows for the settings page: what each choice costs and whether
/// its pinned files are already on disk.
pub(crate) fn model_catalog(state: &AppState) -> serde_json::Value {
    let dir = &state.model_dir;
    let text: Vec<_> = magpie_core::models::TEXT_MODELS.iter().map(|m| json!({
        "key": m.key, "label": m.label, "dim": m.dim,
        "download_mb": m.download_bytes() / 1_000_000,
        "downloaded": magpie_core::models::snapshot_ready(&m.snapshot(dir), &m.files()),
    })).collect();
    let image: Vec<_> = magpie_core::models::IMAGE_MODELS.iter().map(|m| json!({
        "key": m.key, "label": m.label, "dim": m.dim,
        "download_mb": m.download_bytes() / 1_000_000,
        "downloaded": magpie_core::models::snapshot_ready(&m.snapshot(dir), &m.files()),
    })).collect();
    json!({
        "text": text,
        "image": image,
        "text_selected": selected_text_model(&state.db_path).key,
        "image_selected": selected_image_model(&state.db_path).key,
    })
}

pub(crate) fn apply_semantic(app: &AppHandle) {
    let state = app.state::<AppState>();
    state.models_paused.store(false, Ordering::SeqCst);
    state.image_paused.store(false, Ordering::SeqCst);
    apply_text(app);
    apply_image(app);
}

/// Load the embedding model in the background, then embed anything pending.
pub(crate) fn spawn_model_init(app: AppHandle) {
    let state = app.state::<AppState>();
    if let Some(s) = text_blocked(&app, &state) {
        *state.model_status.lock().unwrap() = s.into();
        let _ = app.emit("model-status", s);
        return;
    }
    if state.model_initing.swap(true, Ordering::SeqCst) {
        return; // an init is already running; model_reinit may queue a rerun
    }
    *state.model_status.lock().unwrap() = "loading".into();
    let embedder = state.embedder.clone();
    let status = state.model_status.clone();
    let model_dir = state.model_dir.clone();
    let db_path = state.db_path.clone();
    let store = state.store.clone();
    let initing = state.model_initing.clone();
    let reinit = state.model_reinit.clone();
    let threads = index_threads(&db_path);
    let spec = selected_text_model(&db_path);
    let _ = app.emit("model-status", "loading");
    tauri::async_runtime::spawn(async move {
        let init = tokio::task::spawn_blocking({
            let model_dir = model_dir.clone();
            let status = status.clone();
            let app = app.clone();
            let db_path = db_path.clone();
            move || {
                let mut last = String::new();
                let mut progress = |msg: String| {
                    // percent strings repeat per read; only surface changes
                    if msg != last {
                        last = msg.clone();
                        let mut current = status.lock().unwrap();
                        if text_blocked(&app, &app.state::<AppState>()).is_none() {
                            *current = msg;
                            let _ = app.emit("model-status", "text");
                        }
                    }
                };
                let cancelled = throttled(|| {
                    text_blocked(&app, &app.state::<AppState>()).is_some()
                        || selected_text_model(&db_path).key != spec.key
                });
                let download = !is_hebrew_local(&app);
                if !download && hebrew_local_downloads() {
                    magpie_core::models::fetch_snapshot(
                        spec.repo, spec.revision, &spec.snapshot(&model_dir), &spec.files(),
                        &mut progress, &cancelled,
                    )?;
                }
                Embedder::load(&model_dir, spec, threads, download, &mut progress, &cancelled)
            }
        })
        .await;
        // Store it under the model's lock, checking under that same lock that
        // it may still load: a pause sets its flag first and then takes this
        // lock to unload, so it either sees the model stored or this sees the
        // flag. Checked before taking the lock, a pause landing in between
        // found nothing to unload and the model stayed in memory (T34).
        let kept = match init {
            Ok(Ok(e)) => {
                let mut slot = embedder.lock().unwrap();
                if text_blocked(&app, &app.state::<AppState>()).is_none()
                    && e.namespace() == selected_text_model(&db_path).namespace
                {
                    *slot = Some(e);
                    if !reinit.load(Ordering::SeqCst) {
                        magpie_core::threads::resume(magpie_core::threads::Model::Text);
                    }
                    *status.lock().unwrap() = "ready".into();
                    Ok(Ok(true))
                } else {
                    Ok(Ok(false)) // switched off, paused or replaced while it loaded
                }
            }
            Ok(Err(_)) if selected_text_model(&db_path).key != spec.key => Ok(Ok(false)),
            Ok(Err(e)) => Ok(Err(e)),
            Err(e) => Err(e),
        };
        match kept {
            Ok(Ok(false)) => {
                initing.store(false, Ordering::SeqCst);
                if text_blocked(&app, &app.state::<AppState>()).is_none() {
                    spawn_model_init(app.clone());
                }
            }
            Ok(Ok(true)) => {
                log::info!("semantic model {} ready ({threads} threads)", spec.key);
                let _ = app.emit("model-status", "ready");
                initing.store(false, Ordering::SeqCst);
                // a load-time setting (thread cap, mirror) changed while this
                // load ran: load once more before catching up, so the
                // catch-up runs on the final session. The passes stay
                // stopped until that load has swapped its session in.
                if reinit.swap(false, Ordering::SeqCst) {
                    spawn_model_init(app.clone());
                    return;
                }
                // catch up on vectors for repos/files ingested while the model was absent
                let app2 = app.clone();
                let catchup_path = db_path.clone();
                let done = tokio::task::spawn_blocking(move || -> Result<usize> {
                    let conn = db::open(&catchup_path)?;
                    // minutes of work on a first launch (browser history):
                    // done in rounds that give the model to a waiting pass
                    run_yielding(magpie_core::threads::Model::Text, || {
                        let mut guard = embedder.lock().unwrap();
                        let Some(e) = guard.as_mut() else { return Ok(0) };
                        let repos = sync::embed_pending(&conn, e, |p| {
                            let _ = app2.emit("sync-progress", &p);
                        })?;
                        let files_n = files::embed_pending_files(&conn, e, |done, total| {
                            if total > 0 {
                                let _ = app2.emit(
                                    "local-progress",
                                    json!({ "stage": "embed", "done": done, "total": total }),
                                );
                            }
                        })?;
                        let bm = bookmarks::embed_pending_bookmarks(&conn, e, |_, _| {})?;
                        let hi = history::embed_pending_history(&conn, e, |_, _| {})?;
                        let cl = clips::embed_pending_clips(&conn, e, |_, _| {})?;
                        Ok(repos + files_n + bm + hi + cl)
                    })
                })
                .await;
                reload_store(&db_path, &store);
                // close out any progress state the catch-up opened; without
                // these the UI spinner never stops
                let _ = app.emit("sync-done", json!({ "catchup": true }));
                let _ = app.emit("local-done", json!({ "catchup": true }));
                if let Ok(Ok(n)) = done {
                    if n > 0 {
                        let _ = app.emit("embed-caught-up", n);
                    }
                }
            }
            Ok(Err(e)) => {
                log::error!("semantic model init failed: {e}");
                let msg = text_blocked(&app, &app.state::<AppState>())
                    .map(str::to_owned).unwrap_or_else(|| format!("failed: {e}"));
                *status.lock().unwrap() = msg.clone();
                let _ = app.emit("model-status", msg);
                initing.store(false, Ordering::SeqCst);
                // whatever model is loaded stays in use; let its passes run
                magpie_core::threads::resume(magpie_core::threads::Model::Text);
                if reinit.swap(false, Ordering::SeqCst) {
                    // a setting changed while this attempt ran; try once more
                    spawn_model_init(app.clone());
                }
            }
            Err(e) => {
                log::error!("semantic model init task panicked: {e}");
                let msg = text_blocked(&app, &app.state::<AppState>())
                    .map(str::to_owned).unwrap_or_else(|| format!("failed: {e}"));
                *status.lock().unwrap() = msg.clone();
                let _ = app.emit("model-status", msg);
                initing.store(false, Ordering::SeqCst);
                magpie_core::threads::resume(magpie_core::threads::Model::Text);
            }
        }
    });
}

/// Load the OCR models in the background (downloading on first run), then
/// sweep any images that are waiting for text extraction.
pub(crate) fn spawn_ocr_init(app: AppHandle) {
    let state = app.state::<AppState>();
    if state.ocr_initing.swap(true, Ordering::SeqCst) {
        state.ocr_reinit.store(true, Ordering::SeqCst);
        return;
    }
    let generation = state.ocr_generation.load(Ordering::SeqCst);
    let ocr = state.ocr.clone();
    let status = state.ocr_status.clone();
    let model_dir = state.model_dir.clone();
    let initing = state.ocr_initing.clone();
    let reinit = state.ocr_reinit.clone();
    let db_path = state.db_path.clone();
    let local_only = is_hebrew_local(&app);
    let threads = index_threads(&state.db_path);
    tauri::async_runtime::spawn(async move {
        *status.lock().unwrap() = "loading".into();
        let init = tokio::task::spawn_blocking({
            let model_dir = model_dir.clone();
            let status = status.clone();
            let app = app.clone();
            move || -> Result<OcrEngine> {
                use magpie_core::ocr;
                let conn = db::open(&db_path)?;
                let model_id = db::meta_get(&conn, "ocr_model")?
                    .unwrap_or_else(|| ocr::OCR_MODEL_ID.into());
                if model_id == "tesseract" {
                    let path = db::meta_get(&conn, "tesseract_path")?.unwrap_or_default();
                    return ocr::tesseract::Tesseract::new(&path).map(OcrEngine::Tesseract);
                }
                if local_only {
                    ocr::require_local_model(&model_dir, &model_id)?;
                }
                let mut last = String::new();
                let engine = ocr::Ocr::new_with_model(&model_dir, &model_id, threads, &mut |msg| {
                    if msg != last {
                        last = msg.clone();
                        *status.lock().unwrap() = msg.clone();
                        let _ = app.emit("model-status", msg);
                    }
                })?;
                let revision = if model_id == "rivok-hebrew" {
                    format!("{model_id}:1:{}", ocr::RIVOK_REVISION)
                } else {
                    format!("{model_id}:1")
                };
                Ok(OcrEngine::Onnx(Box::new(engine), revision))
            }
        })
        .await;
        {
            let state = app.state::<AppState>();
            let mut slot = ocr.lock().unwrap();
            if state.ocr_generation.load(Ordering::SeqCst) == generation {
                match init {
                    Ok(Ok(engine)) => {
                        // the user may have toggled OCR off while the download ran;
                        // installing the engine anyway would keep extracting forever
                        let still_on = !reinit.load(Ordering::SeqCst) && {
                            let state = app.state::<AppState>();
                            db::open(&state.db_path)
                                .ok()
                                .and_then(|c| db::meta_get(&c, "ocr_enabled").ok().flatten())
                                .map(|v| v == "1")
                                .unwrap_or(false)
                        };
                        if still_on {
                            *slot = Some(engine);
                            *status.lock().unwrap() = "ready".into();
                            log::info!("ocr engine ready");
                        } else {
                            *status.lock().unwrap() = String::new();
                        }
                    }
                    Ok(Err(e)) => {
                        log::error!("ocr init failed: {e}");
                        *status.lock().unwrap() = format!("failed: {e}");
                    }
                    Err(e) => {
                        log::error!("ocr init task panicked: {e}");
                        *status.lock().unwrap() = format!("failed: {e}");
                    }
                }
            }
        }
        initing.store(false, Ordering::SeqCst);
        // a load-time setting changed while this load ran: once more
        if reinit.swap(false, Ordering::SeqCst) {
            spawn_ocr_init(app.clone());
        } else if ocr.lock().unwrap().is_some() {
            spawn_ocr_index(app.clone());
        }
        let _ = app.emit("model-status", "ocr");
    });
}

fn retry_ocr_read(mut extract: impl FnMut() -> Result<String>) -> Result<String> {
    for delay in [100, 300, 900] {
        match extract() {
            Err(error) if magpie_core::ocr::retryable_read_error(&error) => {
                std::thread::sleep(std::time::Duration::from_millis(delay));
            }
            result => return result,
        }
    }
    extract()
}

fn ocr_result(result: Result<String>, row_id: i64) -> Option<String> {
    match result {
        Ok(text) if !text.trim().is_empty() => Some(text),
        Ok(_) => None,
        Err(error) => {
            log::warn!("OCR row {row_id}: {error}");
            None
        }
    }
}

fn extract_pdf_ocr(engine: &mut OcrEngine, path: &Path) -> Result<String> {
    let (pages, native) = files::pdf_ocr_plan(path)
        .ok_or_else(|| anyhow::anyhow!("could not parse PDF for OCR"))?;
    let images = files::pdf_page_images_iter(path, &pages, 50)?;
    join_pdf_pages(&native, images.map(|image| image.map(|image| engine.extract_text(&image))), 2_000_000)
}

/// Native text plus each recognized page, capped at `limit` characters.
/// Undecodable (`None`) and failed pages are skipped.
fn join_pdf_pages(
    native: &str,
    pages: impl Iterator<Item = Option<Result<String>>>,
    limit: usize,
) -> Result<String> {
    let mut text = String::new();
    let mut remaining = limit;
    let mut append = |output: &mut String, value: &str| {
        for ch in value.chars().take(remaining) {
            output.push(ch);
            remaining -= 1;
        }
        remaining > 0
    };
    let mut found = false;
    let mut failed = 0;
    for page in pages {
        let recognized = match page {
            Some(Ok(recognized)) => recognized,
            Some(Err(error)) => {
                log::warn!("PDF page OCR failed: {error}");
                failed += 1;
                continue;
            }
            None => {
                failed += 1;
                continue;
            }
        };
        if recognized.trim().is_empty() {
            continue;
        }
        if !found {
            found = true;
            if !append(&mut text, native) {
                break;
            }
        }
        if !append(&mut text, "\n") || !append(&mut text, &recognized) {
            break;
        }
    }
    // Nothing recognized because pages failed: keep the previous OCR text.
    if !found && failed > 0 {
        anyhow::bail!("no scheduled PDF page could be recognized ({failed} failed)");
    }
    Ok(text)
}

/// Resume extraction in bounded batches and keep successful text on failure.
pub(crate) fn spawn_ocr_index(app: AppHandle) {
    let state = app.state::<AppState>();
    state.ocr_index_requested.store(true, Ordering::SeqCst);
    if state.ocr_indexing.swap(true, Ordering::SeqCst) {
        return;
    }
    state.ocr_index_requested.store(false, Ordering::SeqCst);
    let ocr = state.ocr.clone();
    let db_path = state.db_path.clone();
    let indexing = state.ocr_indexing.clone();
    tauri::async_runtime::spawn(async move {
        let worked = tokio::task::spawn_blocking(move || -> Result<usize> {
            let conn = db::open(&db_path)?;
            use magpie_core::rusqlite::params;

            let Some(revision) = ocr.lock().unwrap().as_ref().map(|e| e.revision().to_owned()) else {
                return Ok(0);
            };
            let mut done = 0;
            let mut cursor = 0;
            loop {
                let pdf_on = db::meta_get(&conn, "ocr_pdf")?.as_deref() == Some("1");
                let pending = {
                    let mut stmt = conn.prepare(
                        "SELECT id, path, mtime, lower(ext), size FROM files
                         WHERE (lower(ext) IN ('jpg','jpeg','png','webp','bmp','gif')
                                OR (?2 AND lower(ext) = 'pdf'))
                           AND (ocr_mtime IS NOT mtime OR ocr_attempt_revision IS NOT ?1)
                           AND id > ?3
                         ORDER BY id LIMIT 32",
                    )?;
                    let rows = stmt.query_map(params![revision, pdf_on, cursor], |r| {
                        Ok((r.get::<_, i64>(0)?, r.get::<_, String>(1)?,
                            r.get::<_, i64>(2)?, r.get::<_, String>(3)?, r.get::<_, i64>(4)?))
                    })?;
                    rows.collect::<magpie_core::rusqlite::Result<Vec<_>>>()?
                };
                if pending.is_empty() {
                    break;
                }
                for (id, path, mtime, ext, size) in pending {
                    cursor = id;
                    if ext == "pdf" && db::meta_get(&conn, "ocr_pdf")?.as_deref() != Some("1") {
                        continue;
                    }
                    let mut guard = ocr.lock().unwrap();
                    let Some(engine) = guard.as_mut().filter(|e| e.revision() == revision) else {
                        return Ok(done);
                    };
                    let path = Path::new(&path);
                    let result = retry_ocr_read(|| {
                        if ext == "pdf" {
                            // Check readability while the I/O error still has its type.
                            std::fs::File::open(path)?;
                            extract_pdf_ocr(engine, path)
                        } else {
                            engine.extract_text_from_path(path)
                        }
                    });
                    if result.as_ref().err().is_some_and(magpie_core::ocr::retryable_read_error) {
                        log::warn!("OCR row {id}: file temporarily unavailable, will retry on a later pass");
                        continue;
                    }
                    let text = ocr_result(result, id);
                    conn.execute(
                        "UPDATE files SET content = coalesce(?4, content), ocr_mtime = ?2,
                             ocr_attempt_revision = ?3,
                             ocr_revision = CASE WHEN ?4 IS NULL THEN ocr_revision ELSE ?3 END
                         WHERE id = ?1 AND mtime = ?2 AND path = ?5 AND size = ?6",
                        params![id, mtime, revision, text, path.to_string_lossy(), size],
                    )?;
                    done += 1;
                }
            }

            let decode = decode_opts_from_meta(&conn);
            loop {
                let batch = {
                    let mut stmt = conn.prepare(
                        "SELECT s.id, f.path, f.mtime, s.ts_ms FROM video_shots s
                         JOIN files f ON f.id = s.file_id
                         WHERE s.ocr_attempt_revision IS NOT ?1
                         ORDER BY s.id LIMIT 32",
                    )?;
                    let rows = stmt.query_map([&revision], |r| {
                        Ok((r.get::<_, i64>(0)?, r.get::<_, String>(1)?,
                            r.get::<_, i64>(2)?, r.get::<_, i64>(3)?))
                    })?;
                    rows.collect::<magpie_core::rusqlite::Result<Vec<_>>>()?
                };
                if batch.is_empty() {
                    break;
                }
                for (id, path, mtime, ts_ms) in batch {
                    let mut guard = ocr.lock().unwrap();
                    let Some(engine) = guard.as_mut().filter(|e| e.revision() == revision) else {
                        return Ok(done);
                    };
                    let result = magpie_core::videos::frame_at_sized(&path, ts_ms, decode, 960)
                        .and_then(|img| engine.extract_text(&img));
                    let text = ocr_result(result, id);
                    conn.execute(
                        "UPDATE video_shots SET ocr_text = coalesce(?3, ocr_text),
                             ocr_attempt_revision = ?2,
                             ocr_revision = CASE WHEN ?3 IS NULL THEN ocr_revision ELSE ?2 END
                         WHERE id = ?1 AND ts_ms = ?4 AND EXISTS (
                             SELECT 1 FROM files WHERE id = file_id AND path = ?5 AND mtime = ?6
                         )",
                        params![id, revision, text, ts_ms, path, mtime],
                    )?;
                    done += 1;
                }
            }
            Ok(done)
        })
        .await;
        if matches!(worked, Ok(Ok(n)) if n > 0) {
            let _ = app.emit("local-done", json!({ "ocr": true }));
            let state = app.state::<AppState>();
            let path = state.db_path.clone();
            let store = state.store.clone();
            let embedder = state.embedder.clone();
            tokio::task::spawn_blocking(move || {
                let result = run_yielding(magpie_core::threads::Model::Text, || {
                    let mut model = embedder.lock().unwrap();
                    let Some(model) = model.as_mut() else { return Ok(0) };
                    let conn = db::open(&path)?;
                    files::embed_pending_files(&conn, model, |_, _| {})
                });
                if let Err(error) = result {
                    log::warn!("OCR text embedding pass failed: {error}");
                }
                reload_store(&path, &store);
            });
        }
        match worked {
            Ok(Ok(n)) if n > 0 => log::info!("OCR attempted {n} rows"),
            Ok(Ok(_)) => {}
            Ok(Err(error)) => log::warn!("OCR pass failed: {error}"),
            Err(error) => log::error!("OCR worker panicked: {error}"),
        }
        indexing.store(false, Ordering::SeqCst);
        if app.state::<AppState>().ocr_index_requested.load(Ordering::SeqCst) {
            spawn_ocr_index(app);
        }
    });
}

/// SigLIP status while nothing needs it: not loaded, not loading. Issue #4:
/// the model sat in memory for users who index no images at all.
pub(crate) const IMAGE_MODEL_IDLE: &str = "idle";

/// Load the image model if it is idle and something now needs it. Called
/// wherever the need can appear: after an index pass (new images or videos),
/// when an image lands on the clipboard history, and when the user searches
/// by an image. A model that is loading, ready or failed is left alone.
pub(crate) fn ensure_image_model(app: &AppHandle) -> bool {
    let state = app.state::<AppState>();
    if image_blocked(app, &state).is_some() || *state.siglip_status.lock().unwrap() != IMAGE_MODEL_IDLE {
        return false;
    }
    let needed = db::open(&state.db_path)
        .ok()
        .and_then(|c| files::needs_image_model(&c).ok())
        .unwrap_or(false);
    if needed {
        log::info!("image model needed now; loading it");
        spawn_siglip_init(app.clone());
    }
    needed
}

/// Load SigLIP in the background, then embed any images that are waiting.
pub(crate) fn spawn_siglip_init(app: AppHandle) {
    let state = app.state::<AppState>();
    if let Some(blocked) = image_blocked(&app, &state) {
        *state.siglip_status.lock().unwrap() = blocked.into();
        let _ = app.emit("model-status", "image");
        return;
    }
    if state.siglip_initing.swap(true, Ordering::SeqCst) {
        return; // an init is already running; siglip_reinit may queue a rerun
    }
    *state.siglip_status.lock().unwrap() = "loading".into();
    let siglip = state.siglip.clone();
    let status = state.siglip_status.clone();
    let model_dir = state.model_dir.clone();
    let db_path = state.db_path.clone();
    let store = state.store.clone();
    let initing = state.siglip_initing.clone();
    let reinit = state.siglip_reinit.clone();
    let threads = index_threads(&db_path);
    let spec = selected_image_model(&db_path);
    let _ = app.emit("model-status", "loading");
    tauri::async_runtime::spawn(async move {
        *status.lock().unwrap() = "loading".into();
        let init = tokio::task::spawn_blocking({
            let model_dir = model_dir.clone();
            let status = status.clone();
            let app = app.clone();
            let db_path = db_path.clone();
            move || {
                let mut last = String::new();
                let mut progress = |msg: String| {
                    if msg != last {
                        last = msg.clone();
                        let mut current = status.lock().unwrap();
                        if image_blocked(&app, &app.state::<AppState>()).is_none() {
                            *current = msg;
                            let _ = app.emit("model-status", "image");
                        }
                    }
                };
                let cancelled = throttled(|| {
                    image_blocked(&app, &app.state::<AppState>()).is_some()
                        || selected_image_model(&db_path).key != spec.key
                });
                let download = !is_hebrew_local(&app);
                if !download && hebrew_local_downloads() {
                    magpie_core::models::fetch_snapshot(
                        spec.repo, spec.revision, &spec.snapshot(&model_dir), &spec.files(),
                        &mut progress, &cancelled,
                    )?;
                }
                Siglip::load(&model_dir, spec, threads, download, &mut progress, &cancelled)
            }
        })
        .await;
        // stored under the model's lock, checked under it (see spawn_model_init)
        let kept = match init {
            Ok(Ok(s)) => {
                let mut slot = siglip.lock().unwrap();
                if image_blocked(&app, &app.state::<AppState>()).is_none()
                    && s.namespace() == selected_image_model(&db_path).namespace
                {
                    *slot = Some(s);
                    if !reinit.load(Ordering::SeqCst) {
                        magpie_core::threads::resume(magpie_core::threads::Model::Image);
                    }
                    *status.lock().unwrap() = "ready".into();
                    Ok(Ok(true))
                } else {
                    Ok(Ok(false)) // switched off, paused or replaced while it loaded
                }
            }
            Ok(Err(_)) if selected_image_model(&db_path).key != spec.key => Ok(Ok(false)),
            Ok(Err(e)) => Ok(Err(e)),
            Err(e) => Err(e),
        };
        match kept {
            Ok(Ok(false)) => {
                initing.store(false, Ordering::SeqCst);
                if image_blocked(&app, &app.state::<AppState>()).is_none() {
                    spawn_siglip_init(app.clone());
                }
            }
            Ok(Ok(true)) => {
                let _ = app.emit("model-status", "image-ready");
                initing.store(false, Ordering::SeqCst);
                // a load-time setting changed while this load ran: load once
                // more before catching up (see spawn_model_init)
                if reinit.swap(false, Ordering::SeqCst) {
                    spawn_siglip_init(app.clone());
                    return;
                }
                let app2 = app.clone();
                let catchup_path = db_path.clone();
                let done = tokio::task::spawn_blocking(move || -> Result<usize> {
                    let conn = db::open(&catchup_path)?;
                    // rounds that give the model to a waiting index pass
                    run_yielding(magpie_core::threads::Model::Image, || {
                        match siglip.lock().unwrap().as_mut() {
                            Some(s) => files::embed_pending_images(&conn, s, |done, total| {
                                if total > 0 {
                                    let _ = app2.emit(
                                        "local-progress",
                                        json!({ "stage": "embed-images", "done": done, "total": total }),
                                    );
                                }
                            }),
                            None => Ok(0),
                        }
                    })
                })
                .await;
                reload_store(&db_path, &store);
                let _ = app.emit("local-done", json!({ "catchup": true }));
                if let Ok(Ok(n)) = done {
                    if n > 0 {
                        let _ = app.emit("embed-caught-up", n);
                    }
                }
                // image model is up → catch up image clips, then sweep videos
                {
                    let siglip2 = app.state::<AppState>().siglip.clone();
                    let path2 = db_path.clone();
                    let store2 = store.clone();
                    tokio::task::spawn_blocking(move || {
                        if let Ok(conn) = db::open(&path2) {
                            // batches of 64 until none are left, in rounds
                            // that give the model to a waiting index pass
                            let _ = run_yielding(magpie_core::threads::Model::Image, || {
                                let mut guard = siglip2.lock().unwrap();
                                let Some(s) = guard.as_mut() else { return Ok(0) };
                                let mut n = 0;
                                loop {
                                    let batch = clips::embed_pending_image_clips(&conn, s)?;
                                    if batch == 0 {
                                        return Ok(n);
                                    }
                                    n += batch;
                                }
                            });
                        }
                        reload_store(&path2, &store2);
                    });
                }
                spawn_video_index(app.clone());
            }
            Ok(Err(e)) => {
                let msg = image_blocked(&app, &app.state::<AppState>())
                    .map(str::to_owned).unwrap_or_else(|| format!("failed: {e}"));
                *status.lock().unwrap() = msg;
                let _ = app.emit("model-status", "image-failed");
                initing.store(false, Ordering::SeqCst);
                // whatever model is loaded stays in use; let its passes run
                magpie_core::threads::resume(magpie_core::threads::Model::Image);
                if reinit.swap(false, Ordering::SeqCst) {
                    spawn_siglip_init(app.clone());
                }
            }
            Err(e) => {
                let msg = image_blocked(&app, &app.state::<AppState>())
                    .map(str::to_owned).unwrap_or_else(|| format!("failed: {e}"));
                *status.lock().unwrap() = msg;
                let _ = app.emit("model-status", "image-failed");
                initing.store(false, Ordering::SeqCst);
                magpie_core::threads::resume(magpie_core::threads::Model::Image);
            }
        }
    });
}

// ---------- window / tray / shortcut ----------

/// Sub-switch: also OCR scanned PDFs (pages pdf-inspector routes to OCR).
/// Separate from the main toggle because large scans are slow — the user
/// decides. Off by default.
#[tauri::command]
pub(crate) fn set_ocr_pdf(app: AppHandle, state: State<'_, AppState>, enabled: bool) -> Result<(), String> {
    let conn = db::open(&state.db_path).map_err(err_str)?;
    db::meta_set(&conn, "ocr_pdf", if enabled { "1" } else { "0" }).map_err(err_str)?;
    if enabled {
        spawn_ocr_index(app); // no-op until the engine is up
    }
    Ok(())
}

/// Toggle OCR text extraction for indexed images. Turning it on downloads
/// the models (first run) and sweeps pending images; turning it off drops
/// the engine — extracted text stays searchable until a folder rebuild.
#[tauri::command(async)]
pub(crate) fn set_ocr(
    app: AppHandle,
    state: State<'_, AppState>,
    enabled: bool,
    model: String,
) -> Result<(), String> {
    if !magpie_core::ocr::is_known_model(&model) {
        return Err(format!("unknown OCR model {model:?}"));
    }
    let conn = db::open(&state.db_path).map_err(err_str)?;
    let mut engine = state.ocr.lock().unwrap();
    let tx = db::write_tx(&conn).map_err(err_str)?;
    db::meta_set(&tx, "ocr_enabled", if enabled { "1" } else { "0" }).map_err(err_str)?;
    db::meta_set(&tx, "ocr_model", &model).map_err(err_str)?;
    tx.commit().map_err(err_str)?;
    state.ocr_generation.fetch_add(1, Ordering::SeqCst);
    *engine = None;
    *state.ocr_status.lock().unwrap() = String::new();
    drop(engine);
    if enabled {
        spawn_ocr_init(app);
    }
    Ok(())
}

#[cfg(test)]
mod ocr_retry_tests {
    use super::*;

    #[test]
    fn ocr_read_recovers_after_a_transient_io_error() {
        let mut calls = 0;
        let recognized = retry_ocr_read(|| {
            calls += 1;
            if calls == 1 {
                return Err(std::io::Error::from(std::io::ErrorKind::WouldBlock).into());
            }
            Ok("recognized".into())
        }).unwrap();
        assert_eq!(calls, 2);
        assert_eq!(recognized, "recognized");
    }

    #[test]
    fn pdf_pages_that_fail_are_skipped_and_all_failing_keeps_previous_text() {
        let page = |text: &str| Some(Ok(text.to_string()));
        let failed = || Some(Err(anyhow::anyhow!("decode")));
        let partial = join_pdf_pages("native", [page("one"), failed(), None, page(" "), page("two")].into_iter(), 100);
        assert_eq!(partial.unwrap(), "native\none\ntwo");
        assert!(join_pdf_pages("native", [failed(), None].into_iter(), 100).is_err());
        assert_eq!(join_pdf_pages("native", [page("")].into_iter(), 100).unwrap(), "");
        assert_eq!(join_pdf_pages("ab", [page("שלום עולם")].into_iter(), 6).unwrap(), "ab\nשלו");
    }
}
