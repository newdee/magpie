//! The tray menu and terminal-finished notices.

use crate::*;

/// Tray labels for a UI language ("zh" or anything else = English).
pub(crate) fn tray_labels(lang: &str) -> [&'static str; 4] {
    if lang == "zh" {
        ["显示", "立即同步", "设置…", "退出"]
    } else {
        ["Show", "Sync now", "Settings…", "Quit"]
    }
}

/// `update_version`: non-empty adds a "new version available" item on top.
pub(crate) fn build_tray_menu(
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

/// 节气 reminders on or off. Unset, they follow the interface language:
/// on in Chinese, off in English (the verse means little untranslated).
pub(crate) fn term_notify_on(conn: &magpie_core::rusqlite::Connection) -> bool {
    match db::meta_get(conn, "term_notify").ok().flatten().as_deref() {
        Some(v) => v == "1",
        None => db::meta_get(conn, "ui_lang").ok().flatten().as_deref() == Some("zh"),
    }
}

#[tauri::command]
pub(crate) fn set_term_notify(state: State<'_, AppState>, enabled: bool) -> Result<(), String> {
    let conn = db::open(&state.db_path).map_err(err_str)?;
    db::meta_set(&conn, "term_notify", if enabled { "1" } else { "0" }).map_err(err_str)
}

/// On the first day of a solar term, once, from 09:00 on: a notification
/// with a couplet for it. Checked a few seconds after start and every minute
/// after, so a machine switched on at ten still gets it; a day magpie did not
/// run is not made up. `MAGPIE_TEST_NOW` (`2026-10-08T09:30`) stands in for
/// the clock and `MAGPIE_NOTIFY_DRYRUN` keeps the notification off screen.
pub(crate) fn spawn_term_notices(app: AppHandle) {
    tauri::async_runtime::spawn(async move {
        tokio::time::sleep(std::time::Duration::from_secs(5)).await;
        loop {
            check_term_notice(&app);
            tokio::time::sleep(std::time::Duration::from_secs(60)).await;
        }
    });
}

pub(crate) fn check_term_notice(app: &AppHandle) {
    let Ok(conn) = db::open(&app.state::<AppState>().db_path) else { return };
    let last = db::meta_get(&conn, "term_notified").ok().flatten();
    let clock = std::env::var("MAGPIE_TEST_NOW").ok();
    let Some(n) = magpie_core::chinese_calendar::term_notice_now(clock.as_deref(), term_notify_on(&conn), last.as_deref()) else {
        return;
    };
    // recorded first: a notification that fails is not retried every minute
    if db::meta_set(&conn, "term_notified", &n.day).is_err() {
        return;
    }
    log::info!("term notice: {}", n.term);
    let _ = app.emit("term-notice", json!({ "term": n.term, "line": n.line, "source": n.source }));
    if std::env::var_os("MAGPIE_NOTIFY_DRYRUN").is_none() {
        show_term_notice(app, &n.term, n.line, n.source);
    }
}

/// The reminder itself. On Windows a toast whose click opens the palette on
/// `节气 <term>` (the verse again, with its date and source); elsewhere the
/// notification plugin, where a click only brings the app forward.
pub(crate) fn show_term_notice(app: &AppHandle, term: &str, line: &str, source: &str) {
    let title = format!("今日{term}");
    #[cfg(windows)]
    {
        // the app's own identity once installed; a dev build borrows
        // PowerShell's, as the notification plugin does
        const POWERSHELL_APP_ID: &str = "{1AC14E77-02E7-4E5D-B744-2EB1AE5198B7}\\WindowsPowerShell\\v1.0\\powershell.exe";
        let installed = std::env::current_exe()
            .ok()
            .and_then(|e| e.parent().map(|d| d.to_path_buf()))
            .map(|d| !(d.ends_with("target/debug") || d.ends_with("target/release")))
            .unwrap_or(false);
        let id = if installed { app.config().identifier.clone() } else { POWERSHELL_APP_ID.to_string() };
        let (a, query) = (app.clone(), format!("节气 {term}"));
        let shown = magpie_core::toast::show(&id, &title, &[line, source], move || {
            log::info!("term notice clicked");
            let _ = a.emit("search-selection", query.clone());
            show_window(&a);
        });
        if let Err(e) = shown {
            log::warn!("term notice: {e:#}");
        }
    }
    #[cfg(not(windows))]
    {
        use tauri_plugin_notification::NotificationExt;
        let _ = app.notification().builder().title(&title).body(format!("{line}\n{source}")).show();
    }
}

/// Rebuild the tray menu in the stored UI language (after a pause, resume or
/// the semantic switch changed which items it offers).
pub(crate) fn refresh_tray(app: &AppHandle) {
    let lang = db::open(&app.state::<AppState>().db_path)
        .ok()
        .and_then(|c| db::meta_get(&c, "ui_lang").ok().flatten())
        .unwrap_or_else(|| "en".into());
    let _ = refresh_tray_menu(app, &lang);
}

/// Retitle the tray menu with the stored language + current badge state.
pub(crate) fn refresh_tray_menu(app: &AppHandle, lang: &str) -> tauri::Result<()> {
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

