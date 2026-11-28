//! Global hotkeys, searching the selected text, and synthesized key chords.

use crate::*;

pub(crate) const DEFAULT_HOTKEY: &str = "Alt+Space";

/// The selection-search chord out of the box. A sibling of Alt+Space that no
/// OS claims: Ctrl+Alt+Space is free on Windows and Linux (JetBrains binds it
/// inside the IDE; rebindable here), while on macOS Ctrl+Option+Space is the
/// system's input-source switch, so Option+Shift+Space instead.
#[cfg(target_os = "macos")]
pub(crate) const DEFAULT_SELECTION_HOTKEY: &str = "Alt+Shift+Space";
#[cfg(not(target_os = "macos"))]
pub(crate) const DEFAULT_SELECTION_HOTKEY: &str = "Ctrl+Alt+Space";

/// Stored preference → chord to register. Nothing stored means the default;
/// an empty string is the user having removed it; anything else is theirs.
pub(crate) fn resolve_selection_hotkey(stored: Option<&str>) -> Option<String> {
    match stored {
        None => Some(DEFAULT_SELECTION_HOTKEY.to_string()),
        Some(s) if s.trim().is_empty() => None,
        Some(s) => Some(s.trim().to_string()),
    }
}

/// (Re)register every global chord: the summon toggle, and optionally the
/// selection search. One function because the plugin's `unregister_all` is
/// the only reliable way to drop a stale chord, so both have to be re-added
/// together whenever either changes.
pub(crate) fn register_hotkeys(app: &AppHandle, summon: &str, selection: Option<&str>) -> Result<(), String> {
    use tauri_plugin_global_shortcut::{GlobalShortcutExt, ShortcutState};
    let gs = app.global_shortcut();
    gs.unregister_all().map_err(err_str)?;
    gs.on_shortcut(summon, |app, _sc, event| {
        if event.state() == ShortcutState::Pressed {
            toggle_window(app, "summon key");
        }
    })
    .map_err(err_str)?;
    if let Some(sel) = selection.map(str::trim).filter(|s| !s.is_empty()) {
        gs.on_shortcut(sel, |app, _sc, event| {
            if event.state() == ShortcutState::Pressed {
                search_selection(app.clone());
            }
        })
        .map_err(err_str)?;
    }
    Ok(())
}

/// Look up whatever is selected in the frontmost app: synthesize the copy
/// chord, read the clipboard back, summon the palette with that as the
/// query. If the clipboard did not change, nothing was selected — summon
/// with an empty box rather than searching a stale clip.
///
/// The log gets how it went (timings, lengths, never the text), since a
/// selection search that comes back empty looks the same whatever the cause.
pub(crate) fn search_selection(app: AppHandle) {
    use magpie_core::selection;
    use std::time::{Duration, Instant};
    tauri::async_runtime::spawn(async move {
        // macOS drops synthesized keys without the Accessibility permission;
        // say so instead of opening an empty box as if nothing was selected.
        // The palette carries the hint and a button to the settings page:
        // macOS's own prompt opened underneath the palette (#17)
        if !selection::input_allowed() {
            log::warn!("selection search: no Accessibility permission");
            let _ = app.emit("selection-needs-access", ());
            show_window(&app);
            return;
        }
        // the chord goes out once the hotkey's modifiers are up: sent while
        // Option+Shift are still held, ⌘C arrives as ⌥⇧⌘C and copies nothing
        let start = Instant::now();
        while selection::modifiers_held() && start.elapsed() < Duration::from_millis(1500) {
            tokio::time::sleep(Duration::from_millis(10)).await;
        }
        let released = start.elapsed().as_millis();
        let still_held = selection::modifiers_held();
        let seq_before = selection::clipboard_seq();
        let before = clips::clipboard_text().ok();
        if let Err(e) = send_mod_chord(&app, 'c').await {
            log::warn!("selection search: could not synthesize the copy chord: {e}");
        }
        // wait for the front app to write the clipboard: some take well over
        // the 160 ms once allowed. With a change counter the wait ends at the
        // write; without one, at a changed text
        let sent = Instant::now();
        let mut seq_after = seq_before;
        let mut after = before.clone();
        while sent.elapsed() < Duration::from_millis(800) {
            tokio::time::sleep(Duration::from_millis(25)).await;
            seq_after = selection::clipboard_seq();
            if seq_before.is_some() && seq_after.is_some() {
                if seq_after != seq_before {
                    // the writer may still hold the clipboard open
                    tokio::time::sleep(Duration::from_millis(40)).await;
                    after = clips::clipboard_text().ok();
                    if after.is_none() {
                        tokio::time::sleep(Duration::from_millis(80)).await;
                        after = clips::clipboard_text().ok();
                    }
                    break;
                }
            } else {
                after = clips::clipboard_text().ok();
                if after.is_some() && after != before {
                    break;
                }
            }
        }
        let waited = sent.elapsed().as_millis();
        let query = selection::copied_query(
            (seq_before, seq_after),
            before.as_deref(),
            after.as_deref(),
        );
        if query.is_empty() {
            log::info!(
                "selection search: nothing copied after {waited} ms (modifiers up after {released} ms{}; clipboard counter {:?} -> {:?})",
                if still_held { ", still held" } else { "" },
                seq_before,
                seq_after
            );
        } else {
            log::info!(
                "selection search: copied {} chars in {waited} ms (modifiers up after {released} ms)",
                query.chars().count()
            );
        }
        let _ = app.emit("search-selection", query);
        show_window(&app);
    });
}

#[tauri::command]
pub(crate) async fn set_hotkey(
    app: AppHandle,
    state: State<'_, AppState>,
    hotkey: String,
) -> Result<(), String> {
    let hotkey = hotkey.trim().to_string();
    if hotkey.is_empty() {
        return Err("empty shortcut".into());
    }
    let (previous, selection) = {
        let conn = state.db.lock().await;
        (
            db::meta_get(&conn, "hotkey")
                .map_err(err_str)?
                .unwrap_or_else(|| DEFAULT_HOTKEY.to_string()),
            resolve_selection_hotkey(db::meta_get(&conn, "hotkey_selection").map_err(err_str)?.as_deref()),
        )
    };
    if let Err(e) = register_hotkeys(&app, &hotkey, selection.as_deref()) {
        // keep the old chord working instead of leaving nothing registered
        let _ = register_hotkeys(&app, &previous, selection.as_deref());
        return Err(format!("cannot register {hotkey:?}: {e}"));
    }
    {
        let conn = state.db.lock().await;
        db::meta_set(&conn, "hotkey", &hotkey).map_err(err_str)?;
    }
    // on Wayland the desktop holds the key: rebind it there too, before
    // returning, so Settings reads the new state
    #[cfg(target_os = "linux")]
    {
        let key = hotkey.clone();
        let _ = tokio::task::spawn_blocking(move || wayland_hotkey::apply(&key)).await;
    }
    Ok(())
}

/// Set (or clear, with an empty string) the chord that searches the current
/// selection. Registered alongside the summon chord.
#[tauri::command]
pub(crate) async fn set_selection_hotkey(
    app: AppHandle,
    state: State<'_, AppState>,
    hotkey: String,
) -> Result<(), String> {
    let hotkey = hotkey.trim().to_string();
    let (summon, previous) = {
        let conn = state.db.lock().await;
        (
            db::meta_get(&conn, "hotkey")
                .map_err(err_str)?
                .unwrap_or_else(|| DEFAULT_HOTKEY.to_string()),
            resolve_selection_hotkey(db::meta_get(&conn, "hotkey_selection").map_err(err_str)?.as_deref()),
        )
    };
    if hotkey == summon {
        return Err("that chord already summons the palette".into());
    }
    let wanted = (!hotkey.is_empty()).then_some(hotkey.as_str());
    if let Err(e) = register_hotkeys(&app, &summon, wanted) {
        let _ = register_hotkeys(&app, &summon, previous.as_deref());
        return Err(format!("cannot register {hotkey:?}: {e}"));
    }
    let conn = state.db.lock().await;
    db::meta_set(&conn, "hotkey_selection", &hotkey).map_err(err_str)?;
    Ok(())
}

/// Synthesize the platform copy/paste chord (Cmd on macOS, Ctrl elsewhere)
/// plus `letter`, on the main thread. macOS requires that: enigo turns a
/// letter into a key code through the Text Input Sources API, which asserts
/// it runs on the main queue, and since macOS 14 a call from any other
/// thread kills the process outright. That was issue #4, where the
/// selection chord made magpie vanish. The main thread is free to take this:
/// the three key events are a few milliseconds of work.
pub(crate) async fn send_mod_chord(app: &AppHandle, letter: char) -> Result<()> {
    let (tx, rx) = tokio::sync::oneshot::channel();
    app.run_on_main_thread(move || {
        let _ = tx.send(mod_chord_now(letter));
    })
    .map_err(|e| anyhow::anyhow!("main thread: {e}"))?;
    rx.await.map_err(|_| anyhow::anyhow!("the main thread dropped the key chord"))?
}

pub(crate) fn mod_chord_now(letter: char) -> Result<()> {
    use enigo::{Direction, Enigo, Key, Keyboard, Settings};
    let mut e = Enigo::new(&Settings::default()).map_err(|e| anyhow::anyhow!("input: {e}"))?;
    #[cfg(target_os = "macos")]
    let modifier = Key::Meta;
    #[cfg(not(target_os = "macos"))]
    let modifier = Key::Control;
    e.key(modifier, Direction::Press).map_err(|e| anyhow::anyhow!("{e}"))?;
    let clicked = e.key(Key::Unicode(letter), Direction::Click);
    // release the modifier even when the letter failed, or it stays held
    e.key(modifier, Direction::Release).map_err(|e| anyhow::anyhow!("{e}"))?;
    clicked.map_err(|e| anyhow::anyhow!("{e}"))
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

