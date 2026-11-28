//! Installed apps, their icons, user scripts, system commands and processes.

use crate::*;

/// The scripts folder: the one picked in settings, else `scripts` next to
/// the index.
pub(crate) fn scripts_dir(conn: &magpie_core::rusqlite::Connection, db_path: &Path) -> PathBuf {
    db::meta_get(conn, magpie_core::scripts::META_KEY)
        .ok()
        .flatten()
        .filter(|s| !s.trim().is_empty())
        .map(PathBuf::from)
        .unwrap_or_else(|| db_path.parent().unwrap_or(Path::new(".")).join("scripts"))
}

pub(crate) async fn current_scripts_dir(state: &AppState) -> PathBuf {
    let conn = state.db.lock().await;
    scripts_dir(&conn, &state.db_path)
}

#[tauri::command]
pub(crate) async fn search_scripts(state: State<'_, AppState>, query: String) -> Result<Vec<magpie_core::scripts::Match>, String> {
    let dir = current_scripts_dir(&state).await;
    tokio::task::spawn_blocking(move || magpie_core::scripts::matches(&magpie_core::scripts::list(&dir), &query))
        .await
        .map_err(err_str)
}

/// Run one script from the folder with these arguments. Only a script the
/// folder lists runs: the path is looked up there, never taken as given.
#[tauri::command]
pub(crate) async fn run_script(
    state: State<'_, AppState>,
    path: String,
    given: Vec<String>,
) -> Result<magpie_core::scripts::Output, String> {
    let dir = current_scripts_dir(&state).await;
    tokio::task::spawn_blocking(move || {
        let script = magpie_core::scripts::list(&dir)
            .into_iter()
            .find(|s| s.path == path)
            .ok_or("that script is not in the scripts folder")?;
        magpie_core::scripts::run(&script, &given, magpie_core::scripts::RUN_TIMEOUT).map_err(err_str)
    })
    .await
    .map_err(err_str)?
}

#[derive(serde::Serialize)]
pub(crate) struct ScriptsFolder {
    pub(crate) dir: String,
    /// the folder picked in settings, not the default one
    pub(crate) custom: bool,
    pub(crate) count: usize,
}

#[tauri::command]
pub(crate) async fn scripts_folder(state: State<'_, AppState>) -> Result<ScriptsFolder, String> {
    let (dir, custom) = {
        let conn = state.db.lock().await;
        let custom = db::meta_get(&conn, magpie_core::scripts::META_KEY).map_err(err_str)?.is_some_and(|s| !s.trim().is_empty());
        (scripts_dir(&conn, &state.db_path), custom)
    };
    let d = dir.clone();
    let count = tokio::task::spawn_blocking(move || magpie_core::scripts::list(&d).len()).await.map_err(err_str)?;
    Ok(ScriptsFolder { dir: dir.to_string_lossy().into_owned(), custom, count })
}

/// Show the scripts folder; the default one is made on first use, with an
/// example script in it.
#[tauri::command]
pub(crate) async fn open_scripts_folder(state: State<'_, AppState>) -> Result<(), String> {
    let dir = current_scripts_dir(&state).await;
    if !dir.exists() {
        std::fs::create_dir_all(&dir).map_err(err_str)?;
        let (name, body) = magpie_core::scripts::example();
        std::fs::write(dir.join(name), body).map_err(err_str)?;
    }
    if open_dry_run() {
        return Ok(());
    }
    open_default(&dir, "the scripts folder")
}

/// Pick another scripts folder (it must exist), or None for the default.
#[tauri::command]
pub(crate) async fn set_scripts_folder(state: State<'_, AppState>, dir: Option<String>) -> Result<(), String> {
    let conn = state.db.lock().await;
    match dir.filter(|d| !d.trim().is_empty()) {
        Some(d) => {
            if !Path::new(&d).is_dir() {
                return Err("not a folder".into());
            }
            db::meta_set(&conn, magpie_core::scripts::META_KEY, &d).map_err(err_str)
        }
        None => {
            conn.execute("DELETE FROM meta WHERE key = ?1", [magpie_core::scripts::META_KEY]).map_err(err_str)?;
            Ok(())
        }
    }
}

// ---------- workspaces (workspace.rs) ----------

// async: off the main thread. It runs on every keystroke, and on macOS the
// main thread also carries window work and WKWebView's key events; queued
// behind that, a search waited seconds in 0.3.0
#[tauri::command(async)]
pub(crate) fn search_apps(
    state: State<'_, AppState>,
    query: String,
    limit: Option<usize>,
    pinyin: Option<bool>,
) -> Result<Vec<magpie_core::apps::AppEntry>, String> {
    let started = std::time::Instant::now();
    // matched under the lock, which is released before the database is
    // opened: an app rescan must not wait on it
    let mut hits = {
        let apps = state.apps.lock().unwrap();
        // six: issue #4 had four apps starting with "mac" fill a cap of four
        magpie_core::apps::match_apps(&apps, &query, limit.unwrap_or(6), pinyin.unwrap_or(true))
    };
    // frecency: the app you launch daily wins ties within its match tier
    // (cap 0.08 < the 0.1 tier gaps, so exact matches stay on top)
    if let Ok(conn) = db::open(&state.db_path) {
        if let Ok(f) = magpie_core::frecency::factors(&conn, "app", unix_now()) {
            magpie_core::frecency::boost(
                &mut hits,
                &f,
                0.08,
                |h| h.target.clone(),
                |h| h.score,
                |h, s| h.score = s,
            );
        }
    }
    let ms = started.elapsed().as_millis();
    if ms > 50 {
        log::info!("slow app search: {ms} ms");
    }
    Ok(hits)
}

/// Every app icon the backend holds (target → data URL, or null for an app
/// known to have none). The palette takes them all at once, at start and
/// after `app-icons-changed`, so an app row paints with its icon in its
/// first frame; sending them with each search instead cost ~33 KB per
/// keystroke against ~1 KB without.
#[tauri::command]
pub(crate) fn cached_app_icons(state: State<'_, AppState>) -> std::collections::HashMap<String, Option<String>> {
    state.app_icons.lock().unwrap().clone()
}

#[tauri::command]
pub(crate) fn launch_app(app: AppHandle, target: String) -> Result<(), String> {
    // moved or uninstalled since the last scan (issue #4: an app moved into
    // a folder still listed and would not open): rescan now and say so
    if !magpie_core::apps::target_exists(&target) {
        spawn_app_scan(app);
        return Err("this app has moved or been removed; the app list is refreshed now".into());
    }
    start_app(&target, "an app result")?;
    hide_palette(&app);
    Ok(())
}

// ---------- system commands, processes, row actions ----------

/// System commands matching the query (lock, sleep, restart, …).
#[tauri::command(async)]
pub(crate) fn search_commands(query: String) -> Vec<magpie_core::syscmd::CommandHit> {
    magpie_core::syscmd::match_commands(&query)
}

/// Run a system command. A destructive one (restart, shut down, empty the
/// trash) must come with `confirmed`, which the palette sets only after a
/// second Enter; the check lives here too, so no caller can skip it.
#[tauri::command(async)]
pub(crate) fn run_system_command(app: AppHandle, id: String, confirmed: bool) -> Result<String, String> {
    let destructive = magpie_core::syscmd::is_destructive(&id).ok_or_else(|| format!("unknown command {id:?}"))?;
    if destructive && !confirmed {
        return Err("confirm first".into());
    }
    // out of the way before the screen locks or the machine sleeps
    hide_palette(&app);
    log::info!("system command: {id}");
    magpie_core::syscmd::run(&id).map_err(err_str)
}

/// Running processes whose name contains the query, for `kill <name>`.
#[tauri::command]
pub(crate) async fn list_processes(query: String) -> Result<Vec<magpie_core::procs::ProcHit>, String> {
    tokio::task::spawn_blocking(move || magpie_core::procs::find(&query, 20))
        .await
        .map_err(err_str)
}

/// End a process the palette listed; refused if the PID now belongs to
/// another program, or to magpie or the system.
#[tauri::command]
pub(crate) async fn end_process(pid: u32, name: String) -> Result<(), String> {
    log::info!("ending process {pid} ({name})");
    tokio::task::spawn_blocking(move || magpie_core::procs::end(pid, &name))
        .await
        .map_err(err_str)?
        .map_err(err_str)
}

/// Is `target` an app the scan found? Row actions on apps take only those.
pub(crate) fn known_app(state: &AppState, target: &str) -> bool {
    state.apps.lock().unwrap().iter().any(|a| a.target == target)
}

/// Show an app's bundle or shortcut in Finder / Explorer.
#[tauri::command(async)]
pub(crate) fn reveal_app(state: State<'_, AppState>, target: String) -> Result<(), String> {
    if !known_app(&state, &target) {
        return Err("not an installed app".into());
    }
    if magpie_core::apps::is_store_app(&target) {
        return Err("a Store app has no folder to show".into());
    }
    tauri_plugin_opener::reveal_item_in_dir(&target).map_err(err_str)
}

/// Windows: start an app elevated (the UAC prompt appears). Elsewhere there
/// is no such thing for a GUI app.
#[tauri::command(async)]
pub(crate) fn run_app_as_admin(app: AppHandle, state: State<'_, AppState>, target: String) -> Result<(), String> {
    if !known_app(&state, &target) {
        return Err("not an installed app".into());
    }
    if magpie_core::apps::is_store_app(&target) {
        return Err("a Store app does not run as administrator".into());
    }
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        // single quotes are doubled for PowerShell's literal string
        let literal = target.replace('\'', "''");
        std::process::Command::new("powershell")
            .args(["-NoProfile", "-Command", &format!("Start-Process -Verb RunAs -FilePath '{literal}'")])
            .creation_flags(0x0800_0000) // CREATE_NO_WINDOW
            .spawn()
            .map_err(err_str)?;
        hide_palette(&app);
        Ok(())
    }
    #[cfg(not(windows))]
    {
        let _ = app;
        Err("running as administrator is a Windows feature".into())
    }
}

/// Unix seconds of the last app scan, so a summon rescans at most once a
/// minute.
pub(crate) static LAST_APP_SCAN: AtomicU64 = AtomicU64::new(0);

/// Rescan apps when the palette comes up, if the last scan is over a minute
/// old: an app installed or moved a moment ago is then found on the next
/// summon, not at the next half-hourly refresh. Costs nothing visible: the
/// scan runs on its own thread and only changed icons are read.
pub(crate) fn rescan_apps_if_stale(app: &AppHandle) {
    let now = unix_now().max(0) as u64;
    if now.saturating_sub(LAST_APP_SCAN.load(Ordering::SeqCst)) >= 60 {
        spawn_app_scan(app.clone());
    }
}

/// Re-enumerate installed apps (e.g. after installing something new).
pub(crate) fn spawn_app_scan(app: AppHandle) {
    LAST_APP_SCAN.store(unix_now().max(0) as u64, Ordering::SeqCst);
    let state = app.state::<AppState>();
    let apps = state.apps.clone();
    let db_path = state.db_path.clone();
    std::thread::spawn(move || {
        let conn = db::open(&db_path).ok();
        let extra = conn
            .as_ref()
            .and_then(|c| db::meta_get(c, "app_folders").ok().flatten())
            .map(|t| magpie_core::apps::parse_app_folders(&t))
            .unwrap_or_default();
        let mut list = magpie_core::apps::list_apps_with(&extra);
        // user alias rules ("proxy = clash") ride on top of the built-ins;
        // applied before localizing, since rules name apps as installed
        let mut ui_lang = String::from("en");
        if let Some(conn) = conn {
            if let Ok(Some(text)) = db::meta_get(&conn, "app_aliases") {
                let rules = magpie_core::apps::parse_alias_rules(&text);
                magpie_core::apps::apply_user_aliases(&mut list, &rules);
            }
            if let Ok(Some(lang)) = db::meta_get(&conn, "ui_lang") {
                ui_lang = lang;
            }
        }
        magpie_core::apps::localize(&mut list, &ui_lang);
        *apps.lock().unwrap() = list;
        tauri::async_runtime::spawn(prefetch_app_icons(app));
    });
}

/// Add or remove a folder whose programs join the app list (issue #6: apps
/// kept on an external drive). Returns the list as stored. A folder that is
/// not there now (an unplugged drive) can still be removed.
#[tauri::command(async)]
pub(crate) fn set_app_folder(app: AppHandle, state: State<'_, AppState>, path: String, add: bool) -> Result<Vec<String>, String> {
    let conn = db::open(&state.db_path).map_err(err_str)?;
    let mut list: Vec<String> = db::meta_get(&conn, "app_folders")
        .map_err(err_str)?
        .map(|t| magpie_core::apps::parse_app_folders(&t))
        .unwrap_or_default()
        .into_iter()
        .map(|p| p.to_string_lossy().into_owned())
        .collect();
    let path = path.trim().to_string();
    if add {
        let p = std::path::Path::new(&path);
        if !p.is_absolute() || !p.is_dir() {
            return Err("pick a folder".into());
        }
        if !list.iter().any(|x| x == &path) {
            list.push(path);
        }
    } else {
        list.retain(|x| x != &path);
    }
    db::meta_set(&conn, "app_folders", &list.join("\n")).map_err(err_str)?;
    drop(conn);
    spawn_app_scan(app);
    Ok(list)
}

/// Persist the "alias = app name" rule text and re-attach aliases in place.
#[tauri::command]
pub(crate) fn set_app_aliases(app: AppHandle, state: State<'_, AppState>, text: String) -> Result<(), String> {
    let conn = db::open(&state.db_path).map_err(err_str)?;
    db::meta_set(&conn, "app_aliases", &text).map_err(err_str)?;
    drop(conn);
    spawn_app_scan(app);
    Ok(())
}

// ---------- video shot indexing ----------

/// How often the installed-app list and its icons are refreshed while the
/// app runs (it is always refreshed at launch).
pub(crate) const APP_RESCAN: std::time::Duration = std::time::Duration::from_secs(30 * 60);

/// [`APP_RESCAN`], or `MAGPIE_APP_RESCAN_SECS` when set: a test hook, so a
/// check of the refresh does not have to wait half an hour.
pub(crate) fn app_rescan_every() -> std::time::Duration {
    std::env::var("MAGPIE_APP_RESCAN_SECS")
        .ok()
        .and_then(|s| s.parse().ok())
        .filter(|&s: &u64| s > 0)
        .map(std::time::Duration::from_secs)
        .unwrap_or(APP_RESCAN)
}

/// Rendered edge of an app icon. The row shows it at 26 CSS px; 64 keeps it
/// sharp on a 2x display.
pub(crate) const APP_ICON_PX: u32 = 64;

/// The icon for an app from the installed-app list, as a data URL, or None.
/// Only targets the app scan found are served, so the webview cannot use
/// this to probe arbitrary paths. Cached per target for the session.
#[tauri::command]
pub(crate) async fn app_icon(
    app: AppHandle,
    state: State<'_, AppState>,
    target: String,
) -> Result<Option<String>, String> {
    if let Some(hit) = state.app_icons.lock().unwrap().get(&target) {
        return Ok(hit.clone());
    }
    let known = state.apps.lock().unwrap().iter().any(|a| a.target == target);
    if !known {
        return Ok(None);
    }
    let (url, _) = read_and_remember_icon(&app, target.clone()).await;
    state.app_icons.lock().unwrap().insert(target, url.clone());
    Ok(url)
}

/// The icon of an installed browser, by the name web hits carry ("chrome",
/// "librewolf"): that browser's app icon, from the same cache as app rows.
/// None when no installed app matches the name.
#[tauri::command]
pub(crate) async fn browser_icon(
    app: AppHandle,
    state: State<'_, AppState>,
    browser: String,
) -> Result<Option<String>, String> {
    let target = {
        let apps = state.apps.lock().unwrap();
        magpie_core::apps::app_named(&apps, &browser).map(|a| a.target.clone())
    };
    match target {
        Some(target) => app_icon(app, state, target).await,
        None => Ok(None),
    }
}

/// After a search shows apps: re-read the icons of those that changed since
/// their icon was cached (an update installed a new one), in the
/// background. Returns at once; a stat per app when nothing changed. The
/// palette hears `app-icons-changed` if any icon was replaced.
#[tauri::command]
pub(crate) fn refresh_app_icons(app: AppHandle, targets: Vec<String>) {
    tauri::async_runtime::spawn(async move {
        let state = app.state::<AppState>();
        let mut replaced = 0usize;
        for target in targets.into_iter().take(12) {
            if !known_app(&state, &target) {
                continue;
            }
            let t = target.clone();
            let stamp = tokio::task::spawn_blocking(move || magpie_core::apps::icon_stamp(&t))
                .await
                .unwrap_or(0);
            {
                // unknown (never read yet: the row asks for it itself) or
                // unchanged. A change is claimed here, under the lock, so the
                // next keystroke's refresh does not read the same icon again.
                let mut stamps = state.icon_stamps.lock().unwrap();
                match stamps.get(&target) {
                    Some(&cached) if cached != stamp && stamp != 0 => {
                        stamps.insert(target.clone(), stamp);
                    }
                    _ => continue,
                }
            }
            let (url, _) = read_and_remember_icon(&app, target.clone()).await;
            state.app_icons.lock().unwrap().insert(target, url);
            replaced += 1;
        }
        if replaced > 0 {
            log::info!("app icons: {replaced} refreshed after a search");
            let _ = app.emit("app-icons-changed", ());
        }
    });
}

/// Read one icon from the OS and keep it in the database with the app's
/// stamp, so the next launch finds it there. Returns the data URL and
/// whether the OS had an icon.
pub(crate) async fn read_and_remember_icon(app: &AppHandle, target: String) -> (Option<String>, bool) {
    let stamp = magpie_core::apps::icon_stamp(&target);
    let icon = read_app_icon(target.clone()).await;
    let url = icon.as_ref().map(|i| icon_data_url(i.clone()));
    let found = icon.is_some();
    app.state::<AppState>().icon_stamps.lock().unwrap().insert(target.clone(), stamp);
    let db_path = app.state::<AppState>().db_path.clone();
    let _ = tokio::task::spawn_blocking(move || -> Result<()> {
        let conn = db::open(&db_path)?;
        magpie_core::apps::store_icon(&conn, &target, stamp, icon.as_ref())
    })
    .await;
    (url, found)
}

pub(crate) fn icon_data_url(i: magpie_core::apps::Icon) -> String {
    use base64::Engine;
    format!("data:{};base64,{}", i.mime, base64::engine::general_purpose::STANDARD.encode(i.bytes))
}

/// Fill the icon cache right after the app scan. Icons remembered in the
/// database from an earlier launch are used as long as the app's stamp has
/// not moved, so after the first launch this reads only new or updated
/// apps. Reading is what costs: 10 to 60 ms an icon on Windows, 50 ms to a
/// second on macOS (measured on a CI Mac), which on the first launch of
/// 0.3.0 kept a Mac busy for a minute or more. Icons of apps that are gone
/// are forgotten. The short pause between reads keeps this in the
/// background.
pub(crate) async fn prefetch_app_icons(app: AppHandle) {
    static RUNNING: AtomicBool = AtomicBool::new(false);
    if RUNNING.swap(true, Ordering::SeqCst) {
        return; // an alias change rescanned apps while a prefetch still runs
    }
    let state = app.state::<AppState>();
    let targets: Vec<String> = state.apps.lock().unwrap().iter().map(|a| a.target.clone()).collect();
    let started = std::time::Instant::now();
    let db_path = state.db_path.clone();
    let listed = targets.clone();
    // stamps and remembered icons in one blocking pass: a stat per app
    let remembered = tokio::task::spawn_blocking(move || -> Result<(Vec<i64>, _, usize)> {
        let conn = db::open(&db_path)?;
        let stamps = listed.iter().map(|t| magpie_core::apps::icon_stamp(t)).collect();
        let cached = magpie_core::apps::cached_icons(&conn)?;
        let installed = listed.iter().cloned().collect();
        let pruned = magpie_core::apps::prune_icons(&conn, &installed)?;
        Ok((stamps, cached, pruned))
    })
    .await;
    let (stamps, mut cached, pruned) = match remembered {
        Ok(Ok(v)) => v,
        _ => (vec![0; targets.len()], Default::default(), 0),
    };
    let mut from_cache = 0usize;
    let mut stale = Vec::new();
    {
        let mut mem = state.app_icons.lock().unwrap();
        let mut known_stamps = state.icon_stamps.lock().unwrap();
        for (target, stamp) in targets.into_iter().zip(stamps) {
            match cached.remove(&target) {
                Some((s, icon)) if s == stamp && stamp != 0 => {
                    known_stamps.insert(target.clone(), stamp);
                    mem.insert(target, icon.map(icon_data_url));
                    from_cache += 1;
                }
                _ => stale.push(target),
            }
        }
    }
    let mut read = 0usize;
    for target in stale {
        if state.app_icons.lock().unwrap().contains_key(&target) {
            continue; // fetched on demand meanwhile
        }
        let (url, _) = read_and_remember_icon(&app, target.clone()).await;
        state.app_icons.lock().unwrap().insert(target, url);
        read += 1;
        tokio::time::sleep(std::time::Duration::from_millis(25)).await;
    }
    // the launch pass and any pass that changed something are worth a line;
    // a quiet half-hourly refresh is not
    static LOGGED_ONCE: AtomicBool = AtomicBool::new(false);
    let changed = read > 0 || pruned > 0;
    // swap before the test, never inside it: short-circuited behind
    // `changed`, the flag stayed unset and the first quiet pass logged
    let first = !LOGGED_ONCE.swap(true, Ordering::SeqCst);
    let level = if changed || first {
        log::Level::Info
    } else {
        log::Level::Debug
    };
    log::log!(
        level,
        "app icons: {from_cache} remembered, {read} read, {pruned} forgotten, in {} ms",
        started.elapsed().as_millis()
    );
    if changed {
        // the palette keeps its own copy of each icon; drop it
        let _ = app.emit("app-icons-changed", ());
    }
    RUNNING.store(false, Ordering::SeqCst);
}

/// Read one icon on the blocking pool, on every platform. 0.3.0 read macOS
/// icons on the main thread to be safe with AppKit; that thread also runs
/// window work and WKWebView's key events, and a Mac's first launch spent a
/// minute or more there reading icons while searches waited seconds. The
/// reads are safe off it: CI runs them on background threads under Apple's
/// Main Thread Checker with crash-on-report, clean, while a control call
/// (an NSView made off the main thread) is caught.
pub(crate) async fn read_app_icon(target: String) -> Option<magpie_core::apps::Icon> {
    tokio::task::spawn_blocking(move || magpie_core::apps::icon(&target, APP_ICON_PX))
        .await
        .ok()
        .flatten()
}

// ---------- clipboard history ----------

/// `port 3000` / `kill :3000`: the processes listening on that port.
#[tauri::command]
pub(crate) async fn list_port_processes(port: u16) -> Result<Vec<magpie_core::procs::ProcHit>, String> {
    tokio::task::spawn_blocking(move || magpie_core::procs::on_port(port))
        .await
        .map_err(err_str)?
        .map_err(err_str)
}

/// `top` / `内存` (by memory) and `cpu` (by CPU, sampled over a moment):
/// the heaviest processes, each with the total of its name.
#[tauri::command(async)]
pub(crate) fn top_processes(by: String) -> Vec<magpie_core::procs::ProcHit> {
    use magpie_core::procs::TopBy;
    magpie_core::procs::top(if by == "cpu" { TopBy::Cpu } else { TopBy::Memory }, 15)
}

