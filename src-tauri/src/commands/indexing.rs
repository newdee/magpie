//! Indexing settings that restart the indexers: worker threads, video decoding, worktrees.

use crate::*;

/// Resolve ffmpeg early (system → magpie release asset → upstream) when the
/// feature is on and the folders actually contain videos, so the binary is
/// ready before the first index pass. Progress lands in ffmpeg_status.
pub(crate) fn spawn_ffmpeg_check(app: AppHandle) {
    let state = app.state::<AppState>();
    // videos are only searchable with semantic search on (#8)
    if image_blocked(&app, &state).is_some() {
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
        ensure_image_model(&app);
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

#[cfg(test)]
mod reload_tests {
    use super::{reload_loaded, StdMutex};
    use std::sync::atomic::{AtomicBool, Ordering};

    /// The order of stop/spawn calls, the reinit flag afterwards, and "a
    /// reload is on its way" as reported to the caller.
    fn run(initing: bool, reinit: bool, status: &str) -> (Vec<&'static str>, bool, bool) {
        let initing = AtomicBool::new(initing);
        let reinit = AtomicBool::new(reinit);
        let status = StdMutex::new(status.to_string());
        let calls = StdMutex::new(Vec::new());
        let reported = reload_loaded(
            &initing,
            &reinit,
            &status,
            || calls.lock().unwrap().push("stop"),
            || calls.lock().unwrap().push("spawn"),
        );
        let calls = calls.into_inner().unwrap();
        (calls, reinit.load(Ordering::SeqCst), reported)
    }

    #[test]
    fn a_ready_model_is_stopped_then_reloaded_once() {
        // stop before spawn: the load that follows is what lifts the stop
        assert_eq!(run(false, false, "ready"), (vec!["stop", "spawn"], false, true));
    }

    #[test]
    fn a_model_that_is_off_or_failed_is_left_alone() {
        // nothing spawned and, above all, nothing stopped: with no load in
        // flight there would be nobody to lift the stop
        assert_eq!(run(false, false, ""), (vec![], false, false));
        assert_eq!(run(false, false, "failed: no network"), (vec![], false, false));
    }

    #[test]
    fn a_load_in_flight_gets_one_rerun_queued_instead() {
        assert_eq!(run(true, false, "loading"), (vec!["stop"], true, true));
        // queueing twice is still one rerun
        assert_eq!(run(true, true, "downloading model.onnx 40%"), (vec!["stop"], true, true));
    }

    #[test]
    fn every_stop_has_a_load_in_flight_to_lift_it() {
        // the invariant behind the ordering: on any path that stops, either
        // a load was already running (queued) or one is spawned right after
        for (initing, status) in [(false, "ready"), (true, "loading"), (true, "ready")] {
            let (calls, _, _) = run(initing, false, status);
            if calls.contains(&"stop") {
                assert!(initing || calls.contains(&"spawn"), "{initing} {status}: {calls:?}");
            }
        }
    }
}

