//! The Recycle Bin scope of Local Files (see `magpie_core::recycle`): search
//! what was deleted by name and original folder, put it back, delete it for
//! good, preview it where it lies. Nothing about the bin is stored.

use crate::*;
use magpie_core::recycle::{self, BinItem, Reach};

/// Results per search, as `search_local` defaults to.
const BIN_LIMIT: usize = 30;
/// macOS: System Settings > Privacy & Security > Full Disk Access.
const FULL_DISK_ACCESS_SETTINGS: &str = "x-apple.systempreferences:com.apple.preference.security?Privacy_AllFiles";

/// One bin row: what the palette shows (name, where it was, when deleted,
/// type, size) and the id that restores or purges it.
fn hit_json(it: &BinItem) -> serde_json::Value {
    let meta = std::fs::symlink_metadata(&it.stored).ok();
    let is_dir = meta.as_ref().is_some_and(|m| m.is_dir());
    let size = meta.filter(|m| m.is_file()).map(|m| m.len());
    let ext = (!is_dir)
        .then(|| Path::new(&it.name).extension().map(|e| e.to_string_lossy().to_lowercase()))
        .flatten();
    json!({
        "kind": "bin",
        "id": it.id,
        "name": it.name,
        "original_dir": it.original_dir,
        "deleted": it.deleted,
        "size": size,
        "is_dir": is_dir,
        "ext": ext,
    })
}

/// The bin's items matching `query`, best first; with no query, the most
/// recently deleted first. `fresh` reads the bin again (the palette asks for
/// it when the scope is entered); otherwise a listing up to 10 s old serves.
/// `no_access` is true on macOS without Full Disk Access.
#[tauri::command(async)]
pub(crate) fn search_bin(query: String, fresh: Option<bool>) -> Result<serde_json::Value, String> {
    let items = match recycle::cached(fresh.unwrap_or(false), Reach::Every) {
        Ok(items) => items,
        Err(e) if recycle::is_no_access(&e) => return Ok(json!({ "no_access": true, "hits": [] })),
        Err(e) => return Err(err_str(e)),
    };
    let hits: Vec<serde_json::Value> = if query.trim().is_empty() {
        let mut newest: Vec<&BinItem> = items.iter().collect();
        newest.sort_by(|a, b| b.deleted.cmp(&a.deleted).then(a.name.cmp(&b.name)));
        newest.into_iter().take(BIN_LIMIT).map(hit_json).collect()
    } else {
        recycle::search(&items, &query, BIN_LIMIT).into_iter().map(|(i, _)| hit_json(&items[i])).collect()
    };
    Ok(json!({ "no_access": false, "hits": hits }))
}

/// How many bin items match `query`, for the hint under the "all" results.
/// 0 when the bin cannot be read: the hint then stays away.
#[tauri::command(async)]
pub(crate) fn bin_count(query: String) -> usize {
    if query.trim().is_empty() {
        return 0;
    }
    // the home bin only: on macOS, other disks are read when the bin itself is searched
    recycle::cached(false, Reach::Home).map_or(0, |items| recycle::search(&items, &query, usize::MAX).len())
}

/// Put an item back where it was, or into `to_dir`; a taken name becomes
/// "name (2)". Returns the folder and the name it now has, whether it was
/// renamed, and whether a copy stayed in the bin (or `dry_run` alone).
#[tauri::command(async)]
pub(crate) fn restore_bin(id: String, to_dir: Option<String>) -> Result<serde_json::Value, String> {
    if open_dry_run() {
        return Ok(json!({ "dry_run": format!("dry run: restore {id}") }));
    }
    let to = to_dir.as_deref().map(Path::new);
    let r = recycle::restore(&id, to).map_err(err_str)?;
    log::info!("restored an item from the bin");
    let part = |p: Option<&std::ffi::OsStr>| p.map(|s| s.to_string_lossy().into_owned());
    Ok(json!({
        "path": r.path.to_string_lossy(),
        "dir": part(r.path.parent().map(Path::as_os_str)),
        "name": part(r.path.file_name()),
        "renamed": r.renamed,
        "left_in_bin": r.left_in_bin,
    }))
}

/// Delete an item for good (the palette asks twice first; the check is
/// repeated here so no caller can skip it).
#[tauri::command(async)]
pub(crate) fn purge_bin(id: String, confirmed: bool) -> Result<String, String> {
    if !confirmed {
        return Err("confirm first".into());
    }
    if open_dry_run() {
        return Ok(format!("dry run: purge {id}"));
    }
    recycle::purge(&id).map_err(err_str)?;
    log::info!("deleted an item from the bin for good");
    Ok(String::new())
}

/// The preview of an item where it lies in the bin: an image, a zip's file
/// list, or the text indexing would read. Only an id the bin holds is read.
#[tauri::command]
pub(crate) async fn preview_bin(id: String, query: Option<String>) -> Result<serde_json::Value, String> {
    tokio::task::spawn_blocking(move || {
        let items = recycle::cached(false, Reach::Every).map_err(err_str)?;
        let Some(it) = items.iter().find(|it| it.id == id) else {
            return Ok(json!({ "kind": "none" }));
        };
        let stored = Path::new(&it.stored);
        // a folder has no preview, and a link's target is outside the bin
        if std::fs::symlink_metadata(stored).map_or(true, |m| !m.is_file()) {
            return Ok(json!({ "kind": "none" }));
        }
        let ext = Path::new(&it.name).extension().map(|e| e.to_string_lossy().to_lowercase());
        if files::is_image_ext(ext.as_deref()) {
            let b64 = files::preview_b64_for(stored, super::preview::PREVIEW_IMAGE_SIDE);
            return Ok(json!({ "kind": "image", "image": b64 }));
        }
        if ext.as_deref() == Some("zip") {
            let Some(z) = files::zip_contents(stored, files::ARCHIVE_LIST_CAP) else {
                return Ok(json!({ "kind": "none" }));
            };
            let (text, head, tail) = super::preview::text_window(&z.names, query.as_deref(), true);
            return Ok(json!({
                "kind": "archive", "files": z.files, "encrypted": z.encrypted,
                "text": text, "clipped_head": head,
                "clipped_tail": tail || z.names.lines().count() < z.files,
            }));
        }
        let Some(text) = files::text_of_unindexed(stored).filter(|t| !t.is_empty()) else {
            return Ok(json!({ "kind": "none" }));
        };
        let (text, head, tail) = super::preview::text_window(&text, query.as_deref(), false);
        Ok(json!({ "kind": "text", "text": text, "clipped_head": head, "clipped_tail": tail }))
    })
    .await
    .map_err(err_str)?
}

/// Show the bin in the file manager.
#[tauri::command]
pub(crate) fn open_bin(app: AppHandle) -> Result<(), String> {
    if open_dry_run() {
        log::info!("dry run: open the bin");
        return Ok(());
    }
    #[cfg(windows)]
    let r = std::process::Command::new("explorer.exe")
        .arg("shell:RecycleBinFolder")
        .spawn()
        .map(drop)
        .map_err(err_str);
    #[cfg(target_os = "macos")]
    let r = match app.path().home_dir() {
        Ok(h) => open_default(&h.join(".Trash"), "the Trash"),
        Err(e) => Err(err_str(e)),
    };
    #[cfg(all(unix, not(target_os = "macos")))]
    let r = open_web(&app, "trash:///", "the Trash");
    #[cfg(not(any(windows, unix)))]
    let r: Result<(), String> = Err("no Recycle Bin on this system".into());
    if r.is_ok() {
        hide_palette(&app);
    }
    r
}

/// macOS: the Full Disk Access page, from the card the bin scope shows when
/// it cannot read the Trash.
#[tauri::command]
pub(crate) fn open_full_disk_access_settings(app: AppHandle) -> Result<(), String> {
    if open_dry_run() {
        log::info!("dry run: open {FULL_DISK_ACCESS_SETTINGS}");
        return Ok(());
    }
    open_web(&app, FULL_DISK_ACCESS_SETTINGS, "the Full Disk Access settings")
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The commands on the real bin, with a file of its own: a trashed file
    /// shows once the listing is forgotten (as `trash_path` does), the hint
    /// count follows the query, the preview reads it in the bin, a purge needs
    /// the confirmation, and a restore puts it back.
    /// Run: cargo test -p magpie bin::tests -- --ignored
    #[tokio::test]
    #[ignore = "moves a file of its own through the real Recycle Bin"]
    async fn the_commands_follow_the_bin() {
        // what an earlier failed run left: only this test's own names
        const PREFIX: &str = "magpie-bin-cmd-";
        for it in recycle::list(Reach::Every).unwrap().iter().filter(|i| i.name.starts_with(PREFIX)) {
            recycle::purge(&it.id).unwrap();
        }
        for d in std::fs::read_dir(std::env::temp_dir()).unwrap().flatten() {
            if d.file_name().to_string_lossy().starts_with(PREFIX) {
                std::fs::remove_dir_all(d.path()).unwrap();
            }
        }
        let tag = format!("{PREFIX}{}", std::process::id());
        let dir = std::env::temp_dir().join(&tag);
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join(format!("{tag}.txt"));
        std::fs::write(&path, "text read in the bin").unwrap();
        let hits = |r: &serde_json::Value| r["hits"].as_array().unwrap().clone();

        let before = search_bin(tag.clone(), Some(true)).unwrap();
        assert!(hits(&before).is_empty(), "nothing of ours in the bin yet");
        files::move_to_trash(&path.to_string_lossy()).unwrap();
        // the listing taken before is still served, to the scope and to the
        // hint alike: the file is not in it
        assert!(hits(&search_bin(tag.clone(), None).unwrap()).is_empty());
        if !cfg!(target_os = "macos") {
            assert_eq!(bin_count(tag.clone()), 0);
        }
        recycle::forget_listing();
        let found = hits(&search_bin(tag.clone(), None).unwrap());
        assert_eq!(found.len(), 1);
        let hit = &found[0];
        assert_eq!(hit["name"], format!("{tag}.txt"));
        assert_eq!(hit["original_dir"], dir.to_string_lossy().as_ref());
        assert_eq!(hit["size"], 20);
        assert_eq!(hit["is_dir"], false);
        assert_eq!(hit["ext"], "txt");
        assert_eq!(bin_count(tag.clone()), 1);
        assert_eq!(bin_count(format!("{tag}-nothing-like-it")), 0);
        let id = hit["id"].as_str().unwrap().to_string();

        let pv = preview_bin(id.clone(), Some("read".into())).await.unwrap();
        assert_eq!(pv["kind"], "text");
        assert!(pv["text"].as_str().unwrap().contains("text read in the bin"));
        assert_eq!(preview_bin("not an id".into(), None).await.unwrap()["kind"], "none");

        assert!(purge_bin(id.clone(), false).is_err(), "a purge needs the confirmation");
        assert!(restore_bin("not an id".into(), None).is_err());
        let back = restore_bin(id.clone(), None).unwrap();
        assert_eq!(Path::new(back["path"].as_str().unwrap()), path);
        assert_eq!(back["dir"], dir.to_string_lossy().as_ref());
        assert_eq!(back["name"], format!("{tag}.txt"));
        assert_eq!((back["renamed"].as_bool(), back["left_in_bin"].as_bool()), (Some(false), Some(false)));
        assert_eq!(std::fs::read_to_string(&path).unwrap(), "text read in the bin");
        assert!(hits(&search_bin(tag.clone(), None).unwrap()).is_empty(), "gone from the bin");
        std::fs::remove_dir_all(&dir).unwrap();
    }
}