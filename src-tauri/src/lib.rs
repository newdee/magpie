//! Thin Tauri shell over magpie-core: window/tray/shortcut plumbing + commands.

// get_status builds one json! literal with every setting and counter the
// settings page shows; past ~40 keys the macro's token muncher needs more
// room than the default 128 levels
#![recursion_limit = "256"]

use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicU64, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex as StdMutex};

use anyhow::Result;
use serde_json::json;
use tauri::menu::{Menu, MenuItem};
use tauri::tray::TrayIconBuilder;
use tauri::{AppHandle, Emitter, Manager, State};
use tokio::sync::Mutex as AsyncMutex;

use magpie_core::bookmarks;
use magpie_core::clips::{self, ClipHit};
use magpie_core::db;
use magpie_core::embed::Embedder;
use magpie_core::files::{self, FileHit, FolderInfo};
use magpie_core::github::GithubClient;
use magpie_core::history;
use magpie_core::search::{self, SearchResult, VectorStore};
use magpie_core::siglip::Siglip;
use magpie_core::sync;

mod cli;
pub mod mcp;
mod wayland_hotkey;
mod watch;
mod commands;

use commands::*;

struct AppState {
    db_path: PathBuf,
    model_dir: PathBuf,
    db: AsyncMutex<magpie_core::rusqlite::Connection>,
    /// Read-only twin of `db` for interactive searches. Separate so that
    /// cancelling a stale search can never touch a write: the interrupt
    /// handle below reaches only this connection, and WAL keeps its reads
    /// out of the writer's way.
    search_db: AsyncMutex<magpie_core::rusqlite::Connection>,
    search_interrupt: magpie_core::rusqlite::InterruptHandle,
    /// Bumped by every incoming search; a search that finds a newer ticket
    /// than its own when it reaches the head of the queue skips its work.
    search_gen: AtomicU64,
    embedder: Arc<StdMutex<Option<Embedder>>>,
    model_status: Arc<StdMutex<String>>,
    siglip: Arc<StdMutex<Option<Siglip>>>,
    siglip_status: Arc<StdMutex<String>>,
    /// All embedding vectors, resident; reloaded after every embed/sync pass.
    store: Arc<StdMutex<VectorStore>>,
    /// The folders that hold indexed files, for the folders scope (#24);
    /// worked out again only after a file came, went or moved.
    dirs: magpie_core::dir_search::Cache,
    sync_running: Arc<AtomicBool>,
    local_indexing: Arc<AtomicBool>,
    video_indexing: Arc<AtomicBool>,
    /// Human-readable video-index problem ("" = fine), e.g. missing ffmpeg.
    video_note: Arc<StdMutex<String>>,
    /// ffmpeg resolution state: "" (unchecked) / "system" / "bundled" /
    /// "downloading ffmpeg… N%" / "missing: <why>".
    ffmpeg_status: Arc<StdMutex<String>>,
    /// One model init at a time: concurrent inits would race on the same
    /// .part download files. The reinit flag queues one follow-up attempt
    /// (used when the mirror changes while an init is already running).
    model_initing: Arc<AtomicBool>,
    model_reinit: Arc<AtomicBool>,
    siglip_initing: Arc<AtomicBool>,
    siglip_reinit: Arc<AtomicBool>,
    /// Semantic search paused to free the models' memory (tray / settings,
    /// issue #8): no model loads until it is resumed or magpie restarts.
    models_paused: Arc<AtomicBool>,
    /// Installed-app list, enumerated once at startup, refreshable on demand.
    apps: Arc<StdMutex<Vec<magpie_core::apps::AppEntry>>>,
    /// App icons as data URLs, by launch target; None = the OS had none.
    /// Filled on first display and kept for the session.
    app_icons: Arc<StdMutex<std::collections::HashMap<String, Option<String>>>>,
    /// The stamp (`apps::icon_stamp`) each cached icon was read at, so a
    /// search can tell cheaply whether an app on screen changed since.
    icon_stamps: Arc<StdMutex<std::collections::HashMap<String, i64>>>,
    /// `timer 25m …` countdowns that have not fired yet
    timers: Arc<StdMutex<Vec<TimerEntry>>>,
    timer_seq: Arc<AtomicU64>,
    /// Version string of a pending update ("" = none) — drives the tray
    /// badge and the extra tray menu item.
    update_badge: Arc<StdMutex<String>>,
    /// OCR engine, present only while the setting is on and init succeeded.
    ocr: Arc<StdMutex<Option<magpie_core::ocr::Ocr>>>,
    /// "" (off/unchecked) / download progress / "ready" / "failed: <why>".
    ocr_status: Arc<StdMutex<String>>,
    ocr_initing: Arc<AtomicBool>,
    ocr_reinit: Arc<AtomicBool>,
    ocr_indexing: Arc<AtomicBool>,
    /// Desired state of the clipboard watcher; the thread exits when false.
    clip_watch: Arc<AtomicBool>,
    /// Liveness guard so toggling can't stack watcher threads.
    clip_thread_alive: Arc<AtomicBool>,
    /// The MCP server for AI assistants while it runs (see `mcp`).
    mcp: Arc<StdMutex<Option<mcp::Server>>>,
    /// "" (off) / "starting" / "listening" / "failed: <why>".
    mcp_status: Arc<StdMutex<String>>,
    /// The file watcher over the indexed folders while it runs (see `watch`);
    /// dropping it stops the events.
    watcher: Arc<StdMutex<Option<notify::RecommendedWatcher>>>,
    /// Changed paths the watcher has reported and the ticker has not yet
    /// handed to a scoped re-index.
    pending: Arc<StdMutex<watch::Pending>>,
    /// "" (off) / "watching" / "failed: <why>".
    watch_status: Arc<StdMutex<String>>,
    /// How many of the registered folders the watcher covers.
    watched_folders: Arc<AtomicUsize>,
}

/// Take a model's lock for a pass that has to wait for it (the local index
/// pass). While it waits, the long background passes end at their next
/// batch and hand the model over (see `threads::want`).
fn lock_model<T>(m: &StdMutex<T>, model: magpie_core::threads::Model) -> std::sync::MutexGuard<'_, T> {
    let _waiting = magpie_core::threads::want(model);
    m.lock().unwrap()
}

/// Run a long background pass in rounds: each round takes the model lock
/// (inside `round`) and ends early when another pass waits for the model;
/// the next round starts once that pass has the lock. Blocking. Returns the
/// items embedded over all rounds.
fn run_yielding(
    model: magpie_core::threads::Model,
    mut round: impl FnMut() -> Result<usize>,
) -> Result<usize> {
    use magpie_core::threads;
    let _ = threads::take_yielded(model); // a stale flag is not ours
    let mut total = 0;
    loop {
        // let a waiter take the lock before this round grabs it again
        while threads::waited_for(model) {
            std::thread::sleep(std::time::Duration::from_millis(20));
        }
        total += round()?;
        if !threads::take_yielded(model) {
            return Ok(total);
        }
    }
}

/// Reload the resident vector store from the database.
fn reload_store(db_path: &std::path::Path, store: &Arc<StdMutex<VectorStore>>) {
    if let Ok(conn) = db::open(db_path) {
        if let Ok(fresh) = VectorStore::load(&conn) {
            *store.lock().unwrap() = fresh;
        }
    }
}

fn err_str<E: std::fmt::Display>(e: E) -> String {
    e.to_string()
}

/// Take the search connection, cancelling whatever search still runs on it.
///
/// A new keystroke makes the previous query's answer worthless, but before
/// this the query kept running anyway and held the connection: retyping
/// "vscode" could queue every later search behind an expensive single-"v"
/// scan. Interrupting makes the stale query error out and release the lock
/// within a statement step.
///
/// Returns None when a newer search overtook this one while it waited for the
/// lock: only the newest ticket does any work, the rest hand the lock straight
/// on. Interrupting with no query mid-flight is harmless — SQLite only stops
/// statements that were already running when the flag was raised.
async fn take_search_conn<'a>(
    db: &'a AsyncMutex<magpie_core::rusqlite::Connection>,
    interrupt: &magpie_core::rusqlite::InterruptHandle,
    gen: &AtomicU64,
) -> Option<tokio::sync::MutexGuard<'a, magpie_core::rusqlite::Connection>> {
    let ticket = gen.fetch_add(1, Ordering::SeqCst) + 1;
    interrupt.interrupt();
    let conn = db.lock().await;
    if gen.load(Ordering::SeqCst) != ticket {
        return None;
    }
    Some(conn)
}

/// [`take_search_conn`] with the pieces pulled out of the app state.
async fn take_state_search_conn(
    state: &AppState,
) -> Option<tokio::sync::MutexGuard<'_, magpie_core::rusqlite::Connection>> {
    take_search_conn(&state.search_db, &state.search_interrupt, &state.search_gen).await
}

// ---------- commands ----------

fn unix_now() -> i64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_secs() as i64)
        .unwrap_or(0)
}

#[cfg(test)]
mod tests {
    use super::{player_seek_args, text_window};

    #[test]
    fn a_text_preview_window() {
        // short text, no query: all of it
        assert_eq!(text_window("hello\nworld", None, false), ("hello\nworld", false, false));
        assert_eq!(text_window("hello\nworld", Some("  "), true), ("hello\nworld", false, false));
        assert_eq!(text_window("", Some("x"), true), ("", false, false));
        assert_eq!(text_window("", None, false), ("", false, false));
        // a query that is not there: from the top
        assert_eq!(text_window("a\nb", Some("zzz"), true), ("a\nb", false, false));
        // long text: 400 bytes above the match, 2400 bytes in all
        let text = format!("{}needle{}", "a".repeat(1000), "b".repeat(5000));
        let (w, head, tail) = text_window(&text, Some("NEEDLE"), false);
        assert_eq!((w.len(), head, tail), (2400, true, true));
        assert!(w.starts_with(&"a".repeat(400)) && w[400..].starts_with("needle"), "{}", &w[..410]);
        // a match near the top keeps the start
        let (w, head, _) = text_window(&text, Some("aaa"), false);
        assert_eq!((w.len(), head), (2400, false));
        // multi-byte text never splits a char
        let cjk = "汉".repeat(2000);
        let (w, _, tail) = text_window(&cjk, None, false);
        assert!(tail && w.len() <= 2402 && w.chars().all(|c| c == '汉'));
    }

    #[test]
    fn a_list_window_shows_whole_lines() {
        let names: Vec<String> = (0..300).map(|i| format!("folder/file-{i:03}.txt")).collect();
        let list = names.join("\n");
        let (w, head, tail) = text_window(&list, Some("file-150"), true);
        assert!(head && tail);
        let shown: Vec<&str> = w.lines().collect();
        assert!(shown.iter().all(|l| names.iter().any(|n| n == l)), "only whole names: {w}");
        assert!(shown.contains(&"folder/file-150.txt"));
        assert_eq!(&list[list.find(w).unwrap()..][..w.len()], w);
        // no query: from the first name
        let (w, head, tail) = text_window(&list, None, true);
        assert!(!head && tail && w.starts_with("folder/file-000.txt\n") && !w.ends_with('\n'));
        // a matched name longer than the window stays whole
        let long = format!("{}\nx{}needle{}\nlast", "a\n".repeat(300), "y".repeat(500), "z".repeat(3000));
        let (w, _, tail) = text_window(&long, Some("needle"), true);
        assert!(w.ends_with('z') && tail, "{}", &w[w.len() - 5..]);
        // lowercasing that changes byte lengths does not split a char
        let odd = format!("{}\n{}needle\nrest", "İ".repeat(700), "İ".repeat(700));
        let _ = text_window(&odd, Some("needle"), true);
        let _ = text_window(&odd, Some("needle"), false);
    }

    #[test]
    fn seek_args_per_player() {
        let p = "C:\\v\\a.mp4";
        assert_eq!(
            player_seek_args("vlc", p, 204_500).unwrap(),
            vec!["--start-time=204.5".to_string(), p.to_string()]
        );
        assert_eq!(
            player_seek_args("mpv", p, 5_000).unwrap()[0],
            "--start=5.0"
        );
        assert_eq!(
            player_seek_args("PotPlayerMini64", p, 3_725_000).unwrap()[1],
            "/seek=1:02:05"
        );
        assert_eq!(
            player_seek_args("mpc-hc64", p, 1500).unwrap()[2],
            "1500"
        );
        assert!(player_seek_args("wmplayer", p, 0).is_none(), "no seek interface");
    }
}

/// How the palette window's corners are drawn on Windows: "round" when the
/// system rounds them (Windows 11), "square" when it cannot (Windows 10).
/// Unset elsewhere: the panel's own CSS radius applies.
static WINDOW_CORNERS: std::sync::OnceLock<&'static str> = std::sync::OnceLock::new();

/// The palette's footprint with the preview pane open, in logical pixels.
/// Mirrors WINDOW_WIDTH + PREVIEW_PANE_WIDTH in src/App.tsx; `show_window`
/// centres this box so the pane can open with a pure rightward resize.
const PREVIEW_TOTAL_WIDTH: f64 = 1092.0;

/// Where a palette should sit once it has been resized.
///
/// The left edge stays pinned: `show_window` already reserved room for the
/// pane, so growing rightwards into it is the normal case and nothing should
/// move. The clamp is the safety net for a display too small for the reserved
/// box, or a palette dragged against an edge before opening the pane. Sizes
/// are the REQUESTED ones, not re-read from the window: macOS applies
/// `set_size` asynchronously, and geometry read straight after it is stale.
fn placed_after_resize(
    pos: (i32, i32),
    after: (i32, i32),
    monitor: Option<((i32, i32), (i32, i32))>,
) -> (i32, i32) {
    let (mut x, mut y) = pos;
    if let Some(((mx, my), (mw, mh))) = monitor {
        // a window larger than the monitor leaves no range to clamp into; pin
        // it to the corner rather than panicking on an inverted range
        let fit = |v: i32, lo: i32, span: i32, size: i32| {
            let hi = lo + span - size;
            if hi < lo {
                lo
            } else {
                v.clamp(lo, hi)
            }
        };
        x = fit(x, mx, mw, after.0);
        y = fit(y, my, mh, after.1);
    }
    (x, y)
}

/// Resize the palette and keep it on screen. See [`placed_after_resize`].
///
/// `width` and `height` are CSS pixels as the page measured them; `dpr` is
/// the page's devicePixelRatio. On Windows the window gets exactly
/// `css × dpr` physical pixels, which is what the page needs even when the
/// webview's pixel ratio and the window's scale factor disagree (a zoomed
/// webview, a scale factor not yet updated after a display change); with
/// `dpr` missing, and on other systems, the window's own scale factor is
/// used as before.
#[tauri::command]
fn resize_palette(app: AppHandle, width: f64, height: f64, dpr: Option<f64>) -> Result<(), String> {
    let Some(w) = app.get_webview_window("main") else {
        return Ok(());
    };
    let before = w.outer_size().map_err(err_str)?;
    // React runs the effect behind this on every render, so most calls ask for
    // the size the window already has. Typing would otherwise churn through a
    // resize per keystroke.
    // Windows only: elsewhere the page's ratio can differ from the scale the
    // toolkit converts with (WebKitGTK under fractional Wayland scaling
    // reports 1.5 where GTK scales by 2), and the window came out smaller
    let ratio = match dpr {
        Some(r) if cfg!(windows) && r.is_finite() && r > 0.0 => r,
        _ => w.scale_factor().map_err(err_str)?,
    };
    let want = tauri::PhysicalSize::new((width * ratio).round() as u32, (height * ratio).round() as u32);
    if before.width == want.width && before.height == want.height {
        return Ok(());
    }
    let pos = w.outer_position().map_err(err_str)?;
    w.set_size(want).map_err(err_str)?;
    let monitor = w.current_monitor().ok().flatten().map(|m| {
        let (mp, ms) = (m.position(), m.size());
        ((mp.x, mp.y), (ms.width as i32, ms.height as i32))
    });
    let (x, y) = placed_after_resize(
        (pos.x, pos.y),
        (want.width as i32, want.height as i32),
        monitor,
    );
    if (x, y) != (pos.x, pos.y) {
        w.set_position(tauri::PhysicalPosition::new(x, y))
            .map_err(err_str)?;
    }
    Ok(())
}

/// The page found the window shorter than the palette after a resize (#16):
/// written to the log with the numbers needed to tell why. Sizes only.
#[tauri::command]
fn note_palette_misfit(app: AppHandle, panel: f64, viewport: f64, dpr: f64) {
    let (scale, inner) = app
        .get_webview_window("main")
        .map(|w| (w.scale_factor().ok(), w.inner_size().ok()))
        .unwrap_or((None, None));
    log::warn!("palette taller than its window: panel {panel} css px, viewport {viewport}, dpr {dpr}, scale {scale:?}, inner {inner:?}");
}

#[cfg(test)]
mod clip_mcp_tests {
    use super::clip_for_mcp;
    use magpie_core::{clips, db};

    /// issue #6: a copied key reaches MCP clients starred, plain text as is
    #[test]
    fn mcp_gets_keys_masked_and_plain_clips_whole() {
        let conn = db::open_in_memory().unwrap();
        let key = format!("ghp_{}", "a1B2".repeat(9));
        clips::record_clip(&conn, &format!("GITHUB_TOKEN={key}"), 1000, 0).unwrap();
        clips::record_clip(&conn, "cargo build --release", 1001, 0).unwrap();
        let out: Vec<serde_json::Value> =
            clips::recent_clips(&conn, 10).unwrap().into_iter().map(clip_for_mcp).collect();
        let text: Vec<&str> = out.iter().map(|v| v["content"].as_str().unwrap()).collect();
        assert_eq!(text, ["cargo build --release", "GITHUB_TOKEN=ghp_a1****B2a1B2"]);
        let wire = serde_json::to_string(&out).unwrap();
        assert!(!wire.contains(&key), "the key is nowhere in what is sent");
        assert!(out.iter().all(|v| v["kind"] == "clip" && v["masked"].is_null()));
    }
}

#[cfg(test)]
mod hotkey_tests {
    use super::{resolve_selection_hotkey, DEFAULT_SELECTION_HOTKEY};

    #[test]
    fn selection_chord_is_on_by_default_off_when_removed_custom_when_set() {
        assert_eq!(resolve_selection_hotkey(None).as_deref(), Some(DEFAULT_SELECTION_HOTKEY));
        assert_eq!(resolve_selection_hotkey(Some("")), None, "an explicit removal stays removed");
        assert_eq!(resolve_selection_hotkey(Some("   ")), None);
        assert_eq!(resolve_selection_hotkey(Some(" Ctrl+Alt+F9 ")).as_deref(), Some("Ctrl+Alt+F9"));
    }

    #[test]
    fn the_default_never_collides_with_the_summon_chord() {
        assert_ne!(DEFAULT_SELECTION_HOTKEY, super::DEFAULT_HOTKEY);
    }
}

#[cfg(test)]
mod handoff_log_tests {
    use super::handoff_kind;
    use std::path::Path;

    /// The log names the kind of thing opened, never where it is (#20).
    #[test]
    fn the_log_gets_the_extension_at_most_never_the_path() {
        let cases = [
            (r"C:\Users\someone\Secret Plans\budget 2027.XLSX", false, ".xlsx file"),
            ("/home/someone/notes/today.md", false, ".md file"),
            ("/home/someone/private", true, "folder"),
            ("/home/someone/no-extension", false, "file"),
            ("/home/someone/odd.na me", false, "file"),
            ("/home/someone/long.abcdefghij", false, "file"),
            ("/home/someone/x.工作", false, "file"),
            ("/home/someone/trailing.", false, "file"),
        ];
        for (p, dir, want) in cases {
            let got = handoff_kind(Path::new(p), dir);
            assert_eq!(got, want, "{p}");
            assert!(!got.contains("someone"), "{got}");
        }
    }
}

#[cfg(test)]
mod search_cancel_tests {
    use super::take_search_conn;
    use magpie_core::db;
    use std::sync::atomic::AtomicU64;
    use std::sync::Arc;
    use tokio::sync::Mutex as AsyncMutex;

    const ENDLESS: &str =
        "WITH RECURSIVE c(x) AS (SELECT 1 UNION ALL SELECT x+1 FROM c) SELECT count(*) FROM c";

    /// The scenario from the report: an expensive stale query (the lone "v"
    /// of a retyped "vscode") is holding the connection when the next search
    /// arrives. The new search must cancel it and take over promptly instead
    /// of queueing behind it.
    #[tokio::test(flavor = "multi_thread", worker_threads = 4)]
    async fn a_new_search_cancels_the_running_one_and_takes_over() {
        let db = Arc::new(AsyncMutex::new(db::open_in_memory().expect("db")));
        let interrupt = Arc::new(db.try_lock().unwrap().get_interrupt_handle());
        let gen = Arc::new(AtomicU64::new(0));

        let (db2, int2, gen2) = (db.clone(), interrupt.clone(), gen.clone());
        let stale = tokio::spawn(async move {
            let conn = take_search_conn(&db2, &int2, &gen2)
                .await
                .expect("first ticket runs");
            let r: Result<i64, _> = conn.query_row(ENDLESS, [], |row| row.get(0));
            r.is_err() // the endless query can only end by being interrupted
        });
        // let the stale query actually start spinning on the connection
        tokio::time::sleep(std::time::Duration::from_millis(150)).await;

        let started = std::time::Instant::now();
        let conn = take_search_conn(&db, &interrupt, &gen)
            .await
            .expect("the latest ticket wins");
        let waited = started.elapsed();
        let v: i64 = conn.query_row("SELECT 5", [], |row| row.get(0)).expect("query");
        drop(conn);

        assert_eq!(v, 5, "the new search must run normally after the takeover");
        assert!(
            waited < std::time::Duration::from_secs(2),
            "the new search waited {waited:?}; it must not queue behind the stale scan"
        );
        assert!(stale.await.unwrap(), "the stale query must have been interrupted");
    }

    /// A burst of a hundred keystrokes: no deadlock, no panic, every ticket
    /// settles, and the newest one is the one that gets to run last.
    #[tokio::test(flavor = "multi_thread", worker_threads = 8)]
    async fn a_burst_of_searches_settles_with_the_newest_running_last() {
        let db = Arc::new(AsyncMutex::new(db::open_in_memory().expect("db")));
        let interrupt = Arc::new(db.try_lock().unwrap().get_interrupt_handle());
        let gen = Arc::new(AtomicU64::new(0));
        let ran = Arc::new(AtomicU64::new(0));
        let mut tasks = Vec::new();
        for i in 0..100u64 {
            let (db, int, gen, ran) = (db.clone(), interrupt.clone(), gen.clone(), ran.clone());
            tasks.push(tokio::spawn(async move {
                if let Some(conn) = take_search_conn(&db, &int, &gen).await {
                    // a short real query, so interrupts have something to hit
                    let _: Result<i64, _> = conn.query_row("SELECT 1", [], |r| r.get(0));
                    ran.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
                    return Some(i);
                }
                None
            }));
        }
        let mut winners = Vec::new();
        for t in tasks {
            if let Some(i) = tokio::time::timeout(std::time::Duration::from_secs(10), t)
                .await
                .expect("no deadlock")
                .expect("no panic")
            {
                winners.push(i);
            }
        }
        assert_eq!(gen.load(std::sync::atomic::Ordering::SeqCst), 100, "every ticket was issued");
        assert!(!winners.is_empty(), "at least one search ran");
        assert_eq!(winners.len() as u64, ran.load(std::sync::atomic::Ordering::SeqCst));
        // the connection is still healthy afterwards
        let v: i64 = db.lock().await.query_row("SELECT 2", [], |r| r.get(0)).unwrap();
        assert_eq!(v, 2);
    }

    /// Three keystrokes race for the lock: whoever is no longer the newest by
    /// the time it reaches the head of the queue must bail without running.
    #[tokio::test(flavor = "multi_thread", worker_threads = 4)]
    async fn a_superseded_ticket_does_no_work() {
        let db = Arc::new(AsyncMutex::new(db::open_in_memory().expect("db")));
        let interrupt = Arc::new(db.try_lock().unwrap().get_interrupt_handle());
        let gen = Arc::new(AtomicU64::new(0));

        // hold the connection so both tickets have to queue
        let guard = db.lock().await;
        let (db2, int2, gen2) = (db.clone(), interrupt.clone(), gen.clone());
        let older = tokio::spawn(async move {
            take_search_conn(&db2, &int2, &gen2).await.is_none()
        });
        tokio::time::sleep(std::time::Duration::from_millis(50)).await;
        let (db3, int3, gen3) = (db.clone(), interrupt.clone(), gen.clone());
        let newer = tokio::spawn(async move {
            take_search_conn(&db3, &int3, &gen3).await.is_some()
        });
        tokio::time::sleep(std::time::Duration::from_millis(50)).await;
        drop(guard); // tokio's mutex is fair: the older ticket wakes first

        assert!(older.await.unwrap(), "the overtaken ticket must bail");
        assert!(newer.await.unwrap(), "the newest ticket must get the connection");
    }

    /// The mechanism take_search_conn leans on: an interrupt raised from
    /// another thread stops a running statement with an error, and the
    /// connection stays usable for the next query.
    #[test]
    fn interrupt_stops_a_running_query_and_the_connection_survives() {
        let conn = db::open_in_memory().expect("in-memory db");
        let handle = conn.get_interrupt_handle();
        let t = std::thread::spawn(move || {
            std::thread::sleep(std::time::Duration::from_millis(60));
            handle.interrupt();
        });
        // unbounded recursive CTE: runs until something stops it
        let started = std::time::Instant::now();
        let r: Result<i64, _> = conn.query_row(
            "WITH RECURSIVE c(x) AS (SELECT 1 UNION ALL SELECT x+1 FROM c) SELECT count(*) FROM c",
            [],
            |row| row.get(0),
        );
        t.join().unwrap();
        assert!(r.is_err(), "the interrupt must surface as an error");
        assert!(
            started.elapsed() < std::time::Duration::from_secs(5),
            "the query must stop near the interrupt, not run on"
        );
        let ok: i64 = conn
            .query_row("SELECT 41 + 1", [], |row| row.get(0))
            .expect("the connection must survive an interrupt");
        assert_eq!(ok, 42);
    }

    /// Raising the flag while nothing runs must not poison later queries:
    /// take_search_conn interrupts before it knows whether a search is
    /// actually in flight.
    #[test]
    fn interrupt_with_nothing_running_is_harmless() {
        let conn = db::open_in_memory().expect("in-memory db");
        conn.get_interrupt_handle().interrupt();
        let ok: i64 = conn
            .query_row("SELECT 7", [], |row| row.get(0))
            .expect("a statement started after the flag must run normally");
        assert_eq!(ok, 7);
    }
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

#[cfg(test)]
mod placement_tests {
    use super::{placed_after_resize, PREVIEW_TOTAL_WIDTH};

    const HD: Option<((i32, i32), (i32, i32))> = Some(((0, 0), (1366, 768)));

    #[test]
    fn growing_into_the_reserved_box_never_moves_the_window() {
        // show_window seats a 720-wide palette at the left edge of the centred
        // 1092 box: x = (2560 - 1092) / 2 = 734. Opening the pane grows into
        // room that is already reserved, so the position must not change.
        let wide = Some(((0, 0), (2560, 1440)));
        assert_eq!(
            placed_after_resize((734, 456), (1092, 480), wide),
            (734, 456)
        );
        // and the whole box sits centred: 734 + 1092 = 1826, 2560 - 1826 = 734
        assert_eq!(2560 - (734 + 1092), 734);
    }

    #[test]
    fn the_reserved_box_fits_a_1366_screen() {
        // x = (1366 - 1092) / 2 = 137, and 137 + 1092 = 1229 <= 1366, so
        // opening the pane must stay put
        assert_eq!(placed_after_resize((137, 200), (1092, 480), HD), (137, 200));
    }

    #[test]
    fn a_palette_dragged_against_the_right_edge_is_pulled_back() {
        let (x, _) = placed_after_resize((640, 200), (1092, 480), HD);
        assert_eq!(x, 274, "clamped so the right edge lands exactly on 1366");
        assert_eq!(x + 1092, 1366);
    }

    #[test]
    fn height_only_changes_leave_the_window_alone() {
        // 100 + 620 = 720, inside the 768-tall screen, so nothing should move
        assert_eq!(placed_after_resize((323, 100), (720, 620), HD), (323, 100));
    }

    #[test]
    fn a_tall_palette_is_pulled_up_onto_the_screen() {
        let (_, y) = placed_after_resize((323, 600), (720, 620), HD);
        assert_eq!(y, 148);
        assert_eq!(y + 620, 768);
    }

    #[test]
    fn a_window_larger_than_the_monitor_pins_to_the_corner() {
        assert_eq!(placed_after_resize((100, 100), (2000, 900), HD), (0, 0));
    }

    #[test]
    fn a_second_monitor_clamps_to_its_own_offset() {
        // a 1366-wide display sitting to the right of a 2560-wide primary
        let right = Some(((2560, 0), (1366, 768)));
        let (x, y) = placed_after_resize((2883, 200), (1092, 480), right);
        assert_eq!((x, y), (2834, 200));
        assert!(x >= 2560 && x + 1092 <= 2560 + 1366);
    }

    #[test]
    fn no_monitor_information_leaves_the_window_alone() {
        assert_eq!(placed_after_resize((323, 200), (1092, 480), None), (323, 200));
    }

    #[test]
    fn shrinking_back_keeps_the_left_edge() {
        // close the pane: the palette stays where its left edge always was
        let wide = Some(((0, 0), (2560, 1440)));
        assert_eq!(placed_after_resize((734, 456), (720, 480), wide), (734, 456));
    }

    #[test]
    fn the_reserved_width_matches_the_frontend_constants() {
        // WINDOW_WIDTH (720) + PREVIEW_PANE_WIDTH (372) in src/App.tsx; the
        // static sweep checks the TS side, this pins the Rust side to it
        assert_eq!(PREVIEW_TOTAL_WIDTH, 1092.0);
    }
}

/// Restart after installing an update.
///
/// The single-instance lock has to be released first. `restart()` spawns the
/// replacement process and only then exits this one, so a lock still held here
/// makes the replacement see a running instance and quit on startup, leaving
/// the user with nothing after an update. Windows never reaches this path (the
/// updater runs the NSIS installer and exits through `process::exit`), but
/// macOS and Linux do.
#[tauri::command]
fn restart_for_update(app: AppHandle) {
    log::info!("update installed; releasing the single-instance lock and restarting");
    tauri_plugin_single_instance::destroy(&app);
    app.restart();
}

/// Every page, file, folder or app magpie hands to another program goes
/// through these, and each leaves one line in the log saying why, and for a
/// file its extension; never the address, the path or the app's name. A
/// browser that seems to open by itself (#20) can then be told apart from one
/// magpie opened.
fn open_web(app: &AppHandle, url: &str, why: &str) -> Result<(), String> {
    use tauri_plugin_opener::OpenerExt;
    let r = app.opener().open_url(url, None::<&str>).map_err(err_str);
    log_handoff("web page", why, &r);
    r
}

/// A file or folder in the program the OS picks for it.
fn open_default(path: &Path, why: &str) -> Result<(), String> {
    let r = tauri_plugin_opener::open_path(path, None::<&str>).map_err(err_str);
    log_handoff(&handoff_kind(path, path.is_dir()), why, &r);
    r
}

/// What the log calls a file or folder: its extension at most. An extension
/// is a kind of file, short and plain; anything else is left out rather than
/// written down.
fn handoff_kind(path: &Path, is_dir: bool) -> String {
    if is_dir {
        return "folder".to_string();
    }
    match path.extension().and_then(|e| e.to_str()) {
        Some(e) if !e.is_empty() && e.len() <= 8 && e.chars().all(|c| c.is_ascii_alphanumeric()) => {
            format!(".{} file", e.to_ascii_lowercase())
        }
        _ => "file".to_string(),
    }
}

/// An installed app from the app list.
fn start_app(target: &str, why: &str) -> Result<(), String> {
    let r = magpie_core::apps::launch_app(target).map_err(err_str);
    log_handoff("app", why, &r);
    r
}

fn log_handoff(what: &str, why: &str, r: &Result<(), String>) {
    match r {
        Ok(()) => log::info!("opened a {what} ({why})"),
        // the error text can carry the path or the address: not logged
        Err(_) => log::warn!("could not open a {what} ({why})"),
    }
}

/// Hide the palette window. Every hide goes through here so the page hears
/// of it ("palette-hidden") and can drop what should not outlive a summon,
/// such as the preview pane (#13), while the window is out of sight.
fn hide_palette(app: &AppHandle) {
    if let Some(w) = app.get_webview_window("main") {
        let _ = w.hide();
    }
    let _ = app.emit("palette-hidden", ());
}

/// Put the palette away and give the focus back (#9). On macOS hiding only
/// the window left magpie the active app, so the window underneath showed as
/// inactive until clicked; hiding the app hands activation back to the app
/// that had it. For dismissals only: after launching or revealing something,
/// that app takes the focus itself and the window alone is hidden.
fn dismiss_palette(app: &AppHandle) {
    hide_palette(app);
    #[cfg(target_os = "macos")]
    let _ = app.hide();
}

/// Esc and the like from the page: see [`dismiss_palette`].
#[tauri::command]
fn dismiss(app: AppHandle) {
    dismiss_palette(&app);
}

/// The summon a paint is awaited for (#10). On macOS a hidden window is not
/// drawn: the page's timers run, but a frame asked for at the hide comes only
/// with the next summon (measured on a macOS runner: 4.0-4.3 s after 4 s
/// hidden, 64 s after 64 s). What the page changed out of sight (the ★ tab,
/// the preview pane put away) so reached the screen after the window was
/// back, the stale frame first. A summon keeps the window transparent until
/// the page says it has painted ([`palette_painted`], 48-125 ms there) or
/// [`REVEAL_FALLBACK`] passes. 0 = none pending. Windows and Linux are left
/// as they were: nothing waits.
static REVEAL_PENDING: AtomicU64 = AtomicU64::new(0);
#[cfg(target_os = "macos")]
static REVEAL_SEQ: AtomicU64 = AtomicU64::new(0);
/// When the pending summon began, for the log line that says how long the
/// paint took (a slow or missing one is what a stale frame would come from).
static REVEAL_SINCE: StdMutex<Option<std::time::Instant>> = StdMutex::new(None);
/// The longest a summon stays transparent when no paint is reported: past
/// the slowest answer measured, short enough that a page that never answers
/// (still loading at launch) costs a fifth of a second.
#[cfg(target_os = "macos")]
const REVEAL_FALLBACK: std::time::Duration = std::time::Duration::from_millis(200);

fn reveal_elapsed_ms() -> u128 {
    REVEAL_SINCE
        .lock()
        .ok()
        .and_then(|g| *g)
        .map(|t| t.elapsed().as_millis())
        .unwrap_or(0)
}

/// Set the palette window's opacity (0 to 1); see [`REVEAL_PENDING`].
#[cfg(target_os = "macos")]
fn set_palette_alpha(app: &AppHandle, alpha: f64) {
    use objc2_app_kit::NSWindow;
    let Some(w) = app.get_webview_window("main") else { return };
    let w2 = w.clone();
    let _ = w.run_on_main_thread(move || {
        let Ok(ptr) = w2.ns_window() else { return };
        // SAFETY: the live NSWindow tao owns for this window, on the main thread
        let ns: &NSWindow = unsafe { &*(ptr as *const NSWindow) };
        ns.setAlphaValue(alpha);
    });
}

/// End the wait for summon `seq`, if it is still the one pending. Returns
/// whether it was.
fn reveal(app: &AppHandle, seq: u64) -> bool {
    if seq == 0
        || REVEAL_PENDING
            .compare_exchange(seq, 0, Ordering::SeqCst, Ordering::SeqCst)
            .is_err()
    {
        return false;
    }
    #[cfg(target_os = "macos")]
    set_palette_alpha(app, 1.0);
    #[cfg(not(target_os = "macos"))]
    let _ = app;
    true
}

/// The page has painted what summon `seq` shows: the window can be seen.
#[tauri::command]
fn palette_painted(app: AppHandle, seq: u64) {
    if reveal(&app, seq) {
        log::info!("palette painted {} ms after the summon", reveal_elapsed_ms());
    }
}

/// Start the wait for a paint before the window is shown (macOS only, see
/// [`REVEAL_PENDING`]). Returns the summon's number, sent with
/// "palette-shown" so the page can answer for it; 0 when nothing waits.
fn begin_reveal(app: &AppHandle) -> u64 {
    #[cfg(target_os = "macos")]
    {
        let seq = REVEAL_SEQ.fetch_add(1, Ordering::SeqCst) + 1;
        REVEAL_PENDING.store(seq, Ordering::SeqCst);
        if let Ok(mut g) = REVEAL_SINCE.lock() {
            *g = Some(std::time::Instant::now());
        }
        set_palette_alpha(app, 0.0);
        let app = app.clone();
        std::thread::spawn(move || {
            std::thread::sleep(REVEAL_FALLBACK);
            if reveal(&app, seq) {
                log::warn!(
                    "no paint reported {} ms after the summon; palette shown anyway",
                    reveal_elapsed_ms()
                );
            }
        });
        seq
    }
    #[cfg(not(target_os = "macos"))]
    {
        let _ = app;
        0
    }
}

/// The summon key and `--toggle`. Each press leaves a line in the log (#20: a
/// press that brought up a browser instead could not be told apart from one
/// magpie never received).
fn toggle_window(app: &AppHandle, from: &str) {
    let Some(w) = app.get_webview_window("main") else {
        log::warn!("{from}: no palette window");
        return;
    };
    let shown = match w.is_visible() {
        Ok(v) => v,
        Err(e) => {
            log::warn!("{from}: could not tell whether the palette is shown ({e}); showing it");
            false
        }
    };
    if shown {
        log::info!("{from}: palette was shown, hiding it");
        dismiss_palette(app);
    } else {
        log::info!("{from}: palette was hidden, showing it");
        show_window(app);
    }
}

/// Let the palette appear over another app's full-screen Space.
///
/// `set_visible_on_all_workspaces` only sets `CanJoinAllSpaces`. A full-screen
/// app lives in its own Space, and AppKit keeps every window out of it unless
/// the window also carries `FullScreenAuxiliary`; without that flag the hotkey
/// appears to do nothing while, say, a browser or video is full screen. Both
/// flags are OR-ed in so tao's own bookkeeping of the first one is preserved.
#[cfg(target_os = "macos")]
fn allow_over_fullscreen(w: &tauri::WebviewWindow) {
    use objc2_app_kit::{NSWindow, NSWindowCollectionBehavior};
    let w = w.clone();
    let _ = w.clone().run_on_main_thread(move || {
        let Ok(ptr) = w.ns_window() else { return };
        // SAFETY: the pointer is the live NSWindow tao owns for this webview
        // window, and NSWindow is main-thread-only, which this closure is
        let ns: &NSWindow = unsafe { &*(ptr as *const NSWindow) };
        let behavior = ns.collectionBehavior()
            | NSWindowCollectionBehavior::CanJoinAllSpaces
            | NSWindowCollectionBehavior::FullScreenAuxiliary;
        ns.setCollectionBehavior(behavior);
    });
}

fn show_window(app: &AppHandle) {
    if let Some(w) = app.get_webview_window("main") {
        // launcher position: horizontally centered, upper fifth (Spotlight
        // convention) — on the monitor the CURSOR is on, so multi-display
        // users summon the palette where they're looking. Monitor offsets
        // are global coordinates; the old math ignored them and always
        // landed on the primary display.
        let monitor = app
            .cursor_position()
            .ok()
            .and_then(|cur| {
                w.available_monitors().ok().and_then(|mons| {
                    mons.into_iter().find(|m| {
                        let p = m.position();
                        let s = m.size();
                        cur.x >= p.x as f64
                            && cur.x < (p.x + s.width as i32) as f64
                            && cur.y >= p.y as f64
                            && cur.y < (p.y + s.height as i32) as f64
                    })
                })
            })
            .or_else(|| w.current_monitor().ok().flatten());
        if let (Some(monitor), Ok(size)) = (monitor, w.outer_size()) {
            let mp = monitor.position();
            let ms = monitor.size();
            // Centre the box the palette can GROW into, not the palette
            // itself. The preview pane extends the window to the right, and
            // moving the window at that moment does not work everywhere
            // (macOS applies set_size asynchronously, so a reposition
            // computed right after it reads stale geometry). Reserving the
            // expanded footprint up front means opening and closing the pane
            // is a pure resize with the left edge pinned: nothing has to
            // move, on any platform. The palette sits slightly left of
            // centre as a result; the pane opens into the reserved half.
            let reserved = (PREVIEW_TOTAL_WIDTH * monitor.scale_factor()) as i32;
            let span = reserved.max(size.width as i32);
            let x = mp.x + ((ms.width as i32 - span) / 2).max(0);
            let y = mp.y + (ms.height as f64 * 0.22) as i32;
            let _ = w.set_position(tauri::PhysicalPosition::new(x, y));
        }
        // above everything, on every summon: re-assert topmost (another app
        // may have claimed it) and follow the user across macOS Spaces
        let _ = w.set_always_on_top(true);
        let _ = w.set_visible_on_all_workspaces(true);
        #[cfg(target_os = "macos")]
        allow_over_fullscreen(&w);
        // transparent until the page has painted this summon (#10); set
        // before anything orders the window in, the app unhide included
        let seq = if w.is_visible().unwrap_or(false) { 0 } else { begin_reveal(app) };
        // a dismissal hid the whole app on macOS (#9): bring it back first
        #[cfg(target_os = "macos")]
        let _ = app.show();
        if let Err(e) = w.show() {
            log::warn!("could not show the palette: {e}");
        }
        if let Err(e) = w.set_focus() {
            log::warn!("could not focus the palette: {e}");
        }
        let _ = app.emit("palette-shown", seq);
        rescan_apps_if_stale(app);
    }
}

/// A command-line request from a launch, for the log: which flags, never the
/// query text.
fn describe_request(req: &cli::Request) -> String {
    if req.is_empty() {
        return "no arguments".into();
    }
    let mut parts = Vec::new();
    if req.toggle {
        parts.push("--toggle".to_string());
    }
    if let Some(s) = &req.source {
        parts.push(format!("--source {s}"));
    }
    if req.query.is_some() {
        parts.push("--query".into());
    }
    parts.join(" ")
}

/// The request magpie was started with, kept until the page has loaded and
/// asks for it (an event sent during setup would reach no one).
static FIRST_LAUNCH: StdMutex<Option<cli::Request>> = StdMutex::new(None);

/// Act on a launch's arguments in the running copy: `--toggle` alone hides
/// a showing palette; a tab or a query shows it and the page applies them;
/// a plain launch shows it, as it always did.
fn handle_request(app: &AppHandle, req: cli::Request) {
    if req.toggle && !req.opens_something() {
        toggle_window(app, "--toggle");
        return;
    }
    if req.opens_something() {
        let _ = app.emit("open-request", &req);
    }
    show_window(app);
}

/// The page, once loaded, collects the request of the launch that started
/// magpie (see [`FIRST_LAUNCH`]).
#[tauri::command]
fn take_launch_request() -> Option<cli::Request> {
    FIRST_LAUNCH.lock().ok()?.take()
}

pub fn run() {
    // The AppImage keeps running on X11 (XWayland under Wayland), as it did
    // when the bundler forced it; tauri-cli 2.12 stopped forcing it while
    // fixing #15 (the bundled libwayland-client is gone). A choice the user
    // makes with GDK_BACKEND still wins. Set before GTK starts, while only
    // this thread runs.
    #[cfg(target_os = "linux")]
    if std::env::var_os("APPIMAGE").is_some() && std::env::var_os("GDK_BACKEND").is_none() {
        std::env::set_var("GDK_BACKEND", "x11");
    }
    // `mut` is only exercised by the macOS activation-policy call below
    #[cfg_attr(not(target_os = "macos"), allow(unused_mut))]
    let mut app = tauri::Builder::default()
        // Registered before everything else so a second launch exits before it
        // opens the database or claims a tray icon. magpie lives in the tray
        // and answers to a hotkey, so clicking the icon again means "show me
        // the palette", never "start another copy".
        .plugin(tauri_plugin_single_instance::init(|app, argv, _cwd| {
            let req = cli::parse(cli::after_program(argv));
            log::info!("second launch requested ({}); summoning the running instance", describe_request(&req));
            handle_request(app, req);
        }))
        // logging first, so every later plugin/setup line can log. Info level,
        // one rotated file in the OS log dir — enough forensics for bug
        // reports, small enough to attach to an issue. Queries are never
        // logged (privacy).
        .plugin(
            tauri_plugin_log::Builder::new()
                .level(log::LevelFilter::Info)
                .max_file_size(2_000_000)
                .rotation_strategy(tauri_plugin_log::RotationStrategy::KeepOne)
                .targets([
                    tauri_plugin_log::Target::new(tauri_plugin_log::TargetKind::LogDir {
                        file_name: Some("magpie".into()),
                    }),
                    tauri_plugin_log::Target::new(tauri_plugin_log::TargetKind::Stdout),
                ])
                .build(),
        )
        .plugin(tauri_plugin_opener::init())
        .plugin(tauri_plugin_notification::init())
        .plugin(tauri_plugin_dialog::init())
        .plugin(tauri_plugin_updater::Builder::new().build())
        .plugin(tauri_plugin_global_shortcut::Builder::new().build())
        // launch at login: a LaunchAgent on macOS, the HKCU Run key on
        // Windows, an XDG autostart entry on Linux. Off until the user
        // switches it on in settings.
        .plugin(tauri_plugin_autostart::init(
            tauri_plugin_autostart::MacosLauncher::LaunchAgent,
            None,
        ))
        .setup(|app| {
            log::info!("magpie v{} starting", app.package_info().version);
            // macOS activation policy is set in `run`, before the event loop
            // starts; doing it here is too late for the palette window.
            let data_dir = app.path().app_data_dir()?;
            let db_path = data_dir.join("stars.db");
            let model_dir = data_dir.join("models");
            let conn = db::open(&db_path)?;
            sync::ensure_embed_model(&conn)?;
            // must be set before model init spawns: hf-hub reads HF_ENDPOINT
            if let Ok(Some(ep)) = db::meta_get(&conn, "hf_endpoint") {
                if !ep.is_empty() {
                    std::env::set_var("HF_ENDPOINT", ep);
                }
            }
            let clipboard_enabled = db::meta_get(&conn, "clipboard_enabled")
                .ok()
                .flatten()
                .as_deref()
                == Some("1");
            // clip housekeeping on every launch: retention window + count cap
            {
                let days = db::meta_get(&conn, "clip_retention_days")
                    .ok()
                    .flatten()
                    .and_then(|s| s.parse().ok())
                    .unwrap_or(30u32);
                let _ = clips::prune_clips(&conn, days, unix_now());
                let cap = db::meta_get(&conn, "clip_max_entries")
                    .ok()
                    .flatten()
                    .and_then(|s| s.parse().ok())
                    .unwrap_or(0u32);
                let _ = clips::prune_clips_to_count(&conn, cap);
            }
            let store = VectorStore::load(&conn).unwrap_or_else(|_| VectorStore::empty());

            // opened after `conn` so migrations have already run once; this
            // twin only ever reads (interactive searches), so a cancelled
            // search can never take a write down with it
            let search_conn = db::open(&db_path)?;
            let search_interrupt = search_conn.get_interrupt_handle();

            app.manage(AppState {
                db_path,
                model_dir,
                db: AsyncMutex::new(conn),
                search_db: AsyncMutex::new(search_conn),
                search_interrupt,
                search_gen: AtomicU64::new(0),
                store: Arc::new(StdMutex::new(store)),
                dirs: Default::default(),
                embedder: Arc::new(StdMutex::new(None)),
                model_status: Arc::new(StdMutex::new("loading".into())),
                siglip: Arc::new(StdMutex::new(None)),
                siglip_status: Arc::new(StdMutex::new("loading".into())),
                sync_running: Arc::new(AtomicBool::new(false)),
                local_indexing: Arc::new(AtomicBool::new(false)),
                video_indexing: Arc::new(AtomicBool::new(false)),
                video_note: Arc::new(StdMutex::new(String::new())),
                ffmpeg_status: Arc::new(StdMutex::new(String::new())),
                model_initing: Arc::new(AtomicBool::new(false)),
                model_reinit: Arc::new(AtomicBool::new(false)),
                siglip_initing: Arc::new(AtomicBool::new(false)),
                siglip_reinit: Arc::new(AtomicBool::new(false)),
                models_paused: Arc::new(AtomicBool::new(false)),
                apps: Arc::new(StdMutex::new(Vec::new())),
                app_icons: Arc::new(StdMutex::new(std::collections::HashMap::new())),
                icon_stamps: Arc::new(StdMutex::new(std::collections::HashMap::new())),
                timers: Arc::new(StdMutex::new(Vec::new())),
                timer_seq: Arc::new(AtomicU64::new(0)),
                update_badge: Arc::new(StdMutex::new(String::new())),
                ocr: Arc::new(StdMutex::new(None)),
                ocr_status: Arc::new(StdMutex::new(String::new())),
                ocr_initing: Arc::new(AtomicBool::new(false)),
                ocr_reinit: Arc::new(AtomicBool::new(false)),
                ocr_indexing: Arc::new(AtomicBool::new(false)),
                clip_watch: Arc::new(AtomicBool::new(clipboard_enabled)),
                clip_thread_alive: Arc::new(AtomicBool::new(false)),
                mcp: Arc::new(StdMutex::new(None)),
                mcp_status: Arc::new(StdMutex::new(String::new())),
                watcher: Arc::new(StdMutex::new(None)),
                pending: Arc::new(StdMutex::new(watch::Pending::default())),
                watch_status: Arc::new(StdMutex::new(String::new())),
                watched_folders: Arc::new(AtomicUsize::new(0)),
            });
            if clipboard_enabled {
                spawn_clip_watcher(app.handle().clone());
            }
            spawn_app_scan(app.handle().clone());
            spawn_ffmpeg_check(app.handle().clone());
            spawn_term_notices(app.handle().clone());
            // Windows 11 rounds the palette window itself (#16); Windows 10
            // cannot, and the panel then drops its CSS radius to match
            #[cfg(windows)]
            if let Some(w) = app.get_webview_window("main") {
                if let Ok(h) = w.hwnd() {
                    let round = magpie_core::corners::round(h.0 as isize);
                    let _ = WINDOW_CORNERS.set(if round { "round" } else { "square" });
                    log::info!("window corners: {}", if round { "rounded by the system" } else { "square" });
                }
            }
            // the MCP server for AI assistants, only if the user switched it on
            {
                let state = app.state::<AppState>();
                let on = db::open(&state.db_path)
                    .ok()
                    .and_then(|c| db::meta_get(&c, "mcp_enabled").ok().flatten())
                    .map(|v| v == "1")
                    .unwrap_or(false);
                if on {
                    *state.mcp_status.lock().unwrap() = "starting".into();
                    start_mcp(app.handle().clone());
                }
            }

            // file changes: a watcher on every indexed folder (unless switched
            // off) and the ticker that turns its events into scoped re-indexes
            rewatch(app.handle());
            spawn_watch_ticker(app.handle().clone());

            // tray: Show / Sync / Settings / Quit (labels follow the UI language)
            let ui_lang = {
                let state = app.state::<AppState>();
                db::open(&state.db_path)
                    .ok()
                    .and_then(|c| db::meta_get(&c, "ui_lang").ok().flatten())
                    .unwrap_or_else(|| "en".into())
            };
            let menu = build_tray_menu(app.handle(), &ui_lang, "")?;
            #[allow(unused_mut)]
            let mut tray = TrayIconBuilder::with_id("main")
                .icon(app.default_window_icon().unwrap().clone())
                .menu(&menu)
                .on_menu_event(|app, event| match event.id.as_ref() {
                    "show" => show_window(app),
                    "sync" => spawn_sync(app.clone()),
                    "settings" | "update" => {
                        show_window(app);
                        let _ = app.emit("open-settings", ());
                    }
                    "quit" => app.exit(0),
                    // off the main thread: a pause waits for a pass to let go
                    "pause" | "resume" => {
                        let (app, pause) = (app.clone(), event.id.as_ref() == "pause");
                        std::thread::spawn(move || pause_models_now(&app, pause));
                    }
                    _ => {}
                });
            // Linux writes the tray image to disk: $XDG_RUNTIME_DIR/tray-icon,
            // or without it a /tmp/tray-icon shared by every user, where the
            // second user to start magpie got "Permission denied" and the app
            // died in setup. The app's own cache folder is per user.
            #[cfg(target_os = "linux")]
            if let Ok(dir) = app.path().app_cache_dir() {
                tray = tray.temp_dir_path(dir.join("tray-icon"));
            }
            // no tray (a desktop without one, or one that refuses) leaves the
            // hotkey working; it must not stop the app from starting
            if let Err(e) = tray.build(app) {
                log::warn!("tray icon unavailable: {e}");
            }

            // register the stored (or default) summon hotkey. Registration can
            // fail when another launcher owns the chord — degrade to tray-only
            // instead of crashing the app.
            let (hotkey, selection) = {
                let state = app.state::<AppState>();
                let db_path = state.db_path.clone();
                let conn = db::open(&db_path).ok();
                let get = |k: &str| conn.as_ref().and_then(|c| db::meta_get(c, k).ok().flatten());
                (
                    get("hotkey").unwrap_or_else(|| DEFAULT_HOTKEY.to_string()),
                    resolve_selection_hotkey(get("hotkey_selection").as_deref()),
                )
            };
            if let Err(e) = register_hotkeys(app.handle(), &hotkey, selection.as_deref()) {
                log::warn!("global shortcut {hotkey} unavailable: {e}");
                // the selection chord may be the one that failed; keep the
                // summon chord alive on its own rather than losing both
                if selection.is_some() {
                    let _ = register_hotkeys(app.handle(), &hotkey, None);
                }
            }
            // on a Wayland desktop the key is the desktop's to bind (#15):
            // through its own IPC where it has one; it runs tools, so not
            // on this thread
            #[cfg(target_os = "linux")]
            {
                let key = hotkey.clone();
                std::thread::spawn(move || wayland_hotkey::apply(&key));
            }
            // started with arguments: show the palette; the page collects a
            // tab or a query once it has loaded (take_launch_request)
            let first = cli::parse(std::env::args().skip(1));
            if !first.is_empty() {
                log::info!("started with {}", describe_request(&first));
                if first.opens_something() {
                    if let Ok(mut slot) = FIRST_LAUNCH.lock() {
                        *slot = Some(first);
                    }
                }
                show_window(app.handle());
            }

            spawn_model_init(app.handle().clone());
            // a fresh install: open on the welcome screen, which asks about
            // semantic search before anything is downloaded (#8)
            if semantic_choice(&app.state::<AppState>()) == magpie_core::semantic::Choice::Undecided {
                log::info!("first start: showing the welcome screen");
                show_window(app.handle());
            }
            // the image model only when something already needs it; an index
            // pass or a copied image loads it later if that changes
            {
                let state = app.state::<AppState>();
                let needed = db::open(&state.db_path)
                    .ok()
                    .and_then(|c| files::needs_image_model(&c).ok())
                    .unwrap_or(true); // unsure: keep the old behaviour
                if needed {
                    spawn_siglip_init(app.handle().clone());
                } else {
                    *state.siglip_status.lock().unwrap() = IMAGE_MODEL_IDLE.into();
                    log::info!("no images, videos or image clips indexed; image model stays unloaded");
                }
            }
            // OCR is opt-in; only spin it up when the user enabled it
            {
                let state = app.state::<AppState>();
                let on = db::open(&state.db_path)
                    .ok()
                    .and_then(|c| db::meta_get(&c, "ocr_enabled").ok().flatten())
                    .map(|v| v == "1")
                    .unwrap_or(false);
                if on {
                    spawn_ocr_init(app.handle().clone());
                }
            }
            // refresh quietly at launch: stars (if token configured) + local folders
            spawn_sync(app.handle().clone());
            spawn_local_index(app.handle().clone());
            spawn_bookmark_sync(app.handle().clone());
            // periodic full re-scan: the reconciliation behind the file
            // watcher (deleted/changed files it missed, bookmarks, videos).
            // Every `rescan_minutes` (default 30, 0 = off), read once a
            // minute so a change in settings applies without a restart.
            // installed apps change while magpie stays open for days: re-list
            // them and refresh the icons of new or updated ones. Its own timer,
            // not the file rescan's, which can be switched off. All off the
            // main thread; with nothing changed a pass is a stat per app.
            let apps_timer = app.handle().clone();
            let every = app_rescan_every();
            tauri::async_runtime::spawn(async move {
                loop {
                    tokio::time::sleep(every).await;
                    spawn_app_scan(apps_timer.clone());
                }
            });

            let periodic = app.handle().clone();
            tauri::async_runtime::spawn(async move {
                let mut elapsed: u64 = 0;
                loop {
                    tokio::time::sleep(std::time::Duration::from_secs(60)).await;
                    elapsed += 1;
                    let every = rescan_minutes(&periodic);
                    if every == 0 || elapsed < every {
                        continue;
                    }
                    elapsed = 0;
                    spawn_local_index(periodic.clone());
                    spawn_bookmark_sync(periodic.clone());
                    spawn_video_index(periodic.clone());
                    // no-op unless the engine is loaded (OCR setting on)
                    spawn_ocr_index(periodic.clone());
                }
            });
            Ok(())
        })
        .on_window_event(|window, event| {
            if let tauri::WindowEvent::CloseRequested { api, .. } = event {
                dismiss_palette(window.app_handle());
                api.prevent_close();
            }
        })
        .invoke_handler(tauri::generate_handler![
            commands::search_stars,
            commands::get_status,
            commands::set_token,
            commands::start_sync,
            commands::open_repo,
            commands::search_local,
            commands::search_by_image,
            commands::preview_thumb,
            commands::set_max_file_mb,
            commands::set_hotkey,
            commands::set_hf_endpoint,
            commands::list_folders,
            commands::add_folder,
            commands::add_folders,
            commands::common_places,
            commands::file_origin,
            commands::web_details,
            commands::recall_today,
            commands::recall_skip,
            commands::today_line,
            commands::get_pinned_folders,
            commands::set_pinned_folders,
            commands::pinned_rows,
            commands::open_folder,
            commands::folder_files,
            commands::search_scripts,
            commands::run_script,
            commands::scripts_folder,
            commands::open_scripts_folder,
            commands::set_scripts_folder,
            commands::search_workspaces,
            commands::list_workspaces,
            commands::workspace_add,
            commands::workspace_remove_item,
            commands::workspace_delete,
            commands::open_workspace,
            commands::app_choices,
            commands::get_edit_rules,
            commands::set_edit_rules,
            commands::edit_file,
            commands::remove_folder,
            commands::index_local,
            commands::rebuild_folder,
            commands::rebuild_stars,
            commands::disconnect_github,
            commands::set_app_folder,
            commands::set_semantic,
            commands::pause_semantic,
            commands::run_action,
            commands::top_processes,
            commands::search_web,
            commands::search_apps,
            commands::launch_app,
            commands::sync_bookmarks_now,
            commands::search_clips,
            commands::copy_image_clip,
            commands::set_clipboard_enabled,
            commands::set_clip_retention,
            commands::set_clip_max_entries,
            commands::delete_clip,
            commands::clear_clips_now,
            commands::copy_clip,
            commands::set_ui_lang,
            commands::set_app_aliases,
            commands::set_video_indexing,
            commands::set_video_decode,
            commands::get_preview,
            commands::record_hit_use,
            commands::paste_clip,
            commands::play_video,
            commands::export_settings,
            commands::import_settings,
            commands::set_update_badge,
            commands::set_ocr,
            commands::set_ocr_pdf,
            commands::set_term_notify,
            commands::calc_query,
            commands::toggle_pin_clip,
            commands::copy_file_clip,
            commands::open_log_dir,
            commands::open_accessibility_settings,
            take_launch_request,
            commands::open_file,
            restart_for_update,
            resize_palette,
            note_palette_misfit,
            dismiss,
            palette_painted,
            commands::recent_hits,
            commands::append_note,
            commands::search_notes,
            commands::set_note_path,
            commands::open_note_file,
            commands::set_selection_hotkey,
            commands::set_skip_worktrees,
            commands::set_index_threads,
            commands::set_mcp,
            commands::rotate_mcp_token,
            commands::set_watch,
            commands::set_rescan_minutes,
            commands::get_autostart,
            commands::set_autostart,
            commands::app_icon,
            commands::search_commands,
            commands::run_system_command,
            commands::list_processes,
            commands::end_process,
            commands::open_path_default,
            commands::reveal_app,
            commands::run_app_as_admin,
            commands::pdf_markdown,
            commands::save_pdf_markdown,
            commands::copy_png,
            commands::refresh_app_icons,
            commands::browser_icon,
            commands::web_sources,
            commands::ocr_clipboard,
            commands::list_port_processes,
            commands::installed_editors,
            commands::open_in_terminal,
            commands::open_in_editor,
            commands::trash_path,
            commands::cached_app_icons,
            commands::clip_diff,
            commands::recent_downloads,
            commands::save_clip_image,
            commands::start_timer,
            commands::list_timers,
            commands::cancel_timer
        ])
        .build(tauri::generate_context!())
        .expect("error while building tauri application");
    // A launcher is an accessory app, like Spotlight: no Dock icon, no Cmd-Tab
    // entry, and its windows can overlay another app's full-screen Space.
    //
    // This has to happen BEFORE the event loop starts, not in `setup`. tao
    // applies the stored policy in applicationDidFinishLaunching and only then
    // emits Ready; Tauri creates the config windows inside that Ready handler,
    // just before `setup` runs. A window created while the app is Regular is
    // never admitted to a full-screen Space afterwards, whatever the policy
    // or collection behaviour is changed to later (verified on macOS 26), so
    // the switch in `setup` looked right in every log and still left the
    // palette invisible over full-screen apps.
    #[cfg(target_os = "macos")]
    app.set_activation_policy(tauri::ActivationPolicy::Accessory);
    app.run(|_app, _event| {});
}
