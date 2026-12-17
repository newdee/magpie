//! Actions on a result: open, edit, reveal, trash, terminals and editors, the calculator, timers.

use crate::*;

/// Extensions never opened from a row action: they would run a program
/// rather than show a document.
pub(crate) const RUNNABLE_EXTS: &[&str] = &[
    "exe", "com", "bat", "cmd", "msi", "ps1", "vbs", "vbe", "js", "jse", "wsf", "scr", "lnk", "reg",
    "app", "command", "sh", "run", "appimage", "desktop",
];

/// What the index knows about a web address, for the preview of a bookmark
/// or history row (#13): read from the browsers' mirrored data, never from
/// the web.
#[tauri::command]
pub(crate) async fn web_details(state: State<'_, AppState>, url: String) -> Result<magpie_core::webinfo::WebInfo, String> {
    let conn = state.db.lock().await;
    magpie_core::webinfo::of(&conn, &url).map_err(err_str)
}

/// Where a file was downloaded from, for the preview (see origin.rs). Only
/// paths inside indexed folders or Downloads; the address is never logged.
#[tauri::command]
pub(crate) async fn file_origin(
    state: State<'_, AppState>,
    path: String,
) -> Result<Option<magpie_core::origin::Origin>, String> {
    let allowed = {
        let conn = state.db.lock().await;
        files::path_is_allowed(&conn, &path).map_err(err_str)?
    };
    if !allowed {
        return Err("path is outside indexed folders".into());
    }
    Ok(magpie_core::origin::of(std::path::Path::new(&path)))
}

/// Open an indexed file with its default app (the row's Enter reveals it in
/// the folder instead). Only paths inside indexed folders, never programs.
#[tauri::command]
pub(crate) async fn open_path_default(state: State<'_, AppState>, path: String) -> Result<(), String> {
    let allowed = {
        let conn = state.db.lock().await;
        files::path_is_allowed(&conn, &path).map_err(err_str)?
    };
    if !allowed {
        return Err("path is outside indexed folders".into());
    }
    let ext = Path::new(&path).extension().and_then(|e| e.to_str()).unwrap_or("").to_lowercase();
    if RUNNABLE_EXTS.contains(&ext.as_str()) {
        return Err("programs are not opened from here; use Enter to show it in its folder".into());
    }
    open_default(Path::new(&path), "a file result")
}

/// Inline calculator / unit conversion / text transforms for the query box.
/// None = the query is neither (the frontend shows plain search results).
// async: runs on every keystroke, keep it off the main thread
#[tauri::command(async)]
pub(crate) fn calc_query(query: String) -> Option<serde_json::Value> {
    if let Some(r) = magpie_core::calc::eval(&query) {
        return Some(json!({ "value": r.value, "alt": r.alt }));
    }
    magpie_core::transform::transform(&query).map(|t| {
        json!({ "value": t.value, "alt": t.label, "swatch": t.swatch, "error": t.error, "image": t.image, "timer": t.timer, "action": t.action, "badge": t.badge })
    })
}

pub(crate) fn capitalize(s: &str) -> String {
    let mut c = s.chars();
    c.next().map(|f| f.to_uppercase().collect::<String>() + c.as_str()).unwrap_or_default()
}

/// Editors the action menu offers "Open in …" for, as their apps are named.
pub(crate) const EDITORS: &[&str] = &["Visual Studio Code", "Cursor", "Trae", "Zed", "Sublime Text", "VSCodium", "Windsurf"];

/// The editors from [`EDITORS`] that are installed: (name, app target).
#[tauri::command]
pub(crate) fn installed_editors(state: State<'_, AppState>) -> Vec<serde_json::Value> {
    let apps = state.apps.lock().unwrap();
    EDITORS
        .iter()
        .filter_map(|name| magpie_core::apps::app_named(&apps, name))
        .map(|a| json!({ "name": a.name, "target": a.target }))
        .collect()
}

/// Enter on a top row that carries an action (a typed path, the volume).
/// The action is parsed and checked again here, whatever the page sent: a
/// path is opened only if it exists, and a file is shown in its folder,
/// never run.
#[tauri::command(async)]
pub(crate) fn run_action(app: AppHandle, action: String) -> Result<String, String> {
    if let Some(p) = action.strip_prefix("open:") {
        let path = std::path::Path::new(p);
        let meta = std::fs::metadata(path).map_err(|_| "that path is not there any more".to_string())?;
        if open_dry_run() {
            return Ok(format!("dry run: {} {p}", if meta.is_dir() { "open folder" } else { "show file" }));
        }
        if meta.is_dir() {
            open_default(path, "a typed folder")?;
        } else {
            tauri_plugin_opener::reveal_item_in_dir(path).map_err(err_str)?;
        }
        hide_palette(&app);
        return Ok(format!("opened {p}"));
    }
    if let Some(n) = action.strip_prefix("volume:") {
        let level: u8 = n.parse().map_err(|_| format!("not a volume: {n}"))?;
        if level > 100 {
            return Err(format!("not a volume: {n}"));
        }
        return magpie_core::volume::set_level(level).map_err(err_str);
    }
    if let Some(m) = action.strip_prefix("mute:") {
        let muted = match m {
            "true" => true,
            "false" => false,
            _ => return Err(format!("not a mute state: {m}")),
        };
        return magpie_core::volume::set_muted(muted).map_err(err_str);
    }
    Err(format!("unknown action {action:?}"))
}

/// Tests set `MAGPIE_OPEN_DRYRUN`: the openers below report what they would
/// run or remove, and nothing appears on screen or moves to the trash.
pub(crate) fn open_dry_run() -> bool {
    std::env::var_os("MAGPIE_OPEN_DRYRUN").is_some()
}

pub(crate) async fn require_indexed(state: &AppState, path: &str) -> Result<(), String> {
    let allowed = {
        let conn = state.db.lock().await;
        files::path_is_allowed(&conn, path).map_err(err_str)?
    };
    if allowed {
        Ok(())
    } else {
        Err("path is outside indexed folders".into())
    }
}

pub(crate) fn run_launch(app: &AppHandle, l: magpie_core::launch::Launch) -> Result<String, String> {
    if open_dry_run() {
        return Ok(format!("dry run: {l}"));
    }
    let r = magpie_core::launch::run(&l).map_err(err_str);
    log_handoff("file in another program", "a file action", &r);
    r?;
    hide_palette(app);
    Ok(String::new())
}

/// A terminal in the folder of an indexed file (or in the folder itself).
#[tauri::command]
pub(crate) async fn open_in_terminal(app: AppHandle, state: State<'_, AppState>, path: String) -> Result<String, String> {
    require_indexed(&state, &path).await?;
    let dir = magpie_core::launch::folder_of(Path::new(&path));
    let l = magpie_core::launch::terminal_at(&dir).map_err(err_str)?;
    run_launch(&app, l)
}

/// An indexed file or folder in an installed editor. `editor` must be the
/// app target of one of [`installed_editors`], so nothing else can be run.
#[tauri::command]
pub(crate) async fn open_in_editor(app: AppHandle, state: State<'_, AppState>, path: String, editor: String) -> Result<String, String> {
    require_indexed(&state, &path).await?;
    let known = {
        let apps = state.apps.lock().unwrap();
        EDITORS.iter().any(|n| magpie_core::apps::app_named(&apps, n).is_some_and(|a| a.target == editor))
    };
    if !known {
        return Err("not an installed editor".into());
    }
    let l = magpie_core::launch::editor_with(&editor, Path::new(&path)).map_err(err_str)?;
    run_launch(&app, l)
}

/// Every installed app, by name, for the "Edit with" picker in settings.
#[tauri::command]
pub(crate) fn app_choices(state: State<'_, AppState>) -> Vec<serde_json::Value> {
    let apps = state.apps.lock().unwrap();
    // a Store app cannot be handed a file to open this way: not offered
    let mut v: Vec<&magpie_core::apps::AppEntry> =
        apps.iter().filter(|a| !magpie_core::apps::is_store_app(&a.target)).collect();
    v.sort_by_key(|a| a.name.to_lowercase());
    v.dedup_by(|a, b| a.target == b.target);
    v.into_iter().map(|a| json!({ "name": a.name, "target": a.target })).collect()
}

/// The "Edit with" table (#14): which app opens which file types on Ctrl+E.
#[tauri::command]
pub(crate) async fn get_edit_rules(state: State<'_, AppState>) -> Result<Vec<magpie_core::edit::RuleView>, String> {
    let conn = state.db.lock().await;
    let stored = db::meta_get(&conn, magpie_core::edit::META_KEY).map_err(err_str)?;
    Ok(magpie_core::edit::view(magpie_core::edit::parse_rules(stored.as_deref())))
}

/// Save the table, extensions tidied. An app is kept as given, even one
/// that is gone (uninstalled since, or from another computer's settings):
/// refusing it would make the whole table unsavable. What may run is
/// decided in [`edit_file`], which starts only apps on the installed list.
#[tauri::command]
pub(crate) async fn set_edit_rules(
    state: State<'_, AppState>,
    rules: Vec<magpie_core::edit::EditRule>,
) -> Result<Vec<magpie_core::edit::RuleView>, String> {
    let rules: Vec<magpie_core::edit::EditRule> = rules
        .into_iter()
        .map(|r| magpie_core::edit::EditRule { exts: magpie_core::edit::normalize_exts(&r.exts), app: r.app })
        .collect();
    let conn = state.db.lock().await;
    db::meta_set(&conn, magpie_core::edit::META_KEY, &serde_json::to_string(&rules).map_err(err_str)?).map_err(err_str)?;
    Ok(magpie_core::edit::view(rules))
}

/// Ctrl+E / ⌘E on a file: the app picked for its type, or the system's own
/// edit action. The picked app runs only while it is still installed; one
/// removed since (or from an imported settings file) falls back.
#[tauri::command]
pub(crate) async fn edit_file(app: AppHandle, state: State<'_, AppState>, path: String) -> Result<String, String> {
    require_indexed(&state, &path).await?;
    let rules = {
        let conn = state.db.lock().await;
        let stored = db::meta_get(&conn, magpie_core::edit::META_KEY).map_err(err_str)?;
        magpie_core::edit::parse_rules(stored.as_deref())
    };
    let p = Path::new(&path);
    let picked = magpie_core::edit::app_for(&rules, p)
        .filter(|t| state.apps.lock().unwrap().iter().any(|a| a.target == *t))
        .map(str::to_string);
    let l = match picked {
        Some(t) => magpie_core::launch::editor_with(&t, p).map_err(err_str)?,
        None => magpie_core::launch::default_edit(p),
    };
    run_launch(&app, l)
}

/// Move an indexed file to the trash (the palette asks twice first, and the
/// check is repeated here so no caller can skip it); its row leaves the
/// index at once.
#[tauri::command]
pub(crate) async fn trash_path(state: State<'_, AppState>, path: String, confirmed: bool) -> Result<String, String> {
    if !confirmed {
        return Err("confirm first".into());
    }
    require_indexed(&state, &path).await?;
    if !Path::new(&path).exists() {
        return Err("that file is no longer there".into());
    }
    if open_dry_run() {
        return Ok(format!("dry run: trash {path}"));
    }
    let p = path.clone();
    tokio::task::spawn_blocking(move || files::move_to_trash(&p))
        .await
        .map_err(err_str)?
        .map_err(err_str)?;
    magpie_core::recycle::forget_listing(); // the bin scope lists it at once
    let conn = state.db.lock().await;
    let _ = files::forget_path(&conn, &path);
    Ok(String::new())
}
/// A `timer 25m` countdown that has not fired yet.
pub(crate) struct TimerEntry {
    pub(crate) id: u64,
    pub(crate) label: String,
    /// unix milliseconds
    pub(crate) ends_at: i64,
    pub(crate) task: tauri::async_runtime::JoinHandle<()>,
}

/// Start a countdown; when it ends a system notification says `label`.
/// `MAGPIE_NOTIFY_DRYRUN` (tests) skips the notification, the event still
/// fires. The label is the user's own words and is never logged.
#[tauri::command]
pub(crate) fn start_timer(app: AppHandle, state: State<'_, AppState>, seconds: u64, label: String) -> Result<u64, String> {
    if seconds == 0 || seconds > 86_400 {
        return Err("a timer runs from one second to 24 hours".into());
    }
    let id = state.timer_seq.fetch_add(1, Ordering::SeqCst) + 1;
    let now_ms = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_millis() as i64).unwrap_or(0);
    let ends_at = now_ms + seconds as i64 * 1000;
    let (app2, label2) = (app.clone(), label.clone());
    let task = tauri::async_runtime::spawn(async move {
        tokio::time::sleep(std::time::Duration::from_secs(seconds)).await;
        app2.state::<AppState>().timers.lock().unwrap().retain(|t| t.id != id);
        log::info!("timer {id} done");
        let _ = app2.emit("timer-fired", json!({ "id": id, "label": label2 }));
        if std::env::var_os("MAGPIE_NOTIFY_DRYRUN").is_none() {
            use tauri_plugin_notification::NotificationExt;
            let _ = app2.notification().builder().title("magpie").body(&label2).show();
        }
    });
    state.timers.lock().unwrap().push(TimerEntry { id, label, ends_at, task });
    Ok(id)
}

/// Countdowns still running, soonest first.
#[tauri::command]
pub(crate) fn list_timers(state: State<'_, AppState>) -> Vec<serde_json::Value> {
    let mut v: Vec<(i64, serde_json::Value)> = state
        .timers
        .lock()
        .unwrap()
        .iter()
        .map(|t| (t.ends_at, json!({ "id": t.id, "label": t.label, "ends_at": t.ends_at })))
        .collect();
    v.sort_by_key(|(e, _)| *e);
    v.into_iter().map(|(_, j)| j).collect()
}

/// Stop a countdown before it fires. Returns whether one was stopped.
#[tauri::command]
pub(crate) fn cancel_timer(state: State<'_, AppState>, id: u64) -> bool {
    let mut timers = state.timers.lock().unwrap();
    match timers.iter().position(|t| t.id == id) {
        Some(i) => {
            timers.remove(i).task.abort();
            true
        }
        None => false,
    }
}

