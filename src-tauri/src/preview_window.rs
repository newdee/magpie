//! The preview pane's own window (#27).
//!
//! The pane used to widen the palette window, so `show_window` centred the
//! palette plus the room the pane might take, and the palette sat 186 logical
//! pixels left of the screen's centre even with no pane open. Now the palette
//! window is always the palette alone, centred, and the pane is a second
//! window that sits beside it: opening and closing the pane never moves or
//! resizes the palette, on any platform.
//!
//! The palette's page keeps all the state (the selected row, what was
//! fetched for it) and sends the pane what to draw ("preview-model"); this
//! window's page only renders it and sends clicks back ("preview-action").

use tauri::{AppHandle, Emitter, Manager, WebviewUrl, WebviewWindow, WebviewWindowBuilder};

use crate::{begin_reveal, Pane};

pub(crate) const PREVIEW_LABEL: &str = "preview";

/// The palette's width in logical pixels. Mirrors WINDOW_WIDTH in src/App.tsx
/// and the main window's width in tauri.conf.json.
pub(crate) const PALETTE_WIDTH: f64 = 720.0;
/// The pane's width where the screen has room for it, in logical pixels.
const PREVIEW_WIDTH: f64 = 372.0;
/// The narrowest pane still worth reading (about 40 characters of text). A
/// screen too narrow to fit this beside a centred palette gets the palette
/// off centre instead (see [`palette_origin`]).
const PREVIEW_MIN_WIDTH: f64 = 300.0;
/// Space between the palette and the pane.
const PREVIEW_GAP: f64 = 8.0;
/// The pane is at least as tall as the palette's default window, so one
/// result alone still gets a page of preview (#13: it may be taller than the
/// palette).
const PREVIEW_MIN_HEIGHT: f64 = 480.0;
/// Where a summoned palette's top edge goes: the upper fifth of the screen
/// (the Spotlight convention).
const PALETTE_TOP: f64 = 0.22;

/// Whether magpie can put a window where it wants. GTK on Wayland cannot:
/// the compositor places every window, and a pane window would land on top
/// of the palette. There the pane stays a column inside the palette, which
/// widens for it, as before #27. The AppImage runs on X11 (GDK_BACKEND, set
/// in `run`), where windows go where they are told.
fn windows_placeable(linux: bool, env: impl Fn(&str) -> Option<String>) -> bool {
    if !linux {
        return true;
    }
    let wayland = env("WAYLAND_DISPLAY").is_some_and(|v| !v.is_empty())
        || env("XDG_SESSION_TYPE").is_some_and(|v| v.eq_ignore_ascii_case("wayland"));
    // A preference list permits fallback to Wayland. Only forced X11 is certain.
    let forced_x11 = env("GDK_BACKEND").is_some_and(|v| v.trim() == "x11");
    !wayland || forced_x11
}

/// See [`windows_placeable`]; for this process, in the status the page reads.
pub(crate) fn preview_has_window() -> bool {
    windows_placeable(cfg!(target_os = "linux"), |k| std::env::var(k).ok())
}

/// A rectangle in physical pixels.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct Rect {
    pub x: i32,
    pub y: i32,
    pub w: i32,
    pub h: i32,
}

/// The pane's sizes in physical pixels at one scale factor.
struct Metrics {
    full: i32,
    min: i32,
    gap: i32,
    min_h: i32,
}

fn metrics(scale: f64) -> Metrics {
    let px = |v: f64| (v * scale).round() as i32;
    Metrics {
        full: px(PREVIEW_WIDTH),
        min: px(PREVIEW_MIN_WIDTH),
        gap: px(PREVIEW_GAP),
        min_h: px(PREVIEW_MIN_HEIGHT),
    }
}

/// Where a summoned palette `palette_w` wide goes on `monitor`: centred
/// across, in the upper fifth. A screen with no room for the narrowest pane
/// beside a centred palette (under 1336 logical pixels wide) centres the
/// palette and a full pane together instead, as every summon did before
/// #27, so the pane still opens without moving the palette.
pub(crate) fn palette_origin(monitor: Rect, palette_w: i32, scale: f64) -> (i32, i32) {
    let m = metrics(scale);
    let side = (monitor.w - palette_w) / 2;
    let x = if side - m.gap >= m.min {
        monitor.x + side
    } else {
        let span = palette_w + m.gap + m.full;
        monitor.x + ((monitor.w - span) / 2).max(0)
    };
    let y = monitor.y + (monitor.h as f64 * PALETTE_TOP) as i32;
    (x, y)
}

/// Where the pane goes beside a palette at `main`. Right of it when there is
/// room for a full pane there, else left; else the wider of the two sides,
/// the pane narrowed to fit, as long as it keeps [`PREVIEW_MIN_WIDTH`]; on a
/// screen with no such room (a palette dragged against an edge of a small
/// screen) it overlaps the palette's right side, on screen. The top edge is
/// the palette's; the height is the palette's or [`PREVIEW_MIN_HEIGHT`],
/// whichever is more, cut at the screen's bottom.
pub(crate) fn preview_rect(main: Rect, monitor: Option<Rect>, scale: f64) -> Rect {
    let m = metrics(scale);
    let want_h = main.h.max(m.min_h);
    let main_right = main.x + main.w;
    let Some(mon) = monitor else {
        return Rect { x: main_right + m.gap, y: main.y, w: m.full, h: want_h };
    };
    let right_room = mon.x + mon.w - main_right - m.gap;
    let left_room = main.x - mon.x - m.gap;
    let (x, w) = if right_room >= m.full {
        (main_right + m.gap, m.full)
    } else if left_room >= m.full {
        (main.x - m.gap - m.full, m.full)
    } else if right_room >= m.min && right_room >= left_room {
        (main_right + m.gap, right_room)
    } else if left_room >= m.min {
        (main.x - m.gap - left_room, left_room)
    } else {
        let w = m.full.min(mon.w);
        (mon.x + mon.w - w, w)
    };
    let bottom = mon.y + mon.h;
    // the palette is kept on screen (placed_after_resize), so this leaves at
    // least the palette's own height
    let h = want_h.min(bottom - main.y).max(1);
    Rect { x, y: main.y, w, h }
}

/// The monitor a window is on, as a [`Rect`], with its scale factor.
fn monitor_of(w: &WebviewWindow) -> Option<(Rect, f64)> {
    let m = w.current_monitor().ok().flatten()?;
    let (p, s) = (m.position(), m.size());
    Some((Rect { x: p.x, y: p.y, w: s.width as i32, h: s.height as i32 }, m.scale_factor()))
}

/// Move and size the pane beside the palette as it is now. Returns the
/// palette's rectangle and the pane's, for the log.
fn place(main: &WebviewWindow, pane: &WebviewWindow) -> Option<(Rect, Rect)> {
    let (Ok(pos), Ok(size)) = (main.outer_position(), main.outer_size()) else {
        return None;
    };
    let mon = monitor_of(main);
    let scale = mon.map(|(_, s)| s).or_else(|| main.scale_factor().ok()).unwrap_or(1.0);
    let main_rect = Rect { x: pos.x, y: pos.y, w: size.width as i32, h: size.height as i32 };
    let r = preview_rect(main_rect, mon.map(|(m, _)| m), scale);
    // position first: a move onto a display of another scale makes Windows
    // rescale the window, and the size set after it is the one that stays
    // (the pane's own ScaleFactorChanged places it once more, see lib.rs)
    let _ = pane.set_position(tauri::PhysicalPosition::new(r.x, r.y));
    let _ = pane.set_size(tauri::PhysicalSize::new(r.w.max(1) as u32, r.h as u32));
    Some((main_rect, r))
}

/// The palette moved or changed size (a drag, a longer result list): the
/// pane follows it, if it is out.
pub(crate) fn follow_palette(app: &AppHandle) {
    let (Some(main), Some(pane)) = (app.get_webview_window("main"), app.get_webview_window(PREVIEW_LABEL)) else {
        return;
    };
    if pane.is_visible().unwrap_or(false) {
        let _ = place(&main, &pane);
    }
}

/// Put the pane away. Called before the palette itself is hidden, so the
/// pane is never left on screen without it.
pub(crate) fn hide_preview_window(app: &AppHandle) {
    if let Some(pane) = app.get_webview_window(PREVIEW_LABEL) {
        if pane.is_visible().unwrap_or(false) {
            let _ = pane.hide();
        }
    }
}

/// The pane's window, made once, the first time a preview is opened: a
/// session that never previews does not pay for a second webview. It is
/// never focused (the palette keeps the keyboard and, with hide-on-blur, is
/// not put away by a click on the pane) and takes a click without first
/// having to be activated.
fn create_preview(app: &AppHandle) -> tauri::Result<WebviewWindow> {
    use tauri::utils::config::WindowEffectsConfig;
    use tauri::window::Effect;
    let builder = WebviewWindowBuilder::new(app, PREVIEW_LABEL, WebviewUrl::App("index.html".into()))
        .title("magpie preview")
        .inner_size(PREVIEW_WIDTH, PREVIEW_MIN_HEIGHT)
        .resizable(false)
        .decorations(false)
        .transparent(true)
        .always_on_top(true)
        .skip_taskbar(true)
        .shadow(false)
        .visible(false)
        .focused(false)
        .focusable(false)
        .visible_on_all_workspaces(true)
        // the palette's look (tauri.conf.json): frosted on Windows and macOS
        .effects(WindowEffectsConfig {
            effects: vec![Effect::Acrylic, Effect::HudWindow],
            radius: Some(14.0),
            ..Default::default()
        });
    #[cfg(target_os = "macos")]
    let builder = builder.accept_first_mouse(true);
    let w = builder.build()?;
    #[cfg(windows)]
    if let Ok(h) = w.hwnd() {
        magpie_core::corners::round(h.0 as isize);
    }
    #[cfg(target_os = "macos")]
    crate::allow_over_fullscreen(&w);
    log::info!("preview window created");
    Ok(w)
}

/// Show the pane beside the palette, or move it there when it is out. The
/// palette's page sends the pane its content ("preview-model") first. A pane
/// made by this call is still loading: its page says "preview-ready" once it
/// listens, and the palette then sends the content and asks again.
///
/// Async: on Windows a window made from a synchronous command deadlocks.
#[tauri::command]
pub(crate) async fn show_preview(app: AppHandle) -> Result<(), String> {
    let Some(main) = app.get_webview_window("main") else {
        return Ok(());
    };
    // never beside a palette that is not there (a request that arrives
    // after the palette went), nor where it cannot be put beside it
    if !main.is_visible().unwrap_or(false) || !preview_has_window() {
        return Ok(());
    }
    let Some(pane) = app.get_webview_window(PREVIEW_LABEL) else {
        if let Err(e) = create_preview(&app) {
            log::warn!("could not make the preview window: {e}");
            return Err(crate::err_str(e));
        }
        return Ok(());
    };
    let placed = place(&main, &pane);
    if pane.is_visible().unwrap_or(false) {
        return Ok(());
    }
    // where both went, in physical pixels: a pane reported in the wrong
    // place (#27) can be checked against preview_rect from this line alone
    if let Some((m, p)) = placed {
        log::info!(
            "preview opened at {},{} {}x{} beside the palette at {},{} {}x{}",
            p.x, p.y, p.w, p.h, m.x, m.y, m.w, m.h
        );
    }
    // transparent until the pane has painted this content (#10: macOS does
    // not draw a hidden window, so its last frame would show first)
    let seq = begin_reveal(&app, Pane::Preview);
    if let Err(e) = pane.show() {
        return Err(format!("could not show the preview: {e}"));
    }
    let _ = app.emit_to(PREVIEW_LABEL, "preview-shown", seq);
    Ok(())
}

#[tauri::command]
pub(crate) fn hide_preview(app: AppHandle) {
    hide_preview_window(&app);
}

#[cfg(test)]
mod tests {
    use super::{palette_origin, preview_rect, windows_placeable, Rect};

    fn env_of<'a>(pairs: &'a [(&'a str, &'a str)]) -> impl Fn(&str) -> Option<String> + 'a {
        move |k| pairs.iter().find(|(n, _)| *n == k).map(|(_, v)| v.to_string())
    }

    #[test]
    fn only_gtk_on_wayland_cannot_place_the_pane() {
        assert!(windows_placeable(false, env_of(&[("WAYLAND_DISPLAY", "wayland-0")])), "not Linux");
        assert!(windows_placeable(true, env_of(&[("DISPLAY", ":0")])), "X11");
        assert!(!windows_placeable(true, env_of(&[("WAYLAND_DISPLAY", "wayland-0")])));
        assert!(!windows_placeable(true, env_of(&[("XDG_SESSION_TYPE", "wayland")])));
        assert!(
            windows_placeable(true, env_of(&[("WAYLAND_DISPLAY", "wayland-0"), ("GDK_BACKEND", "x11")])),
            "the AppImage, or a user, puts GTK on XWayland"
        );
        assert!(!windows_placeable(true, env_of(&[("WAYLAND_DISPLAY", "w"), ("GDK_BACKEND", "wayland,x11")])));
        assert!(!windows_placeable(true, env_of(&[("WAYLAND_DISPLAY", "w"), ("GDK_BACKEND", "x11,wayland")])));
        assert!(windows_placeable(true, env_of(&[("WAYLAND_DISPLAY", "")])), "an empty WAYLAND_DISPLAY");
    }

    fn screen(w: i32, h: i32) -> Rect {
        Rect { x: 0, y: 0, w, h }
    }

    #[test]
    fn a_wide_screen_centres_the_palette() {
        // 1920 at 100%: (1920 - 720) / 2 = 600 each side
        let (x, y) = palette_origin(screen(1920, 1080), 720, 1.0);
        assert_eq!(x, 600);
        assert_eq!(x + 720 + x, 1920, "the same room on both sides");
        assert_eq!(y, 237);
    }

    #[test]
    fn a_retina_screen_centres_in_physical_pixels() {
        // 1470 x 956 logical at 2x (the 13" MacBook Air of #20/#27)
        let (x, _) = palette_origin(screen(2940, 1912), 1440, 2.0);
        assert_eq!(x, 750);
        assert_eq!(2940 - (x + 1440), 750);
    }

    #[test]
    fn a_narrow_screen_falls_back_to_centring_palette_and_pane() {
        // 1280 wide: 280 a side is under gap 8 + min 300, so the palette and
        // a full pane are centred together: (1280 - 1100) / 2 = 90
        let (x, _) = palette_origin(screen(1280, 800), 720, 1.0);
        assert_eq!(x, 90);
        let pane = preview_rect(Rect { x, y: 176, w: 720, h: 300 }, Some(screen(1280, 800)), 1.0);
        assert_eq!(pane, Rect { x: 818, y: 176, w: 372, h: 480 });
        assert!(pane.x + pane.w <= 1280);
    }

    #[test]
    fn the_centring_threshold_is_1336() {
        // 1336: (1336 - 720) / 2 = 308 = 8 + 300, centred
        assert_eq!(palette_origin(screen(1336, 768), 720, 1.0).0, 308);
        // 1334: 307 < 308, the fallback
        assert_eq!(palette_origin(screen(1334, 768), 720, 1.0).0, (1334 - 1100) / 2);
    }

    #[test]
    fn the_pane_opens_right_of_a_centred_palette_at_full_width() {
        let main = Rect { x: 600, y: 237, w: 720, h: 200 };
        let r = preview_rect(main, Some(screen(1920, 1080)), 1.0);
        assert_eq!(r, Rect { x: 1328, y: 237, w: 372, h: 480 });
    }

    #[test]
    fn a_tight_screen_narrows_the_pane_instead_of_moving_the_palette() {
        // 1470 at 2x: 750 px a side, minus the 16 px gap, leaves 734 < 744
        let main = Rect { x: 750, y: 420, w: 1440, h: 400 };
        let r = preview_rect(main, Some(screen(2940, 1912)), 2.0);
        assert_eq!(r.x, 750 + 1440 + 16);
        assert_eq!(r.w, 734);
        assert_eq!(r.x + r.w, 2940, "flush with the screen edge, not past it");
    }

    #[test]
    fn a_palette_dragged_right_gets_the_pane_on_its_left() {
        let main = Rect { x: 1150, y: 100, w: 720, h: 300 };
        let r = preview_rect(main, Some(screen(1920, 1080)), 1.0);
        assert_eq!(r, Rect { x: 1150 - 8 - 372, y: 100, w: 372, h: 480 });
    }

    #[test]
    fn no_room_either_side_overlaps_on_screen() {
        // a 1024-wide screen, palette in the middle: 144 a side
        let main = Rect { x: 152, y: 100, w: 720, h: 300 };
        let r = preview_rect(main, Some(screen(1024, 768)), 1.0);
        assert_eq!(r, Rect { x: 1024 - 372, y: 100, w: 372, h: 480 });
    }

    #[test]
    fn a_tall_palette_makes_a_tall_pane() {
        let main = Rect { x: 600, y: 100, w: 720, h: 620 };
        assert_eq!(preview_rect(main, Some(screen(1920, 1080)), 1.0).h, 620);
    }

    #[test]
    fn the_pane_stops_at_the_bottom_of_the_screen() {
        let main = Rect { x: 600, y: 500, w: 720, h: 200 };
        let r = preview_rect(main, Some(screen(1920, 768)), 1.0);
        assert_eq!(r.y + r.h, 768);
        assert!(r.h >= main.h);
    }

    #[test]
    fn a_second_monitor_uses_its_own_offset() {
        let right = Rect { x: 2560, y: 0, w: 1920, h: 1080 };
        let (x, y) = palette_origin(right, 720, 1.0);
        assert_eq!((x, y), (2560 + 600, 237));
        let r = preview_rect(Rect { x, y, w: 720, h: 300 }, Some(right), 1.0);
        assert_eq!(r.x, 2560 + 600 + 720 + 8);
        assert!(r.x + r.w <= 2560 + 1920);
    }

    #[test]
    fn a_monitor_left_of_the_primary_has_negative_coordinates() {
        let left = Rect { x: -1920, y: 0, w: 1920, h: 1080 };
        let (x, y) = palette_origin(left, 720, 1.0);
        assert_eq!((x, y), (-1920 + 600, 237));
        let r = preview_rect(Rect { x, y, w: 720, h: 300 }, Some(left), 1.0);
        assert_eq!(r, Rect { x: -1920 + 600 + 720 + 8, y: 237, w: 372, h: 480 });
        assert!(r.x + r.w <= 0, "stays on that monitor");
    }

    #[test]
    fn a_degenerate_monitor_gives_no_negative_size() {
        // a monitor reported 0 wide (seen while displays reconfigure)
        let none = Rect { x: 0, y: 0, w: 0, h: 0 };
        assert_eq!(palette_origin(none, 720, 1.0).0, 0);
        let r = preview_rect(Rect { x: 0, y: 0, w: 720, h: 300 }, Some(none), 1.0);
        assert!(r.w >= 0 && r.h >= 1, "{r:?}");
    }

    #[test]
    fn no_monitor_information_puts_the_pane_to_the_right() {
        let r = preview_rect(Rect { x: 10, y: 20, w: 720, h: 300 }, None, 1.0);
        assert_eq!(r, Rect { x: 738, y: 20, w: 372, h: 480 });
    }

    #[test]
    fn the_palette_width_matches_the_frontend_and_the_config() {
        // WINDOW_WIDTH in src/App.tsx and the main window in tauri.conf.json
        let conf: serde_json::Value =
            serde_json::from_str(include_str!("../tauri.conf.json")).expect("tauri.conf.json parses");
        assert_eq!(conf["app"]["windows"][0]["width"].as_f64(), Some(super::PALETTE_WIDTH));
        let app_tsx = include_str!("../../src/App.tsx");
        assert!(
            app_tsx.contains(&format!("const WINDOW_WIDTH = {};", super::PALETTE_WIDTH as i32)),
            "WINDOW_WIDTH in App.tsx differs from PALETTE_WIDTH"
        );
    }
}
