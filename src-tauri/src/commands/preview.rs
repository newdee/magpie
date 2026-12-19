//! The preview pane: text, images, video posters, PDFs, and playing a video.

use crate::*;

/// The longest side of an image in the preview, in pixels: the pane is 372
/// logical pixels wide.
pub(crate) const PREVIEW_IMAGE_SIDE: u32 = 560;

/// Thumbnail of a query image for the input-row chip. Read-only, never stored.
// async: decodes an image from disk, off the main thread
#[tauri::command(async)]
pub(crate) fn preview_thumb(path: String) -> Result<Option<String>, String> {
    Ok(files::thumb_b64_for(std::path::Path::new(&path)))
}

/// The part of `text` the preview shows: 2400 bytes, starting a little above
/// the first match of `query` when there is one. Also whether text was left
/// out before and after. `whole_lines` widens the start and narrows the end
/// to line breaks, so a list never shows half a name at either edge.
pub(crate) fn text_window<'a>(text: &'a str, query: Option<&str>, whole_lines: bool) -> (&'a str, bool, bool) {
    let lower = text.to_lowercase();
    let q = query.unwrap_or_default().trim().to_lowercase();
    let hit = if q.is_empty() { None } else { lower.find(&q) };
    let mut start = match hit {
        Some(pos) if pos > 400 => {
            // walk back to a char boundary near pos-400
            let mut s = (pos - 400).min(text.len());
            while s > 0 && !text.is_char_boundary(s) {
                s -= 1;
            }
            s
        }
        _ => 0,
    };
    if whole_lines {
        start = text[..start].rfind('\n').map_or(0, |i| i + 1);
    }
    let mut end = (start + 2400).min(text.len());
    while end < text.len() && !text.is_char_boundary(end) {
        end += 1;
    }
    if whole_lines && end < text.len() {
        // keep the matched line whole even when it runs past the window
        // (`hit` counts in the lowercased text; snap onto a char of `text`)
        let mut keep = hit.map_or(start, |pos| pos + q.len()).clamp(start, end);
        while !text.is_char_boundary(keep) {
            keep += 1;
        }
        if let Some(i) = text[keep..end].rfind('\n') {
            end = keep + i;
        } else if let Some(i) = text[end..].find('\n') {
            end += i;
        } else {
            end = text.len();
        }
    }
    (&text[start..end], start > 0, end < text.len())
}

/// Content for the preview pane. Everything comes from the local index (file
/// text, repo metadata, video shots) or the file on disk (large image) — no
/// network. `query` centres a text preview on its first match.
#[tauri::command]
pub(crate) async fn get_preview(
    state: State<'_, AppState>,
    kind: String,
    id: i64,
    query: Option<String>,
) -> Result<serde_json::Value, String> {
    let conn = state.db.lock().await;
    match kind.as_str() {
        "file" => {
            let (path, ext, content): (String, Option<String>, Option<String>) = conn
                .query_row(
                    "SELECT path, ext, content FROM files WHERE id = ?1",
                    [id],
                    |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)),
                )
                .map_err(err_str)?;
            if magpie_core::videos::is_video_ext(ext.as_deref()) {
                // a video found by name (the "all" scope lists it as a file):
                // its shots when the video index has them, else one frame
                let shots = shots_json(&conn, id).map_err(err_str)?;
                if !shots.is_empty() {
                    return Ok(json!({ "kind": "shots", "shots": shots }));
                }
                let (decode, duration) = video_poster_inputs(&conn, id);
                drop(conn); // decoding takes a moment; nobody waits on the db for it
                return Ok(video_poster(&state.model_dir, path, decode, duration).await);
            }
            if files::is_image_ext(ext.as_deref()) {
                // large preview rendered fresh from disk (index only keeps 96px)
                drop(conn);
                let b64 = tokio::task::spawn_blocking(move || {
                    files::preview_b64_for(std::path::Path::new(&path), PREVIEW_IMAGE_SIDE)
                })
                .await
                .map_err(err_str)?;
                let (text, clipped_head, clipped_tail) =
                    text_window(content.as_deref().unwrap_or_default(), query.as_deref(), false);
                return Ok(json!({
                    "kind": "image", "image": b64, "text": text,
                    "clipped_head": clipped_head, "clipped_tail": clipped_tail,
                }));
            }
            if ext.as_deref().is_some_and(|e| e.eq_ignore_ascii_case("zip")) {
                // what the zip holds, read fresh from its central directory:
                // the names (the matched one in view), how many files in all,
                // and whether they need a password
                drop(conn);
                let z = tokio::task::spawn_blocking(move || {
                    files::zip_contents(std::path::Path::new(&path), files::ARCHIVE_LIST_CAP)
                })
                .await
                .map_err(err_str)?;
                let Some(z) = z else { return Ok(json!({ "kind": "none" })) };
                let (text, clipped_head, clipped_tail) = text_window(&z.names, query.as_deref(), true);
                return Ok(json!({
                    "kind": "archive",
                    "files": z.files,
                    "encrypted": z.encrypted,
                    "text": text,
                    "clipped_head": clipped_head,
                    "clipped_tail": clipped_tail || z.names.lines().count() < z.files,
                }));
            }
            let text = content.unwrap_or_default();
            if text.is_empty() {
                return Ok(json!({ "kind": "none" }));
            }
            let (text, clipped_head, clipped_tail) = text_window(&text, query.as_deref(), false);
            Ok(json!({
                "kind": "text",
                "text": text,
                "clipped_head": clipped_head,
                "clipped_tail": clipped_tail,
            }))
        }
        "clip" => {
            // image clips: the stored JPEG (up to 1600 px a side, see
            // clips.rs), made as small as an image file's preview: the pane
            // is a few hundred pixels wide, and the palette sends the pane's
            // window the whole preview on every change (#27, ~31 ms a MB
            // measured; a stored screenshot is hundreds of KB, a busy photo
            // more). Text clips carry their content in the hit already.
            let Some(jpeg) = clips::image_clip_jpeg(&conn, id).map_err(err_str)? else {
                return Ok(json!({ "kind": "none" }));
            };
            drop(conn); // decoding takes a moment; nobody waits on the db for it
            let b64 = tokio::task::spawn_blocking(move || files::preview_b64_from_bytes(&jpeg, PREVIEW_IMAGE_SIDE))
                .await
                .map_err(err_str)?;
            Ok(match b64 {
                Some(b64) => json!({ "kind": "image", "image": b64 }),
                None => json!({ "kind": "none" }),
            })
        }
        "video" => {
            let shots = shots_json(&conn, id).map_err(err_str)?;
            if !shots.is_empty() {
                return Ok(json!({ "kind": "shots", "shots": shots }));
            }
            // a filename match on a video the index has not reached yet
            let path: Option<String> = conn
                .query_row("SELECT path FROM files WHERE id = ?1", [id], |r| r.get(0))
                .ok();
            let Some(path) = path else {
                return Ok(json!({ "kind": "none" }));
            };
            let (decode, duration) = video_poster_inputs(&conn, id);
            drop(conn);
            Ok(video_poster(&state.model_dir, path, decode, duration).await)
        }
        "repo" => {
            let row = conn
                .query_row(
                    "SELECT description, topics, homepage, starred_at,
                            substr(COALESCE(readme, ''), 1, 2400), length(COALESCE(readme, ''))
                     FROM repos WHERE id = ?1",
                    [id],
                    |r| {
                        Ok(json!({
                            "kind": "repo",
                            "description": r.get::<_, Option<String>>(0)?,
                            "topics": r.get::<_, Option<String>>(1)?,
                            "homepage": r.get::<_, Option<String>>(2)?,
                            "starred_at": r.get::<_, Option<String>>(3)?,
                            "readme": r.get::<_, String>(4)?,
                            "readme_clipped": r.get::<_, i64>(5)? > 2400,
                        }))
                    },
                )
                .map_err(err_str)?;
            Ok(row)
        }
        _ => Ok(json!({ "kind": "none" })),
    }
}

/// A video's indexed shots for the preview pane, in order (at most 60).
pub(crate) fn shots_json(conn: &magpie_core::rusqlite::Connection, file_id: i64) -> Result<Vec<serde_json::Value>> {
    let mut stmt = conn.prepare(
        "SELECT start_ms, end_ms, ts_ms, thumb FROM video_shots
         WHERE file_id = ?1 ORDER BY start_ms LIMIT 60",
    )?;
    let shots = stmt
        .query_map([file_id], |r| {
            Ok(json!({
                "start_ms": r.get::<_, i64>(0)?,
                "end_ms": r.get::<_, i64>(1)?,
                "ts_ms": r.get::<_, i64>(2)?,
                "thumb": r.get::<_, Option<String>>(3)?,
            }))
        })?
        .collect::<std::result::Result<Vec<_>, _>>()?;
    Ok(shots)
}

/// Decode settings and the known duration (0 = unknown) for a poster frame.
pub(crate) fn video_poster_inputs(
    conn: &magpie_core::rusqlite::Connection,
    file_id: i64,
) -> (magpie_core::videos::DecodeOpts, i64) {
    let duration = conn
        .query_row("SELECT duration_ms FROM video_index WHERE file_id = ?1", [file_id], |r| {
            r.get::<_, i64>(0)
        })
        .unwrap_or(0);
    (decode_opts_from_meta(conn), duration)
}

/// Width of a poster frame, the same as the large image preview.
pub(crate) const POSTER_WIDTH: u32 = 560;

/// One frame of a video for the preview pane, when an ffmpeg is already at
/// hand (on PATH or unpacked by an earlier video pass). A preview never
/// starts the ffmpeg download: that stays with the video index. Without one,
/// or when the file will not decode, the pane falls back to file details.
pub(crate) async fn video_poster(
    model_dir: &Path,
    path: String,
    decode: magpie_core::videos::DecodeOpts,
    duration_ms: i64,
) -> serde_json::Value {
    let model_dir = model_dir.to_path_buf();
    let frame = tokio::task::spawn_blocking(move || -> Option<String> {
        if !magpie_core::videos::ffmpeg_available(&model_dir) {
            return None;
        }
        magpie_core::videos::poster_b64(&path, duration_ms, decode, POSTER_WIDTH)
            .map_err(|e| log::info!("no poster frame for a video: {e}"))
            .ok()
    })
    .await
    .ok()
    .flatten();
    match frame {
        Some(b64) => json!({ "kind": "image", "image": b64 }),
        None => json!({ "kind": "none" }),
    }
}

// ---------- settings ----------

/// Convert an indexed PDF to Markdown (every page, in order). Scanned pages
/// are read by the OCR engine when the user has it on; otherwise they are
/// marked. Blocking work, off the main thread.
pub(crate) async fn pdf_markdown_of(state: &AppState, path: &str) -> Result<String, String> {
    let allowed = {
        let conn = state.db.lock().await;
        files::path_is_allowed(&conn, path).map_err(err_str)?
    };
    if !allowed {
        return Err("path is outside indexed folders".into());
    }
    if !path.to_lowercase().ends_with(".pdf") {
        return Err("not a PDF".into());
    }
    let ocr = state.ocr.clone();
    let path = path.to_string();
    tokio::task::spawn_blocking(move || {
        files::pdf_to_markdown(Path::new(&path), &mut |img| {
            ocr.lock().unwrap().as_mut().and_then(|e| e.extract_text(img).ok())
        })
    })
    .await
    .map_err(err_str)?
    .map_err(err_str)
}

/// "Copy as Markdown" on a PDF row: the converted text.
#[tauri::command]
pub(crate) async fn pdf_markdown(state: State<'_, AppState>, path: String) -> Result<String, String> {
    pdf_markdown_of(&state, &path).await
}

/// "Save as Markdown…" on a PDF row: convert and write to `dest`, a path the
/// user picked in the save dialog. Only `.md` files are written. Returns the
/// number of characters written.
#[tauri::command]
pub(crate) async fn save_pdf_markdown(state: State<'_, AppState>, path: String, dest: String) -> Result<usize, String> {
    let lower = dest.to_lowercase();
    if !(lower.ends_with(".md") || lower.ends_with(".markdown")) {
        return Err("save as a .md file".into());
    }
    let md = pdf_markdown_of(&state, &path).await?;
    std::fs::write(&dest, &md).map_err(err_str)?;
    Ok(md.chars().count())
}

/// Seek arguments for known players, by executable stem. Pure — unit tested.
/// macOS opens videos with the default app and never seeks, so there it is
/// only exercised by the tests.
#[cfg_attr(target_os = "macos", allow(dead_code))]
pub(crate) fn player_seek_args(exe_stem: &str, path: &str, ts_ms: i64) -> Option<Vec<String>> {
    let secs = ts_ms as f64 / 1000.0;
    let (h, rem) = (ts_ms / 3_600_000, ts_ms % 3_600_000);
    let (m, s) = (rem / 60_000, (rem % 60_000) / 1000);
    match exe_stem.to_lowercase().as_str() {
        "vlc" => Some(vec![format!("--start-time={secs:.1}"), path.into()]),
        "mpv" | "iina" => Some(vec![format!("--start={secs:.1}"), path.into()]),
        st if st.starts_with("potplayer") => {
            Some(vec![path.into(), format!("/seek={h}:{m:02}:{s:02}")])
        }
        st if st.starts_with("mpc-hc") || st.starts_with("mpc-be") => {
            Some(vec![path.into(), "/start".into(), ts_ms.to_string()])
        }
        _ => None,
    }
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

/// Play a video at a timestamp with the SYSTEM DEFAULT player when it has a
/// seek interface (VLC / mpv / PotPlayer / MPC — resolved from the user's own
/// file association, never overriding their choice); otherwise a plain open.
#[tauri::command]
pub(crate) fn play_video(path: String, ts_ms: i64) -> Result<(), String> {
    #[cfg(target_os = "windows")]
    {
        let assoc = (|| -> Option<(String, Vec<String>)> {
            use winreg::enums::{HKEY_CLASSES_ROOT, HKEY_CURRENT_USER};
            use winreg::RegKey;
            let ext = std::path::Path::new(&path).extension()?.to_str()?.to_lowercase();
            let prog_id: String = RegKey::predef(HKEY_CURRENT_USER)
                .open_subkey(format!(
                    "Software\\Microsoft\\Windows\\CurrentVersion\\Explorer\\FileExts\\.{ext}\\UserChoice"
                ))
                .ok()?
                .get_value("ProgId")
                .ok()?;
            let cmd: String = RegKey::predef(HKEY_CLASSES_ROOT)
                .open_subkey(format!("{prog_id}\\shell\\open\\command"))
                .ok()?
                .get_value("")
                .ok()?;
            // first token: quoted or bare exe path
            let exe = if let Some(rest) = cmd.strip_prefix('"') {
                rest.split('"').next()?.to_string()
            } else {
                cmd.split_whitespace().next()?.to_string()
            };
            let stem = std::path::Path::new(&exe).file_stem()?.to_str()?.to_string();
            let args = player_seek_args(&stem, &path, ts_ms)?;
            Some((exe, args))
        })();
        if let Some((exe, args)) = assoc {
            return std::process::Command::new(exe)
                .args(args)
                .spawn()
                .map(|_| ())
                .map_err(err_str);
        }
    }
    #[cfg(all(unix, not(target_os = "macos")))]
    {
        let desktop = std::process::Command::new("xdg-mime")
            .args(["query", "default", "video/mp4"])
            .output()
            .ok()
            .map(|o| String::from_utf8_lossy(&o.stdout).to_lowercase())
            .unwrap_or_default();
        for player in ["mpv", "vlc"] {
            if desktop.contains(player) {
                if let Some(args) = player_seek_args(player, &path, ts_ms) {
                    if std::process::Command::new(player).args(&args).spawn().is_ok() {
                        return Ok(());
                    }
                }
            }
        }
    }
    // macOS and unknown players: plain open with the default app (no seek —
    // stock players expose no public jump interface)
    let _ = ts_ms;
    open_default(Path::new(&path), "a video")
}

