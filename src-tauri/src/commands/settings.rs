//! Settings export/import, the status the settings page reads, and app-level switches.

use crate::*;

/// Backend halves of a settings snapshot: exportable meta keys. The GitHub
/// token is deliberately NEVER exported.
pub(crate) const EXPORTABLE_META: &[&str] = &[
    "app_aliases",
    "video_indexing",
    "video_decode_threads",
    "video_hwaccel",
    "ui_lang",
    "clipboard_enabled",
    "clip_retention_days",
    "clip_max_entries",
    "max_file_mb",
    "hf_endpoint",
    "ocr_enabled",
    "ocr_model",
    "ocr_pdf",
    "skip_worktrees",
    "index_threads",
    "watch_enabled",
    "rescan_minutes",
    "term_notify",
    magpie_core::semantic::META_KEY,
    magpie_core::semantic::IMAGE_META_KEY,
    magpie_core::models::TEXT_MODEL_META,
    magpie_core::models::IMAGE_MODEL_META,
    magpie_core::edit::META_KEY,
    magpie_core::workspace::META_KEY,
    magpie_core::scripts::META_KEY,
    magpie_core::pins::META_KEY,
];

/// Write a settings snapshot (backend meta + the frontend's localStorage
/// half, passed in) to a JSON file the user picked.
#[tauri::command]
pub(crate) async fn export_settings(
    state: State<'_, AppState>,
    path: String,
    frontend: serde_json::Value,
) -> Result<(), String> {
    let conn = state.db.lock().await;
    let mut meta = serde_json::Map::new();
    for key in EXPORTABLE_META {
        if let Some(v) = db::meta_get(&conn, key).map_err(err_str)? {
            meta.insert((*key).into(), serde_json::Value::String(v));
        }
    }
    let text = magpie_core::semantic::choice(&conn, &state.model_dir).map_err(err_str)?;
    let image = magpie_core::semantic::image_enabled(&conn, text).map_err(err_str)?;
    meta.insert(magpie_core::semantic::IMAGE_META_KEY.into(), json!(if image { "1" } else { "0" }));
    for (key, model) in magpie_core::models::resolved_selection(&conn).map_err(err_str)? {
        meta.insert(key.into(), json!(model));
    }
    let doc = json!({ "magpie_settings": 1, "meta": meta, "frontend": frontend });
    std::fs::write(&path, serde_json::to_string_pretty(&doc).map_err(err_str)?).map_err(err_str)?;
    Ok(())
}

/// Read a snapshot back: apply the meta half here, hand the frontend half
/// back for localStorage. Unknown keys are ignored; the token can't sneak in.
#[tauri::command]
pub(crate) async fn import_settings(
    app: AppHandle,
    state: State<'_, AppState>,
    path: String,
) -> Result<serde_json::Value, String> {
    let raw = std::fs::read_to_string(&path).map_err(err_str)?;
    let doc: serde_json::Value = serde_json::from_str(&raw).map_err(err_str)?;
    if doc.get("magpie_settings").and_then(|v| v.as_i64()) != Some(1) {
        return Err("not a magpie settings file".into());
    }
    let mut imported: Vec<&str> = Vec::new();
    {
        let conn = state.db.lock().await;
        if let Some(meta) = doc.get("meta").and_then(|m| m.as_object()) {
            use magpie_core::semantic::{IMAGE_META_KEY, META_KEY};
            for key in [META_KEY, IMAGE_META_KEY, "ocr_enabled", "ocr_pdf"] {
                if let Some(value) = meta.get(key) {
                    if !matches!(value.as_str(), Some("0" | "1")) {
                        return Err(format!("invalid setting {key}"));
                    }
                }
            }
            if let Some(value) = meta.get("ocr_model") {
                if !value.as_str().is_some_and(magpie_core::ocr::is_known_model) {
                    return Err("unknown OCR model in settings".into());
                }
            }
            use magpie_core::models::{IMAGE_MODEL_META, TEXT_MODEL_META};
            if let Some(value) = meta.get(TEXT_MODEL_META) {
                if value.as_str().and_then(magpie_core::models::text_model).is_none() {
                    return Err("unknown text model in settings".into());
                }
            }
            if let Some(value) = meta.get(IMAGE_MODEL_META) {
                if value.as_str().and_then(magpie_core::models::image_model).is_none() {
                    return Err("unknown image model in settings".into());
                }
            }
            let mut ocr = state.ocr.lock().unwrap();
            let tx = db::write_tx(&conn).map_err(err_str)?;
            for key in EXPORTABLE_META {
                if let Some(v) = meta.get(*key).and_then(|v| v.as_str()) {
                    if db::meta_get(&tx, key).map_err(err_str)?.as_deref() != Some(v) {
                        db::meta_set(&tx, key, v).map_err(err_str)?;
                        imported.push(key);
                    }
                }
            }
            // Version 1 snapshots from before separate switches applied
            // the shared preference to both models.
            if let Some(v) = meta.get(META_KEY).and_then(|v| v.as_str()) {
                if !meta.contains_key(IMAGE_META_KEY) {
                    db::meta_set(&tx, IMAGE_META_KEY, v).map_err(err_str)?;
                    imported.push(IMAGE_META_KEY);
                }
            }
            tx.commit().map_err(err_str)?;
            if imported.iter().any(|key| matches!(*key, "ocr_model" | "ocr_enabled")) {
                state.ocr_generation.fetch_add(1, Ordering::SeqCst);
                *ocr = None;
                *state.ocr_status.lock().unwrap() = String::new();
            }
        }
    }
    // side effects that read meta live: aliases re-attach, tray language,
    // OCR spin-up if the imported settings enable it
    spawn_app_scan(app.clone());
    if let Ok(conn) = db::open(&state.db_path) {
        if let Ok(Some(lang)) = db::meta_get(&conn, "ui_lang") {
            let _ = refresh_tray_menu(&app, &lang);
        }
        if imported.iter().any(|key| matches!(*key, "ocr_model" | "ocr_enabled"))
            && db::meta_get(&conn, "ocr_enabled").ok().flatten().as_deref() == Some("1")
        {
            spawn_ocr_init(app.clone());
        } else if imported.contains(&"ocr_pdf") {
            spawn_ocr_index(app.clone());
        }
    }
    // an imported thread cap applies to the loaded models now, as the
    // settings row does; an imported worktree rule needs a rescan
    if imported.contains(&"index_threads") {
        apply_index_threads(&app, state.inner());
    }
    if imported.contains(&"skip_worktrees") {
        spawn_local_index(app.clone());
    }
    if imported.contains(&magpie_core::models::TEXT_MODEL_META) {
        let app2 = app.clone();
        tauri::async_runtime::spawn_blocking(move || switch_text_model(&app2));
    }
    if imported.contains(&magpie_core::models::IMAGE_MODEL_META) {
        let app2 = app.clone();
        tauri::async_runtime::spawn_blocking(move || switch_image_model(&app2));
    }
    // semantic search on or off takes effect as the settings switch does
    if imported.contains(&magpie_core::semantic::META_KEY)
        || imported.contains(&magpie_core::semantic::IMAGE_META_KEY)
    {
        let app2 = app.clone();
        tauri::async_runtime::spawn_blocking(move || apply_semantic(&app2));
    }
    Ok(doc.get("frontend").cloned().unwrap_or(json!({})))
}

/// The user opened a hit — feed the frecency stats (stable identity per
/// kind: path / url / target / repo id).
// async: opens the database; nothing of that belongs on the main thread
#[tauri::command(async)]
pub(crate) fn record_hit_use(state: State<'_, AppState>, kind: String, key: String) -> Result<(), String> {
    let conn = db::open(&state.db_path).map_err(err_str)?;
    magpie_core::frecency::record_use(&conn, &kind, &key, unix_now()).map_err(err_str)
}

#[tauri::command]
pub(crate) async fn get_status(state: State<'_, AppState>) -> Result<serde_json::Value, String> {
    let conn = state.db.lock().await;
    let count = db::repo_count(&conn).map_err(err_str)?;
    let file_count = files::file_count(&conn).map_err(err_str)?;
    let folder_count = files::folder_count(&conn).map_err(err_str)?;
    let bookmark_count = bookmarks::bookmark_count(&conn).map_err(err_str)?;
    let history_count = history::history_count(&conn).map_err(err_str)?;
    let clip_count = clips::clip_count(&conn).map_err(err_str)?;
    let clip_retention_days = db::meta_get(&conn, "clip_retention_days")
        .map_err(err_str)?
        .and_then(|s| s.parse::<u32>().ok())
        .unwrap_or(30);
    let clip_max_entries = db::meta_get(&conn, "clip_max_entries")
        .map_err(err_str)?
        .and_then(|s| s.parse::<u32>().ok())
        .unwrap_or(0);
    let last_sync = db::meta_get(&conn, "last_sync").map_err(err_str)?;
    let username = db::meta_get(&conn, "username").map_err(err_str)?;
    let has_token = db::meta_get(&conn, "token").map_err(err_str)?.is_some();
    let token_rejected = has_token && db::token_rejected(&conn).map_err(err_str)?;
    let embedded = db::repo_chunk_hashes(&conn).map_err(err_str)?.len();
    let max_file_mb = db::meta_get(&conn, "max_file_mb")
        .map_err(err_str)?
        .and_then(|s| s.parse::<u64>().ok())
        .unwrap_or(files::DEFAULT_MAX_FILE_MB);
    let hotkey = db::meta_get(&conn, "hotkey")
        .map_err(err_str)?
        .unwrap_or_else(|| DEFAULT_HOTKEY.to_string());
    let hf_endpoint = db::meta_get(&conn, "hf_endpoint")
        .map_err(err_str)?
        .unwrap_or_else(|| "https://huggingface.co".to_string());
    // MCP server: the switch, the live state, and the command to paste
    let mcp_enabled = db::meta_get(&conn, "mcp_enabled")
        .ok()
        .flatten()
        .map(|v| v == "1")
        .unwrap_or(false);
    let mcp_status = state.mcp_status.lock().unwrap().clone();
    // file watcher and the reconciliation walk behind it
    let watch_enabled = db::meta_get(&conn, "watch_enabled")
        .ok()
        .flatten()
        .map(|v| v != "0")
        .unwrap_or(true);
    let watch_status = state.watch_status.lock().unwrap().clone();
    let watched_folders = state.watched_folders.lock().unwrap().len();
    let rescan_every = db::meta_get(&conn, "rescan_minutes")
        .ok()
        .flatten()
        .and_then(|v| v.parse::<u64>().ok())
        .unwrap_or(DEFAULT_RESCAN_MINUTES);
    let mcp_port = state.mcp.lock().unwrap().as_ref().map(|s| s.port);
    let mcp_url = mcp_port.map(mcp::url).unwrap_or_default();
    let mcp_command = match (mcp_port, db::meta_get(&conn, "mcp_token").ok().flatten()) {
        (Some(p), Some(t)) => mcp::client_command(p, &t),
        _ => String::new(),
    };
    let semantic = magpie_core::semantic::choice(&conn, &state.model_dir).map_err(err_str)?;
    Ok(json!({
        "version": env!("CARGO_PKG_VERSION"),
        "repo_count": count,
        "file_count": file_count,
        "folder_count": folder_count,
        "bookmark_count": bookmark_count,
        "history_count": history_count,
        "clip_count": clip_count,
        "clipboard_enabled": state.clip_watch.load(Ordering::SeqCst),
        "clip_retention_days": clip_retention_days,
        "clip_max_entries": clip_max_entries,
        "app_aliases": db::meta_get(&conn, "app_aliases").map_err(err_str)?.unwrap_or_default(),
        "app_folders": db::meta_get(&conn, "app_folders")
            .map_err(err_str)?
            .map(|t| magpie_core::apps::parse_app_folders(&t))
            .unwrap_or_default(),
        "video_count": magpie_core::videos::video_count(&conn).map_err(err_str)?,
        "video_shot_count": magpie_core::videos::shot_count(&conn).map_err(err_str)?,
        "video_indexing_enabled": db::meta_get(&conn, "video_indexing")
            .map_err(err_str)?
            .map(|v| v != "0")
            .unwrap_or(true),
        "video_indexing": state.video_indexing.load(Ordering::SeqCst),
        "video_note": state.video_note.lock().unwrap().clone(),
        "ffmpeg_status": state.ffmpeg_status.lock().unwrap().clone(),
        "video_decode_threads": db::meta_get(&conn, "video_decode_threads")
            .map_err(err_str)?
            .and_then(|v| v.parse::<u32>().ok())
            .unwrap_or(2),
        "video_hwaccel": db::meta_get(&conn, "video_hwaccel")
            .map_err(err_str)?
            .map(|v| v == "1")
            .unwrap_or(false),
        "max_file_mb": max_file_mb,
        "hotkey": hotkey,
        "hotkey_selection": resolve_selection_hotkey(db::meta_get(&conn, "hotkey_selection").ok().flatten().as_deref()).unwrap_or_default(),
        "hotkey_selection_default": DEFAULT_SELECTION_HOTKEY,
        "skip_worktrees": db::meta_get(&conn, "skip_worktrees").ok().flatten().map(|v| v != "0").unwrap_or(true),
        "index_threads": magpie_core::threads::displayed(magpie_core::threads::setting(&conn), magpie_core::threads::cores()),
        "cpu_cores": magpie_core::threads::cores(),
        "mcp_enabled": mcp_enabled,
        "mcp_status": mcp_status,
        "mcp_url": mcp_url,
        "mcp_command": mcp_command,
        "watch_enabled": watch_enabled,
        "watch_status": watch_status,
        "watched_folders": watched_folders,
        "rescan_minutes": rescan_every,
        "note_path": note_path_from(&conn, &state.db_path).to_string_lossy().into_owned(),
        "hf_endpoint": hf_endpoint,
        "embedded_count": embedded,
        "last_sync": last_sync,
        "username": username,
        "has_token": has_token,
        "token_rejected": token_rejected,
        "model": state.model_status.lock().unwrap().clone(),
        "semantic": semantic.as_str(),
        "image_semantic": magpie_core::semantic::image_enabled(&conn, semantic).map_err(err_str)?,
        "semantic_paused": state.models_paused.load(Ordering::SeqCst),
        // which models sit in memory right now (a busy lock counts as yes)
        "text_model_loaded": state.embedder.try_lock().map(|g| g.is_some()).unwrap_or(true),
        "image_model_loaded": state.siglip.try_lock().map(|g| g.is_some()).unwrap_or(true),
        // a load in flight: it cannot be cut short, it finishes and is dropped
        "text_model_loading": state.model_initing.load(Ordering::SeqCst),
        "image_model_loading": state.siglip_initing.load(Ordering::SeqCst),
        "image_model": state.siglip_status.lock().unwrap().clone(),
        "models": model_catalog(&state),
        "ocr_enabled": db::meta_get(&conn, "ocr_enabled")
            .map_err(err_str)?
            .map(|v| v == "1")
            .unwrap_or(false),
        "ocr_model": db::meta_get(&conn, "ocr_model")
            .map_err(err_str)?
            .unwrap_or_else(|| magpie_core::ocr::OCR_MODEL_ID.into()),
        "ocr_status": state.ocr_status.lock().unwrap().clone(),
        "tesseract_path": db::meta_get(&conn, "tesseract_path").map_err(err_str)?.unwrap_or_default(),
        "ocr_pdf": db::meta_get(&conn, "ocr_pdf")
            .map_err(err_str)?
            .map(|v| v == "1")
            .unwrap_or(false),
        "term_notify": term_notify_on(&conn),
        "window_corners": WINDOW_CORNERS.get().copied(),
        // the preview pane in a window of its own beside the palette (#27);
        // false where windows cannot be placed (GTK on Wayland)
        "preview_window": crate::preview_window::preview_has_window(),
        // Wayland: how the summon key is bound (None elsewhere)
        "wayland_hotkey": wayland_hotkey::status(),
        // the tips on the empty box join in on the first day of a term
        "term_today": term_notify_on(&conn)
            .then(|| magpie_core::chinese_calendar::term_of_day(magpie_core::chinese_calendar::local_now().date()))
            .flatten()
            .map(|t| json!({ "term": t.term, "line": t.line, "source": t.source })),
        "term_notified": db::meta_get(&conn, "term_notified").map_err(err_str)?.unwrap_or_default(),
        "syncing": state.sync_running.load(Ordering::SeqCst),
        "local_indexing": state.local_indexing.load(Ordering::SeqCst),
    }))
}

/// Change the file-size cap (MB, 0 = unlimited) and read every file again:
/// mtime-based increments would miss files the old cap truncated or skipped.
/// The rows stay (files::reread_all), so an offline folder loses nothing.
#[tauri::command]
pub(crate) async fn set_max_file_mb(
    app: AppHandle,
    state: State<'_, AppState>,
    mb: u64,
) -> Result<(), String> {
    if state.local_indexing.load(Ordering::SeqCst) {
        return Err("indexing is running; try again when it finishes".into());
    }
    {
        let conn = state.db.lock().await;
        db::meta_set(&conn, "max_file_mb", &mb.to_string()).map_err(err_str)?;
        files::reread_all(&conn).map_err(err_str)?;
    }
    spawn_local_index(app);
    Ok(())
}

/// Whether magpie starts at login. Read from the OS registration itself (a
/// LaunchAgent, the Run key, an XDG autostart file), never from a stored
/// flag, so removing it in the OS's own settings shows up here too.
#[tauri::command]
pub(crate) fn get_autostart(app: AppHandle) -> Result<bool, String> {
    if is_hebrew_local(&app) {
        return Err("autostart is disabled for Hebrew Local".into());
    }
    use tauri_plugin_autostart::ManagerExt;
    app.autolaunch().is_enabled().map_err(err_str)
}

#[tauri::command]
pub(crate) fn set_autostart(app: AppHandle, on: bool) -> Result<(), String> {
    if is_hebrew_local(&app) {
        return Err("autostart is disabled for Hebrew Local".into());
    }
    use tauri_plugin_autostart::ManagerExt;
    let al = app.autolaunch();
    if on {
        al.enable().map_err(err_str)
    } else {
        al.disable().map_err(err_str)
    }
}

// ---------- app icons ----------

/// The Accessibility page of System Settings, where the selection search's
/// copy chord gets its permission (#17).
pub(crate) const ACCESSIBILITY_SETTINGS: &str = "x-apple.systempreferences:com.apple.preference.security?Privacy_Accessibility";

/// Open that page, from the hint the palette shows when the permission is
/// missing. The hint replaces macOS's own prompt, which opened underneath
/// the palette: the palette floats above every other window.
#[tauri::command]
pub(crate) fn open_accessibility_settings(app: AppHandle) -> Result<(), String> {
    if open_dry_run() {
        log::info!("dry run: open {ACCESSIBILITY_SETTINGS}");
        return Ok(());
    }
    open_web(&app, ACCESSIBILITY_SETTINGS, "the Accessibility settings")
}

/// Open the OS log directory in the file manager — one click to grab the
/// log file for a bug report.
#[tauri::command]
pub(crate) fn open_log_dir(app: AppHandle) -> Result<(), String> {
    let dir = app.path().app_log_dir().map_err(err_str)?;
    std::fs::create_dir_all(&dir).map_err(err_str)?;
    open_default(&dir, "the log folder")
}

/// Frontend found a pending update (or cleared it): remember the version,
/// re-badge the tray icon, and add/remove the update menu item.
#[tauri::command]
pub(crate) fn set_update_badge(
    app: AppHandle,
    state: State<'_, AppState>,
    version: Option<String>,
) -> Result<(), String> {
    let version = version.unwrap_or_default();
    if let Ok(mut v) = state.update_badge.lock() {
        if *v == version {
            return Ok(()); // periodic re-checks re-report the same version
        }
        *v = version.clone();
    }
    if !version.is_empty() {
        log::info!("update available: v{version}");
    }
    let lang = db::open(&state.db_path)
        .ok()
        .and_then(|c| db::meta_get(&c, "ui_lang").ok().flatten())
        .unwrap_or_else(|| "en".into());
    refresh_tray_menu(&app, &lang).map_err(err_str)?;
    if let (Some(tray), Some(base)) = (app.tray_by_id("main"), app.default_window_icon()) {
        let icon = if version.is_empty() {
            base.clone()
        } else {
            let (w, h) = (base.width(), base.height());
            let mut rgba = base.rgba().to_vec();
            magpie_core::badge::overlay_badge(&mut rgba, w, h);
            tauri::image::Image::new_owned(rgba, w, h)
        };
        tray.set_icon(Some(icon)).map_err(err_str)?;
    }
    Ok(())
}

/// Persist the resolved UI language ("en"/"zh") and retitle the tray menu.
/// The frontend resolves "auto" against the OS locale before calling this.
#[tauri::command]
pub(crate) fn set_ui_lang(app: AppHandle, state: State<'_, AppState>, lang: String) -> Result<(), String> {
    let lang = if lang == "zh" { "zh" } else { "en" };
    let conn = db::open(&state.db_path).map_err(err_str)?;
    let before = db::meta_get(&conn, "ui_lang").map_err(err_str)?;
    db::meta_set(&conn, "ui_lang", lang).map_err(err_str)?;
    refresh_tray_menu(&app, lang).map_err(err_str)?;
    // apps show their name in the interface language (活动监视器 in
    // Chinese); the frontend reports the language on every launch, so only
    // an actual change rescans
    if before.as_deref() != Some(lang) {
        spawn_app_scan(app);
    }
    Ok(())
}

