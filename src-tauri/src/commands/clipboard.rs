//! Clipboard history: watching, searching, copying and pasting clips.

use crate::*;

#[tauri::command]
pub(crate) async fn search_clips(
    state: State<'_, AppState>,
    query: String,
    limit: Option<usize>,
) -> Result<Vec<ClipHit>, String> {
    let limit = limit.unwrap_or(50);
    let qvec = if query.trim().is_empty() {
        None
    } else {
        match state.embedder.try_lock() {
            Ok(mut guard) => match guard.as_mut() {
                Some(e) => e.embed_query(&query).ok(),
                None => None,
            },
            Err(_) => None, // bulk embed in progress; keyword-only is fine
        }
    };
    // image clips answer to descriptions via SigLIP's text encoder
    let image_qvec = if query.trim().is_empty() {
        None
    } else {
        match state.siglip.try_lock() {
            Ok(mut guard) => guard.as_mut().and_then(|s| s.embed_query(&query).ok()),
            Err(_) => None,
        }
    };
    let Some(conn) = take_state_search_conn(&state).await else {
        return Ok(Vec::new()); // superseded; the frontend drops stale answers
    };
    let store = state.store.lock().unwrap();
    search::search_clips(&conn, &store, &query, qvec.as_deref(), image_qvec.as_deref(), limit)
        .map_err(err_str)
}

/// Copy an image clip back to the clipboard.
#[tauri::command]
pub(crate) async fn copy_image_clip(state: State<'_, AppState>, clip_id: i64) -> Result<(), String> {
    let jpeg = {
        let conn = state.db.lock().await;
        clips::image_clip_jpeg(&conn, clip_id)
            .map_err(err_str)?
            .ok_or("image clip not found")?
    };
    tokio::task::spawn_blocking(move || clips::set_clipboard_image(&jpeg))
        .await
        .map_err(err_str)?
        .map_err(err_str)
}

#[tauri::command]
pub(crate) async fn set_clipboard_enabled(
    app: AppHandle,
    state: State<'_, AppState>,
    enabled: bool,
) -> Result<(), String> {
    {
        let conn = state.db.lock().await;
        db::meta_set(&conn, "clipboard_enabled", if enabled { "1" } else { "0" })
            .map_err(err_str)?;
    }
    state.clip_watch.store(enabled, Ordering::SeqCst);
    if enabled {
        spawn_clip_watcher(app);
    }
    Ok(())
}

#[tauri::command]
pub(crate) async fn set_clip_retention(state: State<'_, AppState>, days: u32) -> Result<(), String> {
    let conn = state.db.lock().await;
    db::meta_set(&conn, "clip_retention_days", &days.to_string()).map_err(err_str)?;
    let now = unix_now();
    clips::prune_clips(&conn, days, now).map_err(err_str)?;
    Ok(())
}

#[tauri::command]
pub(crate) async fn set_clip_max_entries(state: State<'_, AppState>, entries: u32) -> Result<(), String> {
    let conn = state.db.lock().await;
    db::meta_set(&conn, "clip_max_entries", &entries.to_string()).map_err(err_str)?;
    clips::prune_clips_to_count(&conn, entries).map_err(err_str)?;
    Ok(())
}

#[tauri::command]
pub(crate) async fn delete_clip(state: State<'_, AppState>, clip_id: i64) -> Result<(), String> {
    let conn = state.db.lock().await;
    clips::delete_clip(&conn, clip_id).map_err(err_str)?;
    Ok(())
}

#[tauri::command]
pub(crate) async fn clear_clips_now(state: State<'_, AppState>) -> Result<(), String> {
    let conn = state.db.lock().await;
    clips::clear_clips(&conn).map_err(err_str)?;
    Ok(())
}

#[tauri::command]
pub(crate) fn copy_clip(text: String) -> Result<(), String> {
    clips::set_clipboard_text(&text).map_err(err_str)
}

/// Copy a clip AND paste it into the app the user came from: hide the
/// palette, wait for focus to return to the previous window, then synthesize
/// the platform paste chord.
#[tauri::command]
pub(crate) async fn paste_clip(app: AppHandle, text: String) -> Result<(), String> {
    clips::set_clipboard_text(&text).map_err(err_str)?;
    // the paste goes to the app that had the focus: hand it back
    dismiss_palette(&app);
    tokio::time::sleep(std::time::Duration::from_millis(220)).await;
    send_mod_chord(&app, 'v').await.map_err(err_str)
}

/// Watch the clipboard once a second while enabled (reading it only when the
/// system says it changed, see [`clips::ClipboardWatcher`]); embed new clips
/// inline when the model is free. Owns its DB connection.
pub(crate) fn spawn_clip_watcher(app: AppHandle) {
    if is_hebrew_local(&app) {
        return;
    }
    let state = app.state::<AppState>();
    if state.clip_thread_alive.swap(true, Ordering::SeqCst) {
        return; // already running; it reads clip_watch every tick
    }
    let run = state.clip_watch.clone();
    let alive = state.clip_thread_alive.clone();
    let db_path = state.db_path.clone();
    let embedder = state.embedder.clone();
    let siglip = state.siglip.clone();
    let store = state.store.clone();
    let clip_app = app.clone();
    std::thread::spawn(move || {
        let result = (|| -> Result<()> {
            let conn = db::open(&db_path)?;
            let mut watcher = clips::ClipboardWatcher::new()?;
            let mut ticks: u64 = 0;
            while run.load(Ordering::SeqCst) {
                let mut recorded = false;
                let change = watcher.poll_change();
                if let Some(clips::ClipChange::Text(text)) = change {
                    let now = unix_now();
                    if clips::record_clip(&conn, &text, now, clips::DEFAULT_MAX_LEN)
                        .unwrap_or(false)
                    {
                        recorded = true;
                        // embed immediately when the model isn't busy
                        if let Ok(mut guard) = embedder.try_lock() {
                            if let Some(e) = guard.as_mut() {
                                let _ = clips::embed_pending_clips(&conn, e, |_, _| {});
                            }
                        }
                    }
                } else if let Some(clips::ClipChange::Image(w, h, rgba)) = change {
                    // screenshots and copied images join the history too,
                    // searchable by describing what's in them
                    let hash = clips::sample_hash(w, h, &rgba);
                    if let Some((jpeg, thumb, iw, ih)) = clips::encode_clipboard_image(w, h, &rgba)
                    {
                        if clips::record_image_clip(&conn, &hash, &jpeg, &thumb, iw, ih, unix_now())
                            .unwrap_or(false)
                        {
                            recorded = true;
                            let mut loaded = false;
                            if let Ok(mut guard) = siglip.try_lock() {
                                if let Some(s) = guard.as_mut() {
                                    loaded = true;
                                    let _ = clips::embed_pending_image_clips(&conn, s);
                                }
                            }
                            if !loaded {
                                // the first image clip: an idle model loads
                                // now and its catch-up embeds this one
                                ensure_image_model(&clip_app);
                            }
                        }
                    }
                }
                if recorded {
                    let cap = db::meta_get(&conn, "clip_max_entries")
                        .ok()
                        .flatten()
                        .and_then(|s| s.parse().ok())
                        .unwrap_or(0u32);
                    let _ = clips::prune_clips_to_count(&conn, cap);
                    reload_store(&db_path, &store);
                }
                ticks += 1;
                if ticks.is_multiple_of(3600) {
                    let days = db::meta_get(&conn, "clip_retention_days")
                        .ok()
                        .flatten()
                        .and_then(|s| s.parse().ok())
                        .unwrap_or(30u32);
                    let _ = clips::prune_clips(&conn, days, unix_now());
                }
                std::thread::sleep(std::time::Duration::from_secs(1));
            }
            Ok(())
        })();
        if let Err(e) = result {
            log::error!("clipboard watcher stopped: {e}");
        }
        alive.store(false, Ordering::SeqCst);
    });
}

// ---------- bookmarks ----------

/// `ocr` alone in the box: the text in the image on the clipboard, shaped
/// like a calculator hit (Enter copies it). The OCR engine is the one the
/// user switched on in settings; when it is off, or no image is on the
/// clipboard, the hit says so instead.
#[tauri::command]
pub(crate) async fn ocr_clipboard(state: State<'_, AppState>) -> Result<serde_json::Value, String> {
    let status = state.ocr_status.lock().unwrap().clone();
    if state.ocr.lock().unwrap().is_none() {
        let why = if status.is_empty() || status.starts_with("failed") {
            "Turn on Image text (OCR) in settings to read text from images"
        } else {
            "The OCR model is still getting ready"
        };
        return Ok(json!({ "value": why, "alt": "ocr", "error": true }));
    }
    let ocr = state.ocr.clone();
    let text = tokio::task::spawn_blocking(move || -> anyhow::Result<String> {
        let img = clips::clipboard_image()?;
        let mut guard = ocr.lock().unwrap();
        let engine = guard.as_mut().ok_or_else(|| anyhow::anyhow!("OCR was switched off"))?;
        engine.extract_text(&img)
    })
    .await
    .map_err(err_str)?;
    Ok(match text {
        Ok(t) if !t.trim().is_empty() => {
            let lines = t.trim().lines().count();
            json!({ "value": t.trim(), "alt": format!("text in the copied image · {lines} lines") })
        }
        Ok(_) => json!({ "value": "No text found in the copied image", "alt": "ocr", "error": true }),
        Err(e) => json!({ "value": capitalize(&e.to_string()), "alt": "ocr", "error": true }),
    })
}

/// `diff` alone: the last two texts copied, line by line (the older one is
/// "before"). Needs the clipboard history, which keeps them.
#[tauri::command]
pub(crate) async fn clip_diff(state: State<'_, AppState>) -> Result<serde_json::Value, String> {
    if !state.clip_watch.load(Ordering::SeqCst) {
        return Ok(json!({ "value": "Turn on clipboard history to compare the last two things you copied", "alt": "diff", "error": true }));
    }
    let texts = {
        let conn = state.db.lock().await;
        clips::latest_texts(&conn, 2).map_err(err_str)?
    };
    let [new, old] = texts.as_slice() else {
        return Ok(json!({ "value": "Copy two pieces of text first; diff compares the last two", "alt": "diff", "error": true }));
    };
    let lines = magpie_core::handy::line_diff(old, new);
    let added = lines.iter().filter(|(t, _)| *t == '+').count();
    let removed = lines.iter().filter(|(t, _)| *t == '-').count();
    if added + removed == 0 {
        return Ok(json!({ "value": "The last two copies are the same", "alt": "diff", "error": true }));
    }
    let unified: String = lines.iter().map(|(t, l)| format!("{t}{l}")).collect::<Vec<_>>().join("\n");
    Ok(json!({
        "value": unified,
        "alt": format!("diff · {removed} removed, {added} added"),
        // drawn lines are masked like clip rows; Enter still copies the full diff
        "diff": lines
            .iter()
            .map(|(t, l)| json!([t.to_string(), magpie_core::secrets::masked(l).unwrap_or_else(|| l.clone())]))
            .collect::<Vec<_>>(),
    }))
}

/// Save an image from the clipboard history to a file, as stored (JPEG, up
/// to 1600 px on the long edge).
#[tauri::command]
pub(crate) async fn save_clip_image(state: State<'_, AppState>, clip_id: i64, dest: String) -> Result<u64, String> {
    let lower = dest.to_lowercase();
    if !(lower.ends_with(".jpg") || lower.ends_with(".jpeg")) {
        return Err("an image clip is saved as .jpg".into());
    }
    let jpeg = {
        let conn = state.db.lock().await;
        clips::image_clip_jpeg(&conn, clip_id).map_err(err_str)?
    }
    .ok_or("that clip is not an image")?;
    std::fs::write(&dest, &jpeg).map_err(err_str)?;
    Ok(jpeg.len() as u64)
}

/// Put a PNG (base64, e.g. a `qr` code) on the clipboard as an image.
#[tauri::command]
pub(crate) async fn copy_png(png_b64: String) -> Result<(), String> {
    use base64::Engine;
    let bytes = base64::engine::general_purpose::STANDARD.decode(png_b64.as_bytes()).map_err(err_str)?;
    tokio::task::spawn_blocking(move || clips::set_clipboard_image(&bytes))
        .await
        .map_err(err_str)?
        .map_err(err_str)
}

/// Pin/unpin a clipboard entry; pinned clips sort first and are exempt from
/// count/age pruning. Returns the new state.
#[tauri::command]
pub(crate) async fn toggle_pin_clip(state: State<'_, AppState>, clip_id: i64) -> Result<bool, String> {
    let conn = state.db.lock().await;
    clips::toggle_pin(&conn, clip_id).map_err(err_str)
}

/// Put the FILE itself (not its path) on the clipboard, so pasting into a
/// chat app or mail client attaches it. Uses the OS-native tooling per
/// platform; Linux clipboards have no portable file flavor, so it degrades
/// to the path as text.
#[tauri::command]
pub(crate) async fn copy_file_clip(state: State<'_, AppState>, path: String) -> Result<(), String> {
    let allowed = {
        let conn = state.db.lock().await;
        files::path_is_allowed(&conn, &path).map_err(err_str)?
    };
    if !allowed {
        return Err("path is outside indexed folders".into());
    }
    #[cfg(target_os = "windows")]
    {
        use std::os::windows::process::CommandExt;
        let escaped = path.replace('\'', "''");
        let status = std::process::Command::new("powershell")
            .args([
                "-NoProfile",
                "-Command",
                &format!("Set-Clipboard -LiteralPath '{escaped}'"),
            ])
            .creation_flags(0x0800_0000) // CREATE_NO_WINDOW
            .status()
            .map_err(err_str)?;
        if !status.success() {
            return Err("Set-Clipboard failed".into());
        }
        Ok(())
    }
    #[cfg(target_os = "macos")]
    {
        let escaped = path.replace('\\', "\\\\").replace('"', "\\\"");
        let status = std::process::Command::new("osascript")
            .args(["-e", &format!("set the clipboard to POSIX file \"{escaped}\"")])
            .status()
            .map_err(err_str)?;
        if !status.success() {
            return Err("osascript clipboard failed".into());
        }
        Ok(())
    }
    #[cfg(target_os = "linux")]
    {
        copy_clip(path) // best effort: the path as text
    }
}

