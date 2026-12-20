//! Thin Tauri shell over magpie-core: app state, window and tray plumbing,
//! and `run()`. The commands the frontend invokes live in `commands`.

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
mod preview_window;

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
    /// Shared with the threads that wait for query vectors.
    search_gen: Arc<AtomicU64>,
    embedder: Arc<StdMutex<Option<Embedder>>>,
    model_status: Arc<StdMutex<String>>,
    siglip: Arc<StdMutex<Option<Siglip>>>,
    siglip_status: Arc<StdMutex<String>>,
    /// All embedding vectors, resident; brought up to date after every
    /// embed/sync pass (see `reload_store`). Empty for the first seconds
    /// after launch, while `spawn_store_load` reads it.
    store: Arc<StdMutex<VectorStore>>,
    /// The folders that hold indexed files, for the folders scope (#24);
    /// worked out again only after a file came, went or moved.
    dirs: magpie_core::dir_search::Cache,
    sync_running: Arc<AtomicBool>,
    /// A scan pass runs (see `start_local_index`); embedding is not part of it.
    local_indexing: Arc<AtomicBool>,
    /// The file embed worker runs (see `spawn_file_embed`), and whether it
    /// was asked to go round once more.
    file_embedding: Arc<AtomicBool>,
    file_embed_again: Arc<AtomicBool>,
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

/// One store update at a time: a refresh that ran while the full load read
/// could be overwritten by the load's older read, and the rows it took off
/// `vec_dirty` would not come back.
static STORE_UPDATE: StdMutex<()> = StdMutex::new(());

/// Read the whole vector store in the background, once, at launch. It was
/// read before the window came up: 1.2 s at 137,000 chunks, and it grows
/// with the folders. Until it is in, searches rank by keywords alone.
fn spawn_store_load(db_path: PathBuf, store: Arc<StdMutex<VectorStore>>) {
    std::thread::spawn(move || {
        let _one = STORE_UPDATE.lock().unwrap_or_else(|e| e.into_inner());
        let started = std::time::Instant::now();
        match db::open(&db_path).and_then(|conn| VectorStore::load(&conn)) {
            Ok(fresh) => {
                log::info!(
                    "vector store loaded in {} ms: {} file chunks, {} images",
                    started.elapsed().as_millis(),
                    fresh.file_chunks.len(),
                    fresh.images.len()
                );
                *store.lock().unwrap() = fresh;
            }
            Err(e) => log::warn!("vector store load failed: {e:#}"),
        }
    });
}

/// Bring the resident vector store up to date: the files and images whose
/// vectors changed, and the small kinds (repos, web, clips) reloaded whole.
fn reload_store(db_path: &std::path::Path, store: &Arc<StdMutex<VectorStore>>) {
    refresh_store(db_path, store, true);
}

/// [`reload_store`]; `small` false leaves the small kinds as they are (the
/// file embed worker, after each batch). Each step is read without the
/// store's lock, so a search waits only while it is put in.
fn refresh_store(db_path: &std::path::Path, store: &Arc<StdMutex<VectorStore>>, small: bool) {
    let _one = STORE_UPDATE.lock().unwrap_or_else(|e| e.into_inner());
    let conn = match db::open(db_path) {
        Ok(c) => c,
        Err(e) => return log::warn!("vector store refresh: {e:#}"),
    };
    loop {
        match search::FilesDelta::read(&conn) {
            Ok(Some(delta)) => store.lock().unwrap().apply_files(delta),
            Ok(None) => break,
            Err(e) => {
                log::warn!("vector store refresh: {e:#}");
                break;
            }
        }
    }
    if small {
        match VectorStore::read_small(&conn) {
            Ok(fresh) => store.lock().unwrap().apply_small(fresh),
            Err(e) => log::warn!("vector store refresh: {e:#}"),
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
    let ticket = search_ticket(interrupt, gen);
    take_search_conn_at(db, gen, ticket).await
}

/// A search's place in line, taken when the search starts. A search that
/// waits for something first (its query vectors: up to
/// `threads::QUERY_WAIT` while an embed pass holds a model) must take it
/// before the wait, or an older keystroke whose wait ended later takes the
/// connection after the newer one, interrupts it, and the query on screen
/// shows no files (5 of 10 typed queries in a test, before this).
fn search_ticket(interrupt: &magpie_core::rusqlite::InterruptHandle, gen: &AtomicU64) -> u64 {
    let ticket = gen.fetch_add(1, Ordering::SeqCst) + 1;
    interrupt.interrupt();
    ticket
}

/// The search connection for `ticket` (see [`search_ticket`]), or None once
/// a newer search has a ticket.
async fn take_search_conn_at<'a>(
    db: &'a AsyncMutex<magpie_core::rusqlite::Connection>,
    gen: &AtomicU64,
    ticket: u64,
) -> Option<tokio::sync::MutexGuard<'a, magpie_core::rusqlite::Connection>> {
    if gen.load(Ordering::SeqCst) != ticket {
        return None;
    }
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

/// [`search_ticket`] from the app state.
fn state_search_ticket(state: &AppState) -> u64 {
    search_ticket(&state.search_interrupt, &state.search_gen)
}

/// [`take_search_conn_at`] from the app state.
async fn take_state_search_conn_at(
    state: &AppState,
    ticket: u64,
) -> Option<tokio::sync::MutexGuard<'_, magpie_core::rusqlite::Connection>> {
    take_search_conn_at(&state.search_db, &state.search_gen, ticket).await
}

/// A search's query vectors, and the time each took.
#[derive(Default)]
struct QueryVectors {
    text: Option<Vec<f32>>,
    image: Option<Vec<f32>>,
    text_ms: u128,
    image_ms: u128,
}

/// The query vectors for `words`: the text model's, and the image model's
/// when `image` is set. Blocking: a model an embed pass holds answers
/// between its runs, within `threads::QUERY_WAIT`; past that, or with no
/// model loaded, that vector is None and the search ranks by keywords. Every
/// search gets its vectors here. Once `wanted` is false (a newer keystroke
/// replaced the search) no more vectors are asked for or waited on.
fn query_vectors(
    embedder: &StdMutex<Option<Embedder>>,
    siglip: &StdMutex<Option<Siglip>>,
    words: &str,
    image: bool,
    wanted: &dyn Fn() -> bool,
) -> QueryVectors {
    use magpie_core::threads::{query_vector, Model};
    if words.trim().is_empty() || !wanted() {
        return QueryVectors::default();
    }
    let t0 = std::time::Instant::now();
    let text = query_vector(embedder, Model::Text, words, wanted, |e, q| e.embed_query(q));
    let t1 = std::time::Instant::now();
    let image = (image && wanted())
        .then(|| query_vector(siglip, Model::Image, words, wanted, |s, q| s.embed_query(q)))
        .flatten();
    QueryVectors { text, image, text_ms: (t1 - t0).as_millis(), image_ms: t1.elapsed().as_millis() }
}

/// [`query_vectors`] off the async runtime, for the search holding `ticket`
/// (see [`search_ticket`]): wanted while no newer search has a ticket.
async fn query_vectors_async(
    state: &AppState,
    words: &str,
    image: bool,
    ticket: u64,
) -> Result<QueryVectors, String> {
    let (embedder, siglip, words) = (state.embedder.clone(), state.siglip.clone(), words.to_owned());
    let gen = state.search_gen.clone();
    let wanted = move || gen.load(Ordering::SeqCst) == ticket;
    tokio::task::spawn_blocking(move || query_vectors(&embedder, &siglip, &words, image, &wanted))
        .await
        .map_err(err_str)
}

// ---------- commands ----------

fn unix_now() -> i64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_secs() as i64)
        .unwrap_or(0)
}

/// Tray labels for a UI language ("zh" or anything else = English).
fn tray_labels(lang: &str) -> [&'static str; 4] {
    if lang == "zh" {
        ["显示", "立即同步", "设置…", "退出"]
    } else {
        ["Show", "Sync now", "Settings…", "Quit"]
    }
}

/// `update_version`: non-empty adds a "new version available" item on top.
fn build_tray_menu(
    app: &AppHandle,
    lang: &str,
    update_version: &str,
) -> tauri::Result<Menu<tauri::Wry>> {
    let l = tray_labels(lang);
    let show = MenuItem::with_id(app, "show", l[0], true, None::<&str>)?;
    let sync_item = MenuItem::with_id(app, "sync", l[1], true, None::<&str>)?;
    let settings_item = MenuItem::with_id(app, "settings", l[2], true, None::<&str>)?;
    let quit = MenuItem::with_id(app, "quit", l[3], true, None::<&str>)?;
    // pause / resume semantic search (#8), only while it is switched on
    let state = app.state::<AppState>();
    let pause = if semantic_choice(&state) == magpie_core::semantic::Choice::On {
        let paused = state.models_paused.load(Ordering::SeqCst);
        let (id, label) = match (paused, lang == "zh") {
            (false, true) => ("pause", "暂停语义搜索（释放内存）"),
            (false, false) => ("pause", "Pause semantic search (free memory)"),
            (true, true) => ("resume", "恢复语义搜索"),
            (true, false) => ("resume", "Resume semantic search"),
        };
        Some(MenuItem::with_id(app, id, label, true, None::<&str>)?)
    } else {
        None
    };
    let mut items: Vec<&dyn tauri::menu::IsMenuItem<tauri::Wry>> = vec![&show, &sync_item, &settings_item];
    if let Some(p) = &pause {
        items.push(p);
    }
    items.push(&quit);
    if update_version.is_empty() {
        Menu::with_items(app, &items)
    } else {
        let label = if lang == "zh" {
            format!("有新版本 v{update_version}…")
        } else {
            format!("Update available: v{update_version}…")
        };
        let upd = MenuItem::with_id(app, "update", &label, true, None::<&str>)?;
        items.insert(0, &upd);
        Menu::with_items(app, &items)
    }
}

/// How the palette window's corners are drawn on Windows: "round" when the
/// system rounds them (Windows 11), "square" when it cannot (Windows 10).
/// Unset elsewhere: the panel's own CSS radius applies.
static WINDOW_CORNERS: std::sync::OnceLock<&'static str> = std::sync::OnceLock::new();

/// Rebuild the tray menu in the stored UI language (after a pause, resume or
/// the semantic switch changed which items it offers).
fn refresh_tray(app: &AppHandle) {
    let lang = db::open(&app.state::<AppState>().db_path)
        .ok()
        .and_then(|c| db::meta_get(&c, "ui_lang").ok().flatten())
        .unwrap_or_else(|| "en".into());
    let _ = refresh_tray_menu(app, &lang);
}

/// Retitle the tray menu with the stored language + current badge state.
fn refresh_tray_menu(app: &AppHandle, lang: &str) -> tauri::Result<()> {
    let version = app
        .state::<AppState>()
        .update_badge
        .lock()
        .map(|v| v.clone())
        .unwrap_or_default();
    let menu = build_tray_menu(app, lang, &version)?;
    if let Some(tray) = app.tray_by_id("main") {
        tray.set_menu(Some(menu))?;
    }
    Ok(())
}

/// Where a palette should sit once it has been resized.
///
/// The top-left corner stays pinned: the palette grows and shrinks downwards
/// as results come and go. The clamp is the safety net for a palette dragged
/// against an edge, or one grown past the bottom of the screen. Sizes are the
/// REQUESTED ones, not re-read from the window: macOS applies `set_size`
/// asynchronously, and geometry read straight after it is stale.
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

    /// Typing while an embed pass holds the model: each keystroke waits a
    /// different time for its query vector, so an older one can reach the
    /// connection after a newer one. Its place in line is the moment it
    /// started: it must bail, not interrupt the newer search.
    #[tokio::test(flavor = "multi_thread", worker_threads = 4)]
    async fn a_search_that_waited_longer_keeps_its_place_in_line() {
        use super::{search_ticket, take_search_conn_at};
        let db = Arc::new(AsyncMutex::new(db::open_in_memory().expect("db")));
        let interrupt = Arc::new(db.try_lock().unwrap().get_interrupt_handle());
        let gen = Arc::new(AtomicU64::new(0));

        let older = search_ticket(&interrupt, &gen);
        let newer = search_ticket(&interrupt, &gen);
        // the newer keystroke got its vector first and is running
        let (db2, gen2) = (db.clone(), gen.clone());
        let running = tokio::spawn(async move {
            let conn = take_search_conn_at(&db2, &gen2, newer).await.expect("newest runs");
            tokio::time::sleep(std::time::Duration::from_millis(100)).await;
            conn.query_row("SELECT 7", [], |r| r.get::<_, i64>(0))
        });
        tokio::time::sleep(std::time::Duration::from_millis(30)).await;
        // the older one's vector came later: it neither waits nor interrupts
        let started = std::time::Instant::now();
        assert!(take_search_conn_at(&db, &gen, older).await.is_none(), "the older search bails");
        assert!(started.elapsed() < std::time::Duration::from_millis(50), "without queueing for the lock");
        assert_eq!(running.await.unwrap().expect("the newer search was not interrupted"), 7);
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
mod placement_tests {
    use super::placed_after_resize;

    const HD: Option<((i32, i32), (i32, i32))> = Some(((0, 0), (1366, 768)));

    #[test]
    fn growing_downwards_never_moves_a_centred_palette() {
        // a 720-wide palette centred on 2560: x = 920. More results make it
        // taller, never wider (the preview is its own window, #27)
        let wide = Some(((0, 0), (2560, 1440)));
        assert_eq!(placed_after_resize((920, 316), (720, 620), wide), (920, 316));
        assert_eq!(2560 - (920 + 720), 920, "centred: the same room on both sides");
    }

    #[test]
    fn a_palette_dragged_against_the_right_edge_is_pulled_back() {
        let (x, _) = placed_after_resize((1000, 200), (720, 480), HD);
        assert_eq!(x, 646, "clamped so the right edge lands exactly on 1366");
        assert_eq!(x + 720, 1366);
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
        let (x, y) = placed_after_resize((3300, 200), (720, 480), right);
        assert_eq!((x, y), (3206, 200));
        assert!(x >= 2560 && x + 720 <= 2560 + 1366);
    }

    #[test]
    fn no_monitor_information_leaves_the_window_alone() {
        assert_eq!(placed_after_resize((323, 200), (720, 480), None), (323, 200));
    }

    #[test]
    fn shrinking_keeps_the_top_left_corner() {
        let wide = Some(((0, 0), (2560, 1440)));
        assert_eq!(placed_after_resize((920, 316), (720, 96), wide), (920, 316));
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
/// such as the preview pane (#13), while the window is out of sight. The
/// pane's own window (#27) goes first, so it is never left without the
/// palette.
fn hide_palette(app: &AppHandle) {
    preview_window::hide_preview_window(app);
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

/// The page puts the palette away: after an action (open, copy, paste), or
/// when it lost the focus (hide on click-out). The window only, as the app
/// that took the focus has it already. A hide for the focus goes in the log:
/// a palette that seemed to vanish on its own (#20) is told apart by it.
#[tauri::command]
fn hide_palette_window(app: AppHandle, lost_focus: bool) {
    if lost_focus {
        log::info!("palette hidden: it lost the focus");
    }
    hide_palette(&app);
}

/// The summon a paint is awaited for (#10). On macOS a hidden window is not
/// drawn: the page's timers run, but a frame asked for at the hide comes only
/// with the next summon (measured on a macOS runner: 4.0-4.3 s after 4 s
/// hidden, 64 s after 64 s). What the page changed out of sight (the ★ tab,
/// the preview pane put away) so reached the screen after the window was
/// back, the stale frame first. A summon keeps the window transparent until
/// the page says it has painted ([`palette_painted`], 48-125 ms there) or
/// [`REVEAL_FALLBACK`] passes. 0 = none pending. Windows and Linux are left
/// as they were: nothing waits. The preview pane's window (#27) is hidden
/// and shown the same way and waits the same way, on its own slot.
///
/// Not so on a Mac with a real display (2026-12-14, a MacBook Pro, the
/// installed app and a test build alike): the page gets "palette-shown" in
/// 1-8 ms, but its animation frames do not come while the window is
/// transparent (alpha 0, and 0.02 too), so no paint is ever reported and
/// every summon waits the full fallback. Open, see docs/ACCEPTANCE.md.
static REVEAL_PENDING: [AtomicU64; 2] = [AtomicU64::new(0), AtomicU64::new(0)];
#[cfg(target_os = "macos")]
static REVEAL_SEQ: AtomicU64 = AtomicU64::new(0);
/// When the pending showing began, for the log line that says how long the
/// paint took (a slow or missing one is what a stale frame would come from).
static REVEAL_SINCE: [StdMutex<Option<std::time::Instant>>; 2] = [StdMutex::new(None), StdMutex::new(None)];
/// The longest a summon stays transparent when no paint is reported: past
/// the slowest answer measured, short enough that a page that never answers
/// (still loading at launch) costs a fifth of a second.
#[cfg(target_os = "macos")]
const REVEAL_FALLBACK: std::time::Duration = std::time::Duration::from_millis(200);

/// A window that waits to be painted before it is seen.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Pane {
    Palette,
    Preview,
}

impl Pane {
    const ALL: [Pane; 2] = [Pane::Palette, Pane::Preview];

    fn slot(self) -> usize {
        self as usize
    }

    #[cfg_attr(not(target_os = "macos"), allow(dead_code))]
    fn label(self) -> &'static str {
        match self {
            Pane::Palette => "main",
            Pane::Preview => preview_window::PREVIEW_LABEL,
        }
    }
}

fn reveal_elapsed_ms(pane: Pane) -> u128 {
    REVEAL_SINCE[pane.slot()]
        .lock()
        .ok()
        .and_then(|g| *g)
        .map(|t| t.elapsed().as_millis())
        .unwrap_or(0)
}

/// Set a window's opacity (0 to 1); see [`REVEAL_PENDING`].
#[cfg(target_os = "macos")]
fn set_window_alpha(app: &AppHandle, pane: Pane, alpha: f64) {
    use objc2_app_kit::NSWindow;
    let Some(w) = app.get_webview_window(pane.label()) else { return };
    let w2 = w.clone();
    let _ = w.run_on_main_thread(move || {
        let Ok(ptr) = w2.ns_window() else { return };
        // SAFETY: the live NSWindow tao owns for this window, on the main thread
        let ns: &NSWindow = unsafe { &*(ptr as *const NSWindow) };
        ns.setAlphaValue(alpha);
    });
}

/// End the wait numbered `seq`, if it is still pending. Returns the window
/// it was for.
fn reveal(app: &AppHandle, seq: u64) -> Option<Pane> {
    if seq == 0 {
        return None;
    }
    let pane = Pane::ALL.into_iter().find(|p| {
        REVEAL_PENDING[p.slot()]
            .compare_exchange(seq, 0, Ordering::SeqCst, Ordering::SeqCst)
            .is_ok()
    })?;
    #[cfg(target_os = "macos")]
    set_window_alpha(app, pane, 1.0);
    #[cfg(not(target_os = "macos"))]
    let _ = app;
    Some(pane)
}

/// A page has painted what showing `seq` shows: the window can be seen.
#[tauri::command]
fn palette_painted(app: AppHandle, seq: u64) {
    match reveal(&app, seq) {
        Some(Pane::Palette) => log::info!("palette painted {} ms after the summon", reveal_elapsed_ms(Pane::Palette)),
        Some(Pane::Preview) => log::info!("preview painted {} ms after it was opened", reveal_elapsed_ms(Pane::Preview)),
        None => {}
    }
}

/// Start the wait for a paint before `pane`'s window is shown (macOS only,
/// see [`REVEAL_PENDING`]). Returns the wait's number, sent with
/// "palette-shown" or "preview-shown" so the page can answer for it; 0 when
/// nothing waits. Numbers are unique across both windows.
pub(crate) fn begin_reveal(app: &AppHandle, pane: Pane) -> u64 {
    #[cfg(target_os = "macos")]
    {
        let seq = REVEAL_SEQ.fetch_add(1, Ordering::SeqCst) + 1;
        REVEAL_PENDING[pane.slot()].store(seq, Ordering::SeqCst);
        if let Ok(mut g) = REVEAL_SINCE[pane.slot()].lock() {
            *g = Some(std::time::Instant::now());
        }
        set_window_alpha(app, pane, 0.0);
        let app = app.clone();
        std::thread::spawn(move || {
            std::thread::sleep(REVEAL_FALLBACK);
            match reveal(&app, seq) {
                Some(Pane::Palette) => log::warn!(
                    "no paint reported {} ms after the summon; palette shown anyway",
                    reveal_elapsed_ms(Pane::Palette)
                ),
                Some(Pane::Preview) => log::warn!(
                    "no paint reported {} ms after the preview was opened; shown anyway",
                    reveal_elapsed_ms(Pane::Preview)
                ),
                None => {}
            }
        });
        seq
    }
    #[cfg(not(target_os = "macos"))]
    {
        let _ = (app, pane);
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
        // The palette itself is centred (#27): the preview pane is a window
        // of its own beside it, so nothing has to be reserved for it, except
        // on a screen too narrow for both (see palette_origin). Sized from
        // the palette's known width, not read back from the window, which
        // can be a resize behind on macOS.
        if let Some(monitor) = monitor {
            let (mp, ms) = (monitor.position(), monitor.size());
            let scale = monitor.scale_factor();
            let area = preview_window::Rect { x: mp.x, y: mp.y, w: ms.width as i32, h: ms.height as i32 };
            let palette_w = (preview_window::PALETTE_WIDTH * scale).round() as i32;
            let (x, y) = preview_window::palette_origin(area, palette_w, scale);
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
        let seq = if w.is_visible().unwrap_or(false) {
            0
        } else {
            // a pane left out by a hide magpie did not make (the OS, another
            // tool) does not come back with the palette
            preview_window::hide_preview_window(app);
            begin_reveal(app, Pane::Palette)
        };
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
    if req.preview {
        parts.push("--preview".into());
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
            // read in the background once the state exists (spawn_store_load)
            let store = Arc::new(StdMutex::new(VectorStore::empty()));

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
                search_gen: Arc::new(AtomicU64::new(0)),
                store: store.clone(),
                dirs: Default::default(),
                embedder: Arc::new(StdMutex::new(None)),
                model_status: Arc::new(StdMutex::new("loading".into())),
                siglip: Arc::new(StdMutex::new(None)),
                siglip_status: Arc::new(StdMutex::new("loading".into())),
                sync_running: Arc::new(AtomicBool::new(false)),
                local_indexing: Arc::new(AtomicBool::new(false)),
                file_embedding: Arc::new(AtomicBool::new(false)),
                file_embed_again: Arc::new(AtomicBool::new(false)),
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
            spawn_store_load(app.state::<AppState>().db_path.clone(), store);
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
            spawn_launch_sync(app.handle().clone());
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
        .on_window_event(|window, event| match event {
            tauri::WindowEvent::CloseRequested { api, .. } => {
                // kept for the session: closing either window only hides it
                if window.label() == preview_window::PREVIEW_LABEL {
                    preview_window::hide_preview_window(window.app_handle());
                } else {
                    dismiss_palette(window.app_handle());
                }
                api.prevent_close();
            }
            // the preview pane follows the palette: a drag, a longer list,
            // another display's scale (#27)
            tauri::WindowEvent::Moved(_)
            | tauri::WindowEvent::Resized(_)
            | tauri::WindowEvent::ScaleFactorChanged { .. }
                if window.label() == "main" =>
            {
                preview_window::follow_palette(window.app_handle());
            }
            // the pane itself moved onto a display of another scale, and the
            // system resized it to match: put it back to the size it should be
            tauri::WindowEvent::ScaleFactorChanged { .. } if window.label() == preview_window::PREVIEW_LABEL => {
                preview_window::follow_palette(window.app_handle());
            }
            _ => {}
        })
        .invoke_handler(commands::invoke_handler())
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
