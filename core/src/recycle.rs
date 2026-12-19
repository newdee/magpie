//! The Recycle Bin (macOS: Trash) as a search scope of Local Files: list what
//! is in it, match by name and original location, put an item back, delete
//! one for good. Never indexed and never stored: read fresh each time, so the
//! database keeps no trace of what the user deleted.
//!
//! Windows and Linux go through the `trash` crate (the shell's Recycle Bin;
//! freedesktop `Trash/info/*.trashinfo`). macOS has no listing API: the items
//! are read from `~/.Trash` (which needs Full Disk Access) and from
//! `.Trashes/<uid>` on other disks. Finder records can outlive an item.
//! Use them to detect conflicts with Magpie's deletion stamp, never as
//! independent proof of origin. Otherwise ask for a restore destination.

use anyhow::{bail, Result};
use std::path::{Path, PathBuf};

/// One item in the bin.
#[derive(Debug, Clone, PartialEq)]
pub struct BinItem {
    /// Opaque deletion identity, checked again before restore and purge.
    pub id: String,
    /// The name it had before it was deleted.
    pub name: String,
    /// The folder it was deleted from; None when that is not known (macOS:
    /// the item has no note from magpie, and Finder has not written its record
    /// yet or the record there is older than the item).
    pub original_dir: Option<String>,
    /// When it was deleted, unix seconds; 0 when unknown.
    pub deleted: i64,
    /// Where its content is now, inside the bin (for size and preview).
    pub stored: String,
}

/// Listing the bin needs a permission the app does not have (macOS: Full
/// Disk Access). The palette shows how to grant it instead of an error.
#[derive(Debug, thiserror::Error)]
#[error("magpie needs Full Disk Access to read the Trash")]
pub struct NoAccess;

pub fn is_no_access(e: &anyhow::Error) -> bool {
    e.downcast_ref::<NoAccess>().is_some()
}

/// Which bins a listing reads. macOS asks the user before an app first reads
/// a removable disk, so the Trashes on other disks are read only when the bin
/// itself is searched, never for the hint under the "all" scope. Windows and
/// Linux list every disk's bin either way.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Reach {
    /// macOS: `~/.Trash` only.
    Home,
    /// macOS: also `.Trashes/<uid>` on every other mounted disk.
    Every,
}

/// A bin path can be reused. Include the file identity and deletion metadata
/// so an action from an old search cannot target a subsequent occupant.
fn deletion_id(stored: &Path, deleted: i64, name: &str, parent: Option<&str>) -> Option<String> {
    use sha2::{Digest, Sha256};
    let meta = std::fs::symlink_metadata(stored).ok()?;
    #[cfg(unix)]
    let identity = {
        use std::os::unix::fs::MetadataExt;
        (meta.dev(), meta.ino(), meta.ctime(), meta.ctime_nsec())
    };
    #[cfg(not(unix))]
    let identity = (meta.created().ok()?, meta.modified().ok()?, meta.len());
    let fields = (stored.to_str()?, deleted, name, parent, identity);
    use base64::Engine;
    Some(base64::engine::general_purpose::URL_SAFE_NO_PAD.encode(Sha256::digest(format!("{fields:?}"))))
}

fn valid_name(name: &str) -> bool {
    !name.contains('\0') && Path::new(name).file_name() == Some(std::ffi::OsStr::new(name))
}

/// Everything in the bin, in no particular order.
pub fn list(reach: Reach) -> Result<Vec<BinItem>> {
    platform::list(reach)
}

/// How long a listing serves searches: listing goes through the shell on
/// Windows (139 ms for 31 items measured), too slow for every keystroke.
const CACHE_FOR: std::time::Duration = std::time::Duration::from_secs(10);

type Listing = (std::time::Instant, std::sync::Arc<Vec<BinItem>>);
/// One listing per [`slot`].
static CACHE: std::sync::Mutex<[Option<Listing>; 2]> = std::sync::Mutex::new([None, None]);

/// Only macOS lists more for [`Reach::Every`]; elsewhere both reaches are the
/// one listing, read once and counted the same by the hint and the scope.
fn slot(reach: Reach) -> usize {
    usize::from(cfg!(target_os = "macos") && reach == Reach::Every)
}

/// Bumped by [`forget_listing`]: a listing begun before it may miss what just
/// entered the bin, and is not kept.
static GENERATION: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
/// Held while the bin is listed (see [`cached_with`]), one per [`slot`]: a
/// slow disk in the [`Reach::Every`] listing never holds up the hint's.
static LISTING: [std::sync::Mutex<()>; 2] = [std::sync::Mutex::new(()), std::sync::Mutex::new(())];

/// The bin's items, from a listing at most [`CACHE_FOR`] old, or a fresh one
/// when `fresh`. A failed listing (no access) is never kept.
pub fn cached(fresh: bool, reach: Reach) -> Result<std::sync::Arc<Vec<BinItem>>> {
    cached_with(fresh, reach, || list(reach))
}

fn cached_with(
    fresh: bool,
    reach: Reach,
    lister: impl FnOnce() -> Result<Vec<BinItem>>,
) -> Result<std::sync::Arc<Vec<BinItem>>> {
    use std::sync::atomic::Ordering;
    let served = || -> Option<std::sync::Arc<Vec<BinItem>>> {
        let cache = CACHE.lock().unwrap_or_else(|e| e.into_inner());
        let (at, items) = cache[slot(reach)].as_ref()?;
        (at.elapsed() < CACHE_FOR).then(|| items.clone())
    };
    if !fresh {
        if let Some(items) = served() {
            return Ok(items);
        }
    }
    // one listing at a time: the shell lists about 0.6 ms per item (331 items
    // 190-250 ms measured), and every keystroke in "all" asks; a caller that
    // waited takes the listing just made
    let _one = LISTING[slot(reach)].lock().unwrap_or_else(|e| e.into_inner());
    let began = GENERATION.load(Ordering::SeqCst);
    if !fresh {
        if let Some(items) = served() {
            return Ok(items);
        }
    }
    let items = std::sync::Arc::new(lister()?);
    let mut cache = CACHE.lock().unwrap_or_else(|e| e.into_inner());
    // checked under the lock forget_listing takes too: no forget in between
    if GENERATION.load(Ordering::SeqCst) == began {
        cache[slot(reach)] = Some((std::time::Instant::now(), items.clone()));
    }
    Ok(items)
}

/// Forget the listings: something entered or left the bin.
pub fn forget_listing() {
    let mut cache = CACHE.lock().unwrap_or_else(|e| e.into_inner());
    GENERATION.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
    *cache = [None, None];
}

/// Score below every name match: the query is found only in the folder the
/// item was deleted from.
const PLACE_SCORE: f32 = 0.35;
/// Several words, each somewhere in the name (as folder search scores them).
const WORDS_SCORE: f32 = 0.5;

/// Indexes into `items` of those matching `query`, best first, with their
/// scores. The name matches as app and folder names do (whole, prefix, word
/// start, initials, anywhere, pinyin); failing that, the original folder
/// containing the query (or, with several words, every word somewhere in
/// the folder and name). Ties: the most recently deleted first.
pub fn search(items: &[BinItem], query: &str, limit: usize) -> Vec<(usize, f32)> {
    let q = query.trim().to_lowercase();
    if q.is_empty() {
        return Vec::new();
    }
    let words: Vec<&str> = q.split_whitespace().collect();
    let mut hits: Vec<(usize, f32)> = items
        .iter()
        .enumerate()
        .filter_map(|(i, it)| score(it, &q, &words).map(|s| (i, s)))
        .collect();
    hits.sort_by(|a, b| {
        b.1.total_cmp(&a.1)
            .then(items[b.0].deleted.cmp(&items[a.0].deleted))
            .then(items[a.0].name.cmp(&items[b.0].name))
    });
    hits.truncate(limit);
    hits
}

fn score(it: &BinItem, q: &str, words: &[&str]) -> Option<f32> {
    if let Some(s) = crate::apps::name_score(q, &it.name, true) {
        return Some(s);
    }
    let name = it.name.to_lowercase();
    if words.len() > 1 && words.iter().all(|w| name.contains(w)) {
        return Some(WORDS_SCORE);
    }
    let place = it.original_dir.as_deref()?.to_lowercase();
    let both = format!("{place} {name}");
    (place.contains(q) || (words.len() > 1 && words.iter().all(|w| both.contains(w)))).then_some(PLACE_SCORE)
}

/// Where a restore put the item.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Restored {
    pub path: PathBuf,
    /// The name it was to have, taken there: it came back as "name (2)".
    pub renamed: bool,
    /// What was left of it in the bin could not be removed (macOS and Linux,
    /// when it was copied across disks or linked out): a copy stays there.
    pub left_in_bin: bool,
}

/// Put an item back: into the folder it was deleted from, or into `to_dir`.
/// A missing folder is made again. When the name is taken there, the item
/// comes back as "name (2)" (then 3, ...) and nothing is overwritten.
pub fn restore(id: &str, to_dir: Option<&Path>) -> Result<Restored> {
    let r = platform::restore(id, to_dir);
    forget_listing();
    r
}

/// Delete an item for good.
pub fn purge(id: &str) -> Result<()> {
    let r = platform::purge(id);
    forget_listing();
    r
}

/// The first of `name`, `stem (2).ext`, `stem (3).ext`, ... that nothing in
/// `dir` is called (a broken link counts as taken).
fn free_name(dir: &Path, name: &str) -> String {
    let taken = |n: &str| std::fs::symlink_metadata(dir.join(n)).is_ok();
    if !taken(name) {
        return name.to_string();
    }
    let p = Path::new(name);
    let (stem, ext) = match (p.file_stem(), p.extension()) {
        // ".bashrc" has no extension: its stem is the whole name
        (Some(s), Some(e)) => (s.to_string_lossy().into_owned(), format!(".{}", e.to_string_lossy())),
        _ => (name.to_string(), String::new()),
    };
    (2..)
        .map(|n| format!("{stem} ({n}){ext}"))
        .find(|n| !taken(n))
        .expect("an unbounded range always finds a free name")
}

/// How many times a restore retries when the free name it picked is taken
/// by the time the move runs (another program wrote there meanwhile).
const RESTORE_TRIES: usize = 8;

#[cfg(any(windows, all(unix, not(target_os = "macos"))))]
mod platform {
    use super::*;
    use trash::os_limited;

    /// Every disk's bin, whatever the reach (no permission prompt here).
    pub fn list(_: Reach) -> Result<Vec<BinItem>> {
        Ok(crate_list()?.iter().filter_map(item_of).collect())
    }

    fn crate_list() -> Result<Vec<trash::TrashItem>> {
        Ok(os_limited::list()?)
    }

    fn item_of(t: &trash::TrashItem) -> Option<BinItem> {
        let stored = stored_path(t);
        let parent = t.original_parent.to_str()?;
        t.name.to_str()?;
        let name = true_name(t, &stored);
        let deleted = t.time_deleted.max(0);
        Some(BinItem {
            id: deletion_id(&stored, deleted, &name, Some(parent))?,
            name,
            original_dir: Some(parent.into()),
            deleted,
            stored: stored.to_str()?.into(),
        })
    }

    /// The name the item had. On Windows the crate gives the shell's display
    /// name, which drops the extension when Explorer hides known ones, and a
    /// restore under it would lose the extension for good; the `$I` record
    /// beside the item holds the real original path.
    #[cfg(windows)]
    fn true_name(t: &trash::TrashItem, stored: &Path) -> String {
        let name = stored.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
        let record = name.strip_prefix("$R").map(|rest| stored.with_file_name(format!("$I{rest}")));
        record
            .and_then(|r| std::fs::read(r).ok())
            .and_then(|b| super::windows_record::original_path(&b))
            .and_then(|p| p.file_name().map(|n| n.to_string_lossy().into_owned()))
            .unwrap_or_else(|| t.name.to_string_lossy().into_owned())
    }

    #[cfg(not(windows))]
    fn true_name(t: &trash::TrashItem, _: &Path) -> String {
        t.name.to_string_lossy().into_owned()
    }

    /// Windows: the parsing name is the item's own path in `$Recycle.Bin`.
    #[cfg(windows)]
    fn stored_path(t: &trash::TrashItem) -> PathBuf {
        PathBuf::from(&t.id)
    }

    /// Linux: `<trash>/info/<x>.trashinfo` describes `<trash>/files/<x>`.
    #[cfg(not(windows))]
    fn stored_path(t: &trash::TrashItem) -> PathBuf {
        let info = Path::new(&t.id);
        let trash = info.parent().and_then(Path::parent).unwrap_or(Path::new(""));
        trash.join("files").join(info.file_stem().unwrap_or_default())
    }

    /// The listed item with this id: an id the bin does not hold is refused,
    /// so a caller can never name an arbitrary file.
    fn find(id: &str) -> Result<trash::TrashItem> {
        match crate_list()?.into_iter().find(|t| item_of(t).is_some_and(|it| it.id == id)) {
            Some(t) => Ok(t),
            None => bail!("it is no longer in the Recycle Bin"),
        }
    }

    /// Windows: the shell moves it (across drives too) and drops the `$I`
    /// record.
    #[cfg(windows)]
    pub fn restore(id: &str, to_dir: Option<&Path>) -> Result<Restored> {
        let mut item = find(id)?;
        let dir = to_dir.map(Path::to_path_buf).unwrap_or_else(|| item.original_parent.clone());
        // the shell cannot move into a folder that is gone
        std::fs::create_dir_all(&dir)?;
        // the real name, not the display name (see true_name): the move
        // renames the item to exactly this
        let stored = stored_path(&item);
        let name = true_name(&item, &stored);
        anyhow::ensure!(valid_name(&name), "invalid restore name");
        for _ in 0..RESTORE_TRIES {
            let free = free_name(&dir, &name);
            find(id)?;
            item.original_parent = dir.clone();
            item.name = free.clone().into();
            match os_limited::restore_all([item.clone()]) {
                Ok(()) => {
                    let path = dir.join(free.as_str());
                    ensure_gone(&stored)?;
                    std::fs::symlink_metadata(&path)?;
                    return Ok(Restored { renamed: free != name, path, left_in_bin: false });
                }
                Err(trash::Error::RestoreCollision { .. }) => continue,
                Err(e) => return Err(e.into()),
            }
        }
        bail!("every free name in {} was taken while restoring", dir.display())
    }

    /// Linux: moved like on macOS (the crate's own restore is a bare rename,
    /// which fails into a folder on another disk), then the `.trashinfo`
    /// record goes, as the crate would remove it.
    #[cfg(not(windows))]
    pub fn restore(id: &str, to_dir: Option<&Path>) -> Result<Restored> {
        let item = find(id)?;
        let dir = to_dir.map(Path::to_path_buf).unwrap_or_else(|| item.original_parent.clone());
        let stored = stored_path(&item);
        let name = true_name(&item, &stored);
        let (path, left_in_bin) = super::move_back(&stored, &dir, &name)?;
        if !left_in_bin {
            if let Err(e) = std::fs::remove_file(&item.id) {
                // the item is back; only a stale entry stays in the listing
                log::warn!("restored, but its trash record stayed: {e}");
            }
        }
        Ok(Restored { renamed: path.file_name() != Some(std::ffi::OsStr::new(&name)), path, left_in_bin })
    }

    #[cfg(windows)]
    pub fn purge(id: &str) -> Result<()> {
        let item = find(id)?;
        let stored = stored_path(&item);
        os_limited::purge_all([item])?;
        ensure_gone(&stored)
    }

    #[cfg(windows)]
    fn ensure_gone(path: &Path) -> Result<()> {
        match std::fs::symlink_metadata(path) {
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(()),
            Err(e) => Err(e.into()),
            Ok(_) => bail!("the shell left the item in the Recycle Bin"),
        }
    }

    /// Linux: the item (a folder without write permission too, see
    /// [`super::remove_tree`]), then its `.trashinfo` record only on success.
    #[cfg(not(windows))]
    pub fn purge(id: &str) -> Result<()> {
        let item = find(id)?;
        super::purge_selected(&stored_path(&item), || find(id).map(drop))?;
        std::fs::remove_file(&item.id)?;
        Ok(())
    }
}

/// macOS: whether a put-back record, in a `.DS_Store` last written at
/// `written`, can describe an item that entered the Trash at `changed` (both
/// seconds and nanoseconds). Finder writes the record after the move, never
/// before; an older record is about an earlier item of the same name.
#[cfg_attr(not(any(target_os = "macos", test)), allow(dead_code))]
fn record_applies(changed: (i64, i64), written: (i64, i64)) -> bool {
    changed <= written
}

/// macOS: magpie's own note of where an item it deletes came from, kept on
/// the item itself (an extended attribute), so the Trash scope knows at once;
/// Finder's record comes only when it next saves the Trash's `.DS_Store`. The
/// database keeps nothing. The note stays on the item until magpie puts it
/// back or it is deleted for good; one put back by Finder or dragged out keeps
/// it, hence the time limit in [`stamp_applies`].
/// Value: version, unix seconds when written, folder, name; NUL-separated
/// (no path holds a NUL).
#[cfg_attr(not(target_os = "macos"), allow(dead_code))]
const STAMP: &str = "com.dfine.magpie.putback";
#[cfg_attr(not(any(target_os = "macos", test)), allow(dead_code))]
const STAMP_VERSION: &str = "1";
/// A stamp counts when the item entered the Trash at most this long after it
/// was written (seconds; magpie moves it right after). Later, something else
/// put the item back and it was deleted again since, from wherever it was
/// then: Finder's record is the one about that.
#[cfg_attr(not(any(target_os = "macos", test)), allow(dead_code))]
const STAMP_FOR: i64 = 60;

#[cfg_attr(not(any(target_os = "macos", test)), allow(dead_code))]
#[derive(Debug, Clone, PartialEq, Eq)]
struct Stamp {
    at: i64,
    dir: String,
    name: String,
}

#[cfg_attr(not(any(target_os = "macos", test)), allow(dead_code))]
fn stamp_bytes(at: i64, dir: &str, name: &str) -> Vec<u8> {
    [STAMP_VERSION, &at.to_string(), dir, name].join("\0").into_bytes()
}

#[cfg_attr(not(any(target_os = "macos", test)), allow(dead_code))]
fn parse_stamp(b: &[u8]) -> Option<Stamp> {
    let s = std::str::from_utf8(b).ok()?;
    let mut parts = s.split('\0');
    if parts.next()? != STAMP_VERSION {
        return None;
    }
    let at = parts.next()?.parse().ok()?;
    let dir = parts.next()?.to_string();
    let name = parts.next()?.to_string();
    (parts.next().is_none() && !dir.is_empty() && !name.is_empty()).then_some(Stamp { at, dir, name })
}

/// Whether a stamp written at `at` describes an item that entered the Trash
/// at `changed` (both unix seconds). `at` comes from the disk, which anyone
/// may have written: no overflow on any value.
#[cfg_attr(not(any(target_os = "macos", test)), allow(dead_code))]
fn stamp_applies(at: i64, changed: i64) -> bool {
    (0..=STAMP_FOR).contains(&changed.saturating_sub(at))
}

/// macOS: whether the disk keeps a change time for the item (seconds,
/// nanoseconds). Moving an item into the Trash sets its change time past its
/// modification time; FAT and exFAT keep none and report the modification
/// time for both (seen on macOS 27). Without it, neither Finder's record nor
/// magpie's note can be told apart from an older item's, and the deletion
/// time is not known.
#[cfg_attr(not(any(target_os = "macos", test)), allow(dead_code))]
fn has_change_time(changed: (i64, i64), modified: (i64, i64)) -> bool {
    changed != modified
}

/// macOS: note on `path` where it is now, just before magpie moves it to the
/// Trash (see [`STAMP`]). Elsewhere the bin records it itself: nothing to do.
pub fn stamp_origin(path: &Path) -> Result<()> {
    #[cfg(target_os = "macos")]
    {
        let (Some(dir), Some(name)) = (path.parent(), path.file_name()) else {
            bail!("no folder or name to note");
        };
        let now = chrono::Utc::now().timestamp();
        xattr::set(path, STAMP, &stamp_bytes(now, &dir.to_string_lossy(), &name.to_string_lossy()))?;
    }
    #[cfg(not(target_os = "macos"))]
    let _ = path;
    Ok(())
}

/// macOS: remove magpie's note from `path` (see [`STAMP`]), once it is back
/// out of the Trash or never went in. Elsewhere there is none.
pub fn drop_stamp(path: &Path) {
    #[cfg(target_os = "macos")]
    if xattr::get(path, STAMP).ok().flatten().is_some() {
        if let Err(e) = xattr::remove(path, STAMP) {
            log::warn!("magpie's put-back note stayed on an item: {e}");
        }
    }
    #[cfg(not(target_os = "macos"))]
    let _ = path;
}

/// Move a bin item out to `dir`, under `name` or the next free "name (2)".
/// The folder is made if it is gone, and removed again (what of it was made
/// and is still empty) when the move fails. Returns where it went and
/// whether a copy stayed in the bin (see [`drop_original`]).
#[cfg(unix)]
fn move_back(stored: &Path, dir: &Path, name: &str) -> Result<(PathBuf, bool)> {
    anyhow::ensure!(valid_name(name), "invalid restore name");
    // deepest first: the folders this call makes
    let made: Vec<PathBuf> = dir
        .ancestors()
        .take_while(|a| std::fs::symlink_metadata(a).is_err_and(|e| e.kind() == std::io::ErrorKind::NotFound))
        .map(Path::to_path_buf)
        .collect();
    std::fs::create_dir_all(dir)?;
    let r = move_into(stored, dir, name);
    if r.is_err() {
        for d in &made {
            let _ = std::fs::remove_dir(d); // only an empty one goes
        }
    }
    r
}

#[cfg(unix)]
fn move_into(stored: &Path, dir: &Path, name: &str) -> Result<(PathBuf, bool)> {
    for _ in 0..RESTORE_TRIES {
        let target = dir.join(free_name(dir, name));
        match move_item(stored, &target) {
            Ok(left) => return Ok((target, left)),
            // another program took the name since free_name looked
            Err(e) if is_taken(&e) => continue,
            Err(e) if is_kind(&e, std::io::ErrorKind::CrossesDevices) => return copy_across(stored, dir, name),
            Err(e) => return Err(e),
        }
    }
    bail!("every free name in {} was taken while restoring", dir.display())
}

#[cfg(unix)]
fn is_kind(e: &anyhow::Error, kind: std::io::ErrorKind) -> bool {
    e.downcast_ref::<std::io::Error>().is_some_and(|e| e.kind() == kind)
}

/// The move failed because something is at the target now.
#[cfg(unix)]
fn is_taken(e: &anyhow::Error) -> bool {
    use std::io::ErrorKind::{AlreadyExists, DirectoryNotEmpty, IsADirectory, NotADirectory};
    e.downcast_ref::<std::io::Error>()
        .is_some_and(|e| matches!(e.kind(), AlreadyExists | DirectoryNotEmpty | IsADirectory | NotADirectory))
}

/// Move without overwriting; returns whether a copy stayed in the bin.
/// First the system's rename that fails when the name is taken (one step,
/// for files, folders and links alike). Where the disk does not offer it: a
/// file is linked under the new name (which fails when the name is taken)
/// and unlinked from the bin. Otherwise fail closed rather than replacing
/// an entry created after the destination check.
#[cfg(unix)]
fn move_item(from: &Path, to: &Path) -> Result<bool> {
    use std::io::ErrorKind::AlreadyExists;
    match rename_no_replace(from, to) {
        Ok(()) => return Ok(false),
        Err(e) if !no_such_rename(&e) => return Err(e.into()),
        Err(_) => {}
    }
    if std::fs::symlink_metadata(from)?.is_file() {
        match std::fs::hard_link(from, to) {
            Ok(()) => return Ok(drop_original(from)),
            Err(e) if matches!(e.kind(), AlreadyExists | std::io::ErrorKind::CrossesDevices) => return Err(e.into()),
            Err(_) => {} // no links on this disk
        }
    }
    bail!("this filesystem cannot restore without risking an overwrite")
}

/// `rename` that fails with `AlreadyExists` instead of replacing: macOS
/// `renamex_np(RENAME_EXCL)`, Linux `renameat2(RENAME_NOREPLACE)` (as a system
/// call: no newer C library needed).
#[cfg(any(target_os = "macos", target_os = "linux"))]
fn rename_no_replace(from: &Path, to: &Path) -> std::io::Result<()> {
    use std::os::unix::ffi::OsStrExt;
    let c = |p: &Path| {
        std::ffi::CString::new(p.as_os_str().as_bytes())
            .map_err(|e| std::io::Error::new(std::io::ErrorKind::InvalidInput, e))
    };
    let (f, t) = (c(from)?, c(to)?);
    // SAFETY: both are NUL-terminated paths that outlive the call
    #[cfg(target_os = "macos")]
    let r = unsafe { libc::renamex_np(f.as_ptr(), t.as_ptr(), libc::RENAME_EXCL) };
    #[cfg(target_os = "linux")]
    let r = unsafe {
        libc::syscall(
            libc::SYS_renameat2,
            libc::AT_FDCWD,
            f.as_ptr(),
            libc::AT_FDCWD,
            t.as_ptr(),
            libc::RENAME_NOREPLACE,
        )
    };
    if r == 0 {
        Ok(())
    } else {
        Err(std::io::Error::last_os_error())
    }
}

/// Other systems: not offered (see [`no_such_rename`]).
#[cfg(all(unix, not(any(target_os = "macos", target_os = "linux"))))]
fn rename_no_replace(_: &Path, _: &Path) -> std::io::Result<()> {
    Err(std::io::Error::from_raw_os_error(libc::ENOSYS))
}

/// The disk or the system does not offer the no-replace rename.
#[cfg(unix)]
fn no_such_rename(e: &std::io::Error) -> bool {
    e.raw_os_error()
        .is_some_and(|c| [libc::EINVAL, libc::ENOTSUP, libc::EOPNOTSUPP, libc::ENOSYS].contains(&c))
}

/// Copy first so a failed final placement leaves the original retryable.
#[cfg(unix)]
fn copy_across(from: &Path, dir: &Path, name: &str) -> Result<(PathBuf, bool)> {
    copy_then_place(from, dir, name, move_into)
}

#[cfg(unix)]
fn copy_then_place(
    from: &Path,
    dir: &Path,
    name: &str,
    place: impl FnOnce(&Path, &Path, &str) -> Result<(PathBuf, bool)>,
) -> Result<(PathBuf, bool)> {
    use std::os::unix::fs::{DirBuilderExt, MetadataExt};
    use std::sync::atomic::{AtomicU64, Ordering};
    static NEXT: AtomicU64 = AtomicU64::new(0);
    let source = std::fs::symlink_metadata(from)?;
    let stage = (0..RESTORE_TRIES)
        .map(|_| dir.join(format!(".magpie-restore-{}-{}", std::process::id(), NEXT.fetch_add(1, Ordering::Relaxed))))
        .find(|s| std::fs::DirBuilder::new().mode(0o700).create(s).is_ok())
        .ok_or_else(|| anyhow::anyhow!("cannot stage a restore in {}", dir.display()))?;
    let staged = stage.join(name);
    let result = (|| -> Result<PathBuf> {
        let out = std::process::Command::new("/bin/cp").arg("-a").arg(from).arg(&staged).output()?;
        if !out.status.success() {
            bail!("copy failed ({})", String::from_utf8_lossy(&out.stderr).trim());
        }
        Ok(place(&staged, dir, name)?.0)
    })();
    let path = match result {
        Ok(path) => path,
        Err(error) => {
            if let Err(e) = remove_tree(&stage) {
                bail!("{error}; failed to clean {}: {e}", stage.display());
            }
            return Err(error);
        }
    };
    if let Err(e) = remove_tree(&stage) {
        log::warn!("restore stage retained at {}: {e}", stage.display());
    }
    // Recheck the pre-copy identity before claiming the source. The claim
    // also checks the inode after rename, closing the lookup/removal race.
    let cleanup = purge_selected(from, || {
        let now = std::fs::symlink_metadata(from)?;
        anyhow::ensure!(
            (source.dev(), source.ino(), source.ctime(), source.ctime_nsec())
                == (now.dev(), now.ino(), now.ctime(), now.ctime_nsec()),
            "source changed during restore"
        );
        Ok(())
    });
    if let Err(e) = cleanup {
        log::warn!("restored but could not remove the bin source: {e}");
        return Ok((path, true));
    }
    Ok((path, false))
}

/// The item is back in full. Returns true when what is left of the original
/// (all of it, or part of a folder) stays in the bin: not worth failing the
/// restore for, as a retry would make a second copy; the palette says so.
#[cfg(unix)]
fn drop_original(from: &Path) -> bool {
    match remove_tree(from) {
        Ok(()) => false,
        Err(e) => {
            log::warn!("restored, but a copy stayed in the bin: {e}");
            true
        }
    }
}

/// Claim the entry before recursive removal. A file manager may reuse the
/// old path between validation and rename. Never remove a replacement.
#[cfg(unix)]
fn purge_selected(path: &Path, revalidate: impl FnOnce() -> Result<()>) -> Result<()> {
    use std::os::unix::fs::{DirBuilderExt, MetadataExt};
    let before = std::fs::symlink_metadata(path)?;
    revalidate()?;
    let parent = path.parent().ok_or_else(|| anyhow::anyhow!("missing trash directory"))?;
    let stage = (0..RESTORE_TRIES)
        .map(|n| parent.join(format!(".magpie-purge-{}-{n}", std::process::id())))
        .find(|dir| std::fs::DirBuilder::new().mode(0o700).create(dir).is_ok())
        .ok_or_else(|| anyhow::anyhow!("cannot reserve a private purge directory"))?;
    let claimed = stage.join("item");
    let result = (|| -> Result<()> {
        rename_no_replace(path, &claimed)?;
        let removal = (|| -> Result<()> {
            let after = std::fs::symlink_metadata(&claimed)?;
            anyhow::ensure!(
                (before.dev(), before.ino()) == (after.dev(), after.ino()),
                "the selected trash item changed"
            );
            remove_tree(&claimed)
        })();
        if let Err(error) = removal {
            rename_no_replace(&claimed, path).map_err(|e| {
                anyhow::anyhow!("{error}; could not return the item from {}: {e}", stage.display())
            })?;
            return Err(error);
        }
        Ok(())
    })();
    if let Err(e) = std::fs::remove_dir(&stage) {
        log::warn!("could not remove purge staging directory: {e}");
    }
    result
}

/// Remove a file, a link or a folder with everything in it. A folder without
/// write permission (a Go module cache, `chmod -R a-w`) is made writable for
/// its owner first, as Finder and the shell's bin do when they empty it; one
/// the user does not own fails as before.
#[cfg(unix)]
fn remove_tree(p: &Path) -> Result<()> {
    if !std::fs::symlink_metadata(p)?.is_dir() {
        std::fs::remove_file(p)?;
        return Ok(());
    }
    match std::fs::remove_dir_all(p) {
        Err(e) if e.kind() == std::io::ErrorKind::PermissionDenied => {
            open_folders(p)?;
            std::fs::remove_dir_all(p)?;
        }
        r => r?,
    }
    Ok(())
}

/// Give the owner read, write and search permission on every folder under
/// `p` (links are not followed).
#[cfg(unix)]
fn open_folders(p: &Path) -> Result<()> {
    use std::os::unix::fs::PermissionsExt;
    const OWNER_ALL: u32 = 0o700;
    let meta = std::fs::symlink_metadata(p)?;
    if !meta.is_dir() {
        return Ok(());
    }
    let mode = meta.permissions().mode();
    if mode & OWNER_ALL != OWNER_ALL {
        std::fs::set_permissions(p, std::fs::Permissions::from_mode(mode | OWNER_ALL))?;
    }
    for entry in std::fs::read_dir(p)? {
        open_folders(&entry?.path())?;
    }
    Ok(())
}

#[cfg(target_os = "macos")]
mod platform {
    use super::*;
    use std::os::unix::fs::MetadataExt;

    /// Where other disks are mounted.
    const VOLUMES: &str = "/Volumes";

    /// The Trashes to read, each with the folder its put-back records are
    /// relative to: `~/.Trash` (the startup disk, root `/`), and with
    /// [`Reach::Every`] `.Trashes/<uid>` at the root of every other mounted
    /// disk, where Finder puts what is deleted there.
    fn trashes(reach: Reach) -> Result<Vec<(PathBuf, String)>> {
        let Some(home) = dirs::home_dir() else {
            bail!("no home folder");
        };
        let mut out = vec![(home.join(".Trash"), "/".to_string())];
        if reach == Reach::Every {
            let uid = std::fs::metadata(&home)?.uid();
            for vol in std::fs::read_dir(VOLUMES).into_iter().flatten().flatten() {
                // the startup disk is listed there too, as a link to /
                if vol.file_type().is_ok_and(|t| t.is_symlink()) {
                    continue;
                }
                let root = vol.path();
                out.push((root.join(".Trashes").join(uid.to_string()), root.to_string_lossy().into_owned()));
            }
        }
        Ok(out)
    }

    /// The home Trash decides access: unreadable, it is [`NoAccess`]. Another
    /// disk's Trash that cannot be read (none there, a disk not allowed) is
    /// skipped.
    pub fn list(reach: Reach) -> Result<Vec<BinItem>> {
        let mut out = Vec::new();
        for (i, (trash, root)) in trashes(reach)?.into_iter().enumerate() {
            match std::fs::read_dir(&trash) {
                Ok(read) => list_one(&trash, &root, read, &mut out),
                Err(e) if i == 0 && e.kind() == std::io::ErrorKind::PermissionDenied => return Err(NoAccess.into()),
                Err(e) if i == 0 && e.kind() != std::io::ErrorKind::NotFound => return Err(e.into()),
                Err(_) => {}
            }
        }
        Ok(out)
    }

    pub(super) fn list_one(trash: &Path, root: &str, read: std::fs::ReadDir, out: &mut Vec<BinItem>) {
        // a Trash without put-back records lists by name alone
        let ds = trash.join(".DS_Store");
        let written = std::fs::metadata(&ds).ok().map(|m| (m.mtime(), m.mtime_nsec()));
        let put_back = std::fs::read(&ds)
            .ok()
            .map(|b| super::ds_store::put_back(&b, root))
            .unwrap_or_default();
        let entries: Vec<std::fs::DirEntry> = read.flatten().collect();
        let names: std::collections::HashSet<String> =
            entries.iter().map(|e| e.file_name().to_string_lossy().into_owned()).collect();
        for entry in entries {
            let stored_name = entry.file_name().to_string_lossy().into_owned();
            // FAT and exFAT keep an item's extended attributes in a "._name"
            // file beside it, which a listing shows: not an item of its own
            let companion = stored_name.strip_prefix("._").is_some_and(|n| names.contains(n))
                && entry.file_type().is_ok_and(|t| t.is_file())
                && std::fs::File::open(entry.path()).is_ok_and(|mut f| {
                    use std::io::Read;
                    let mut magic = [0; 4];
                    f.read_exact(&mut magic).is_ok() && magic == [0, 5, 22, 7]
                });
            if stored_name == ".DS_Store" || companion {
                continue;
            }
            // moving into the Trash changes the status time, not the others;
            // a disk that keeps none (see has_change_time) dates nothing
            let changed = entry
                .metadata()
                .ok()
                .map(|m| ((m.ctime(), m.ctime_nsec()), (m.mtime(), m.mtime_nsec())))
                .filter(|&(c, m)| super::has_change_time(c, m))
                .map(|(c, _)| c);
            // a record names a stored name only, and outlives the item (one
            // put back by magpie leaves it behind); Finder writes it a while
            // after the move. So a record older than the item belongs to an
            // earlier item of that name, and would send this one to the wrong
            // folder: not used.
            let finder = put_back
                .get(&stored_name)
                .filter(|_| matches!((changed, written), (Some(c), Some(w)) if super::record_applies(c, w)))
                .cloned();
            // magpie's own note on the item, when it deleted it: about this
            // item, unless Finder disagrees about its origin (see STAMP)
            let stamp = xattr::get(entry.path(), super::STAMP)
                .ok()
                .flatten()
                .and_then(|b| super::parse_stamp(&b))
                .filter(|s| changed.is_some_and(|c| super::stamp_applies(s.at, c.0)))
                .map(|s| super::ds_store::PutBack { dir: s.dir, name: s.name });
            let back = match (finder, stamp) {
                (Some(f), Some(s)) if f.dir != s.dir || f.name != s.name => None,
                // File-wide DS_Store timestamps cannot date a single record.
                // Require the deletion stamp or ask for a destination.
                (_, stamp) => stamp.filter(|b| valid_name(&b.name)),
            };
            let back = back.as_ref();
            let deleted = changed.map_or(0, |c| c.0);
            let name = back.map_or_else(|| stored_name.clone(), |b| b.name.clone());
            let Some(id) = deletion_id(&entry.path(), deleted, &name, back.map(|b| b.dir.as_str())) else { continue };
            out.push(BinItem {
                id,
                name,
                original_dir: back.map(|b| b.dir.clone()),
                deleted,
                stored: entry.path().to_string_lossy().into_owned(),
            });
        }
    }

    /// The listed item with this id: anything outside the Trashes is refused.
    fn find(id: &str) -> Result<BinItem> {
        match list(Reach::Every)?.into_iter().find(|it| it.id == id) {
            Some(it) => Ok(it),
            None => bail!("it is no longer in the Trash"),
        }
    }

    pub fn restore(id: &str, to_dir: Option<&Path>) -> Result<Restored> {
        let item = find(id)?;
        let dir = match (to_dir, &item.original_dir) {
            (Some(d), _) => d.to_path_buf(),
            (None, Some(d)) => PathBuf::from(d),
            (None, None) => bail!("nothing recorded where it came from; choose a folder"),
        };
        let (path, left_in_bin) = super::move_back(Path::new(&item.stored), &dir, &item.name)?;
        // the note is about that deletion; a later one writes its own
        super::drop_stamp(&path);
        Ok(Restored { renamed: path.file_name() != Some(std::ffi::OsStr::new(&item.name)), path, left_in_bin })
    }

    pub fn purge(id: &str) -> Result<()> {
        let item = find(id)?;
        super::purge_selected(Path::new(&item.stored), || find(id).map(drop))
    }
}

#[cfg(not(any(windows, unix)))]
mod platform {
    use super::*;
    pub fn list(_: Reach) -> Result<Vec<BinItem>> {
        Ok(Vec::new())
    }
    pub fn restore(_: &str, _: Option<&Path>) -> Result<Restored> {
        bail!("no Recycle Bin on this system")
    }
    pub fn purge(_: &str) -> Result<()> {
        bail!("no Recycle Bin on this system")
    }
}

/// The `$I` record Windows keeps beside each item in `$Recycle.Bin`: version
/// (u64), size (u64), deletion time (FILETIME), then the original path as
/// UTF-16: version 1 (Vista to 8.1) a fixed 260 units, version 2 (Windows 10
/// on) a u32 count of units, then the units, the last a NUL.
#[cfg_attr(not(any(windows, test)), allow(dead_code))]
mod windows_record {
    use std::path::PathBuf;

    const PATH_AT_V1: usize = 24;
    const MAX_PATH_V1: usize = 260;
    const COUNT_AT_V2: usize = 24;
    /// Longest path Windows allows with long-path support, in UTF-16 units.
    const MAX_UNITS: usize = 32_767;

    pub fn original_path(b: &[u8]) -> Option<PathBuf> {
        let version = u64::from_le_bytes(b.get(0..8)?.try_into().ok()?);
        let (start, units) = match version {
            1 => (PATH_AT_V1, MAX_PATH_V1),
            2 => {
                let n = u32::from_le_bytes(b.get(COUNT_AT_V2..COUNT_AT_V2 + 4)?.try_into().ok()?) as usize;
                if n == 0 || n > MAX_UNITS { return None; }
                (COUNT_AT_V2 + 4, n)
            }
            _ => return None,
        };
        let raw = b.get(start..start + units * 2)?;
        let wide: Vec<u16> = raw
            .as_chunks::<2>()
            .0
            .iter()
            .map(|c| u16::from_le_bytes(*c))
            .take_while(|&u| u != 0)
            .collect();
        if wide.is_empty() || wide.len() == units { return None; }
        Some(PathBuf::from(String::from_utf16(&wide).ok()?))
    }
}

/// Finder's "put back" records in a `.DS_Store` file. The format (a buddy
/// allocator holding a B-tree of records) is undocumented by Apple; this
/// follows the published reverse-engineering (Mark Mentovai's and Wim
/// Lewis's notes). Only the two codes Finder writes when it trashes an item
/// are read: `ptbL` (the folder, relative to the volume root) and `ptbN` (its
/// name then). Anything malformed yields fewer records, never a panic.
#[cfg_attr(not(any(target_os = "macos", test)), allow(dead_code))]
pub(crate) mod ds_store {
    use std::collections::HashMap;

    #[derive(Debug, Clone, PartialEq, Eq)]
    pub struct PutBack {
        /// absolute folder: the disk's root joined with ptbL
        pub dir: String,
        pub name: String,
    }

    /// The tree is a few levels deep; more means a loop in a corrupt file.
    const MAX_DEPTH: usize = 16;
    /// Bounds work on a corrupt file.
    const MAX_RECORDS: usize = 200_000;

    struct Reader<'a> {
        b: &'a [u8],
    }

    impl Reader<'_> {
        fn u32_at(&self, at: usize) -> Option<u32> {
            let s = self.b.get(at..at.checked_add(4)?)?;
            Some(u32::from_be_bytes([s[0], s[1], s[2], s[3]]))
        }
    }

    /// Stored name in the Trash -> where it came from. `root` is where the
    /// disk holding this Trash is mounted (`/` for the startup disk): the
    /// records name folders relative to it.
    pub fn put_back(bytes: &[u8], root: &str) -> HashMap<String, PutBack> {
        let mut dirs: HashMap<String, String> = HashMap::new();
        let mut names: HashMap<String, String> = HashMap::new();
        if let Some(records) = records(bytes) {
            for (file, code, value) in records {
                match &code {
                    b"ptbL" => {
                        dirs.insert(file, value);
                    }
                    b"ptbN" => {
                        names.insert(file, value);
                    }
                    _ => {}
                }
            }
        }
        dirs.into_iter()
            .map(|(file, dir)| {
                let name = names.remove(&file).unwrap_or_else(|| file.clone());
                let rel = dir.trim_matches('/');
                let dir = match (root.trim_end_matches('/'), rel) {
                    ("", "") => "/".to_string(),
                    (r, "") => r.to_string(),
                    (r, rel) => format!("{r}/{rel}"),
                };
                (file, PutBack { dir, name })
            })
            .collect()
    }

    /// Every (file, code, ustr value) record; other value types are skipped.
    fn records(b: &[u8]) -> Option<Vec<(String, [u8; 4], String)>> {
        let r = Reader { b };
        // 00000001 "Bud1", then the allocator's offset (from byte 4) twice
        if r.u32_at(0)? != 1 || b.get(4..8)? != b"Bud1" {
            return None;
        }
        let info = 4usize.checked_add(r.u32_at(8)? as usize)?;
        let n_blocks = r.u32_at(info)? as usize;
        let addrs_at = info + 8;
        let block = |i: usize| -> Option<usize> {
            if i >= n_blocks {
                return None;
            }
            let addr = r.u32_at(addrs_at + i * 4)?;
            // low 5 bits are log2 of the size; the rest is the offset
            4usize.checked_add((addr & !0x1f) as usize)
        };
        // the table of contents follows the addresses, padded to 256 entries
        let mut at = addrs_at + n_blocks.div_ceil(256).max(1) * 256 * 4;
        let n_toc = r.u32_at(at)?;
        at += 4;
        let mut dsdb = None;
        for _ in 0..n_toc {
            let len = *b.get(at)? as usize;
            let name = b.get(at + 1..at + 1 + len)?;
            let value = r.u32_at(at + 1 + len)?;
            if name == b"DSDB" {
                dsdb = Some(value as usize);
            }
            at += 1 + len + 4;
        }
        let root_block = block(dsdb?)?;
        let root = r.u32_at(root_block)? as usize;
        let mut out = Vec::new();
        let mut traversal = Traversal { remaining: MAX_RECORDS, seen: Default::default() };
        node(&r, &block, root, 0, &mut traversal, &mut out)?;
        Some(out)
    }

    struct Traversal {
        remaining: usize,
        seen: std::collections::HashSet<usize>,
    }

    fn node(
        r: &Reader,
        block: &dyn Fn(usize) -> Option<usize>,
        id: usize,
        depth: usize,
        traversal: &mut Traversal,
        out: &mut Vec<(String, [u8; 4], String)>,
    ) -> Option<()> {
        if depth > MAX_DEPTH {
            return None;
        }
        let mut at = block(id)?;
        if !traversal.seen.insert(at) { return None; }
        let right = r.u32_at(at)? as usize;
        let count = r.u32_at(at + 4)? as usize;
        at += 8;
        traversal.remaining = traversal.remaining.checked_sub(count.checked_add(1)?)?;
        for _ in 0..count {
            if right != 0 {
                let child = r.u32_at(at)? as usize;
                at += 4;
                node(r, block, child, depth + 1, traversal, out)?;
            }
            at = record(r, at, out)?;
        }
        if right != 0 {
            node(r, block, right, depth + 1, traversal, out)?;
        }
        Some(())
    }

    /// Reads one record at `at`, keeps it when its value is a string, and
    /// returns where the next one starts.
    fn record(r: &Reader, mut at: usize, out: &mut Vec<(String, [u8; 4], String)>) -> Option<usize> {
        let (file, next) = utf16(r, at)?;
        at = next;
        let code: [u8; 4] = r.b.get(at..at + 4)?.try_into().ok()?;
        let kind: [u8; 4] = r.b.get(at + 4..at + 8)?.try_into().ok()?;
        at += 8;
        let next = match &kind {
            b"bool" => at + 1,
            b"long" | b"shor" | b"type" => at + 4,
            b"comp" | b"dutc" => at + 8,
            b"blob" => at.checked_add(4)?.checked_add(r.u32_at(at)? as usize)?,
            b"ustr" => {
                let (value, next) = utf16(r, at)?;
                out.push((file, code, value));
                next
            }
            _ => return None, // unknown type: its length is unknown too
        };
        Some(next)
    }

    /// A u32 count of UTF-16 units, then the big-endian units.
    fn utf16(r: &Reader, at: usize) -> Option<(String, usize)> {
        let n = r.u32_at(at)? as usize;
        let start = at + 4;
        let end = start.checked_add(n.checked_mul(2)?)?;
        let units: Vec<u16> = r.b.get(start..end)?.as_chunks::<2>().0.iter().map(|c| u16::from_be_bytes(*c)).collect();
        Some((String::from_utf16_lossy(&units), end))
    }

    #[cfg(test)]
    pub(crate) mod build {
        //! A minimal writer for tests: one leaf node holding the records.
        fn u32b(v: u32) -> [u8; 4] {
            v.to_be_bytes()
        }
        fn ustr(s: &str) -> Vec<u8> {
            let units: Vec<u16> = s.encode_utf16().collect();
            let mut v = u32b(units.len() as u32).to_vec();
            for u in units {
                v.extend_from_slice(&u.to_be_bytes());
            }
            v
        }
        /// One record: file, code, type, value bytes after the type.
        pub type Rec<'a> = (&'a str, &'a [u8; 4], &'a [u8; 4], Vec<u8>);
        pub fn file(records: &[Rec]) -> Vec<u8> {
            let mut leaf = Vec::new();
            leaf.extend_from_slice(&u32b(0)); // leaf
            leaf.extend_from_slice(&u32b(records.len() as u32));
            for (file, code, kind, value) in records {
                leaf.extend(ustr(file));
                leaf.extend_from_slice(*code);
                leaf.extend_from_slice(*kind);
                leaf.extend_from_slice(value);
            }
            let dsdb = [u32b(2), u32b(0), u32b(records.len() as u32), u32b(1), u32b(0x1000)].concat();
            // layout (offsets from byte 4): header 32, info at 0x20 (2048
            // bytes), DSDB at 0x820, leaf at 0x840
            let info_off = 0x20u32;
            let dsdb_off = 0x820u32;
            let leaf_off = 0x840u32;
            let mut info = Vec::new();
            info.extend_from_slice(&u32b(3)); // blocks
            info.extend_from_slice(&u32b(0));
            let addrs = [info_off | 11, dsdb_off | 5, leaf_off | 12];
            for a in addrs {
                info.extend_from_slice(&u32b(a));
            }
            info.resize(8 + 256 * 4, 0);
            info.extend_from_slice(&u32b(1));
            info.push(4);
            info.extend_from_slice(b"DSDB");
            info.extend_from_slice(&u32b(1));
            let mut f = vec![0u8; 4 + leaf_off as usize];
            f[0..4].copy_from_slice(&u32b(1));
            f[4..8].copy_from_slice(b"Bud1");
            f[8..12].copy_from_slice(&u32b(info_off));
            f[12..16].copy_from_slice(&u32b(0x800));
            f[16..20].copy_from_slice(&u32b(info_off));
            let i = 4 + info_off as usize;
            f[i..i + info.len()].copy_from_slice(&info);
            let d = 4 + dsdb_off as usize;
            f[d..d + dsdb.len()].copy_from_slice(&dsdb);
            f.extend(leaf);
            f
        }
        pub fn ustr_value(s: &str) -> Vec<u8> {
            ustr(s)
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn item(name: &str, dir: Option<&str>, deleted: i64) -> BinItem {
        BinItem {
            id: format!("id-{name}"),
            name: name.into(),
            original_dir: dir.map(Into::into),
            deleted,
            stored: String::new(),
        }
    }

    #[test]
    fn names_rank_above_places_and_newer_first_on_ties() {
        let items = vec![
            item("季度报告.docx", Some(r"D:\工作"), 10),
            item("notes.txt", Some(r"D:\季度报告"), 30),
            item("季度报告-终稿.docx", Some(r"D:\工作"), 20),
            item("other.txt", Some(r"D:\x"), 40),
        ];
        let hits = search(&items, "季度报告", 10);
        let names: Vec<&str> = hits.iter().map(|(i, _)| items[*i].name.as_str()).collect();
        assert_eq!(names, ["季度报告.docx", "季度报告-终稿.docx", "notes.txt"]);
        assert_eq!(hits[2].1, PLACE_SCORE);
    }

    #[test]
    fn pinyin_initials_and_several_words_match() {
        let items = vec![item("报销单.xlsx", None, 1), item("final report draft.md", None, 2)];
        assert_eq!(search(&items, "bx", 10).len(), 1);
        assert_eq!(search(&items, "report final", 10), vec![(1, WORDS_SCORE)]);
        assert!(search(&items, "   ", 10).is_empty());
        assert!(search(&items, "nothing-like-it", 10).is_empty());
    }

    #[test]
    fn an_unknown_origin_matches_by_name_only() {
        let items = vec![item("a.txt", None, 1)];
        assert!(search(&items, "docs", 10).is_empty());
        assert_eq!(search(&items, "a.txt", 10).len(), 1);
    }

    #[test]
    fn free_name_numbers_after_the_stem() {
        let root = std::env::temp_dir().join(format!("magpie-freename-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        std::fs::create_dir_all(&root).unwrap();
        let d = root.as_path();
        assert_eq!(free_name(d, "a.txt"), "a.txt");
        std::fs::write(d.join("a.txt"), "").unwrap();
        assert_eq!(free_name(d, "a.txt"), "a (2).txt");
        std::fs::write(d.join("a (2).txt"), "").unwrap();
        assert_eq!(free_name(d, "a.txt"), "a (3).txt");
        std::fs::create_dir(d.join("folder")).unwrap();
        assert_eq!(free_name(d, "folder"), "folder (2)");
        std::fs::write(d.join(".bashrc"), "").unwrap();
        assert_eq!(free_name(d, ".bashrc"), ".bashrc (2)");
        std::fs::remove_dir_all(&root).unwrap();
    }

    fn record(version: u64, path: &str) -> Vec<u8> {
        let mut b = version.to_le_bytes().to_vec();
        b.extend_from_slice(&123u64.to_le_bytes()); // size
        b.extend_from_slice(&0u64.to_le_bytes()); // FILETIME
        let mut wide: Vec<u16> = path.encode_utf16().collect();
        wide.push(0);
        if version == 2 {
            b.extend_from_slice(&(wide.len() as u32).to_le_bytes());
        } else {
            wide.resize(260, 0);
        }
        for u in wide {
            b.extend_from_slice(&u.to_le_bytes());
        }
        b
    }

    #[cfg(unix)]
    #[test]
    fn purge_refuses_an_entry_swapped_after_lookup() {
        let dir = std::env::temp_dir().join(format!("magpie-swap-{}", std::process::id()));
        std::fs::create_dir(&dir).unwrap();
        let path = dir.join("item");
        let saved = dir.join("saved");
        std::fs::write(&path, "selected").unwrap();
        let result = purge_selected(&path, || {
            std::fs::rename(&path, &saved)?;
            std::fs::write(&path, "replacement")?;
            Ok(())
        });
        assert!(result.is_err());
        assert_eq!(std::fs::read_to_string(&path).unwrap(), "replacement");
        assert_eq!(std::fs::read_to_string(&saved).unwrap(), "selected");
        std::fs::remove_file(path).unwrap();
        std::fs::remove_file(saved).unwrap();
        std::fs::remove_dir(dir).unwrap();
    }

    #[test]
    fn stale_bin_selection_does_not_match_a_reused_path() {
        let path = std::env::current_exe().unwrap();
        let id = deletion_id(&path, 1, "a", Some("dir")).unwrap();
        assert_ne!(Some(&id), deletion_id(&path, 2, "a", Some("dir")).as_ref());
        assert_ne!(Some(&id), deletion_id(&path, 1, "b", Some("dir")).as_ref());
    }

    #[test]
    fn restore_names_are_single_components() {
        assert!(valid_name("notes.txt"));
        for bad in ["", ".", "..", "/etc/file", "../file", "sub/name", "bad\0name"] {
            assert!(!valid_name(bad));
        }
    }

    #[test]
    fn windows_records_give_the_real_name() {
        // whole paths compared: a `\` path has no file name on macOS or Linux
        let p = windows_record::original_path(&record(2, r"C:\Users\me\季度报告.docx")).unwrap();
        assert_eq!(p.to_string_lossy(), r"C:\Users\me\季度报告.docx");
        let p = windows_record::original_path(&record(1, r"D:\a\b.txt")).unwrap();
        assert_eq!(p.to_string_lossy(), r"D:\a\b.txt");
        assert!(windows_record::original_path(&record(3, "x")).is_none());
        let good = record(2, r"C:\x.txt");
        for n in 0..good.len() {
            assert!(windows_record::original_path(&good[..n]).is_none());
        }
        assert!(windows_record::original_path(&[]).is_none());
    }

    #[test]
    fn put_back_records_are_read() {
        use ds_store::build;
        let f = build::file(&[
            ("a 2.txt", b"ptbL", b"ustr", build::ustr_value("Users/me/Docs/")),
            ("a 2.txt", b"ptbN", b"ustr", build::ustr_value("a.txt")),
            ("b.png", b"Iloc", b"blob", [16u32.to_be_bytes().to_vec(), vec![0; 16]].concat()),
            ("b.png", b"ptbL", b"ustr", build::ustr_value("Users/me/Desktop/")),
            ("c", b"dilc", b"long", vec![0, 0, 0, 1]),
        ]);
        let pb = ds_store::put_back(&f, "/");
        assert_eq!(pb.len(), 2);
        assert_eq!(pb["a 2.txt"], ds_store::PutBack { dir: "/Users/me/Docs".into(), name: "a.txt".into() });
        assert_eq!(pb["b.png"], ds_store::PutBack { dir: "/Users/me/Desktop".into(), name: "b.png".into() });
        // another disk: the folders are under where it is mounted
        let pb = ds_store::put_back(&f, "/Volumes/USB");
        assert_eq!(pb["a 2.txt"].dir, "/Volumes/USB/Users/me/Docs");
    }

    /// The listing cache is one for the process: its tests take turns.
    static CACHE_TESTS: std::sync::Mutex<()> = std::sync::Mutex::new(());

    #[test]
    fn callers_at_once_share_one_listing() {
        let _turn = CACHE_TESTS.lock().unwrap_or_else(|e| e.into_inner());
        forget_listing();
        let listed = std::sync::atomic::AtomicUsize::new(0);
        std::thread::scope(|s| {
            for _ in 0..8 {
                s.spawn(|| {
                    cached_with(false, Reach::Home, || {
                        listed.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
                        std::thread::sleep(std::time::Duration::from_millis(100));
                        Ok(vec![item("one", None, 0)])
                    })
                    .unwrap()
                });
            }
        });
        assert_eq!(listed.into_inner(), 1, "eight callers, one listing");
        forget_listing();
    }

    #[test]
    fn a_listing_overtaken_by_a_forget_is_not_kept() {
        let _turn = CACHE_TESTS.lock().unwrap_or_else(|e| e.into_inner());
        // something entered the bin while this listing was being read
        let first = cached_with(true, Reach::Home, || {
            forget_listing();
            Ok(vec![item("before", None, 0)])
        })
        .unwrap();
        assert_eq!(first[0].name, "before", "the caller still gets what was read");
        let next = cached_with(false, Reach::Home, || Ok(vec![item("after", None, 0)])).unwrap();
        assert_eq!(next[0].name, "after", "the next search reads the bin again");
        // and an undisturbed listing is served from the cache
        let again = cached_with(false, Reach::Home, || Ok(vec![item("not read", None, 0)])).unwrap();
        assert_eq!(again[0].name, "after");
        forget_listing();
    }

    #[cfg(unix)]
    #[test]
    fn a_move_onto_a_taken_name_fails_and_leaves_both_alone() {
        let base = std::env::temp_dir().join(format!("magpie-move-item-{}", std::process::id()));
        std::fs::create_dir_all(base.join("dir/inner")).unwrap();
        std::fs::write(base.join("mine.txt"), "mine").unwrap();
        std::fs::write(base.join("theirs.txt"), "theirs").unwrap();
        std::fs::create_dir_all(base.join("their-dir")).unwrap();
        std::fs::write(base.join("their-dir/x"), "x").unwrap();
        // a file onto a file written there meanwhile: refused, as "taken"
        let e = move_item(&base.join("mine.txt"), &base.join("theirs.txt")).unwrap_err();
        assert!(is_taken(&e), "{e}");
        assert_eq!(std::fs::read_to_string(base.join("theirs.txt")).unwrap(), "theirs");
        assert_eq!(std::fs::read_to_string(base.join("mine.txt")).unwrap(), "mine");
        // a folder onto a folder with something in it, or onto a file
        assert!(is_taken(&move_item(&base.join("dir"), &base.join("their-dir")).unwrap_err()));
        assert!(is_taken(&move_item(&base.join("dir"), &base.join("theirs.txt")).unwrap_err()));
        assert!(base.join("their-dir/x").exists() && base.join("dir/inner").exists());
        // an empty folder or a link is not replaced either
        std::fs::create_dir_all(base.join("empty")).unwrap();
        std::fs::create_dir_all(base.join("their-empty")).unwrap();
        assert!(is_taken(&move_item(&base.join("empty"), &base.join("their-empty")).unwrap_err()));
        std::os::unix::fs::symlink("mine.txt", base.join("link")).unwrap();
        assert!(is_taken(&move_item(&base.join("link"), &base.join("theirs.txt")).unwrap_err()));
        assert_eq!(std::fs::read_to_string(base.join("theirs.txt")).unwrap(), "theirs");
        // and onto a free name it moves
        move_item(&base.join("mine.txt"), &base.join("free.txt")).unwrap();
        assert!(!base.join("mine.txt").exists());
        assert_eq!(std::fs::read_to_string(base.join("free.txt")).unwrap(), "mine");
        std::fs::remove_dir_all(&base).unwrap();
    }

    #[cfg(unix)]
    #[test]
    fn putting_back_takes_the_next_free_name_and_tidies_up_after_a_failure() {
        let base = std::env::temp_dir().join(format!("magpie-move-back-{}", std::process::id()));
        std::fs::create_dir_all(base.join("dest")).unwrap();
        std::fs::write(base.join("dest/a.txt"), "theirs").unwrap();
        std::fs::write(base.join("stored"), "mine").unwrap();
        let (back, left) = move_back(&base.join("stored"), &base.join("dest"), "a.txt").unwrap();
        assert_eq!(back, base.join("dest/a (2).txt"));
        assert!(!left && !base.join("stored").exists());
        assert_eq!(std::fs::read_to_string(&back).unwrap(), "mine");
        assert_eq!(std::fs::read_to_string(base.join("dest/a.txt")).unwrap(), "theirs");
        // a folder that is gone is made; when the move fails, what was made goes
        std::fs::write(base.join("stored"), "mine").unwrap();
        let (back, _) = move_back(&base.join("stored"), &base.join("gone/deep"), "b.txt").unwrap();
        assert_eq!(back, base.join("gone/deep/b.txt"));
        assert!(move_back(&base.join("not-there"), &base.join("new/deeper"), "c.txt").is_err());
        assert!(!base.join("new").exists(), "the folders made for a failed move are removed");
        std::fs::remove_dir_all(&base).unwrap();
    }

    #[cfg(unix)]
    #[test]
    fn copy_puts_it_back_under_the_next_free_name_and_purge_opens_locked_folders() {
        use std::os::unix::fs::PermissionsExt;
        let base = std::env::temp_dir().join(format!("magpie-mv-{}", std::process::id()));
        let src = base.join("bin/item");
        std::fs::create_dir_all(src.join("locked")).unwrap();
        std::fs::write(src.join("locked/a.txt"), "a").unwrap();
        std::fs::create_dir_all(base.join("dest/item")).unwrap();
        std::fs::write(base.join("dest/item/theirs"), "theirs").unwrap();
        // the name is taken: through the stage to "item (2)", the stage gone
        let (path, left) = copy_across(&src, &base.join("dest"), "item").unwrap();
        assert_eq!(path, base.join("dest/item (2)"));
        assert!(!left && !src.exists());
        assert_eq!(std::fs::read_to_string(path.join("locked/a.txt")).unwrap(), "a");
        assert_eq!(std::fs::read_to_string(base.join("dest/item/theirs")).unwrap(), "theirs");
        let staged = std::fs::read_dir(base.join("dest")).unwrap().flatten();
        assert!(staged.into_iter().all(|e| !e.file_name().to_string_lossy().starts_with(".magpie-restore")));
        let retry = base.join("bin/retry");
        std::fs::write(&retry, "keep").unwrap();
        let result = copy_then_place(&retry, &base.join("dest"), "retry", |staged, _, _| {
            assert_eq!(std::fs::read_to_string(staged).unwrap(), "keep");
            bail!("simulated placement failure")
        });
        assert!(result.is_err());
        assert_eq!(std::fs::read_to_string(&retry).unwrap(), "keep");
        let dest = base.join("dest");
        assert!(std::fs::read_dir(&dest).unwrap().flatten()
            .all(|e| !e.file_name().to_string_lossy().starts_with(".magpie-restore")));
        let (restored, left) = copy_across(&retry, &dest, "retry").unwrap();
        assert!(!left);
        assert_eq!(std::fs::read_to_string(restored).unwrap(), "keep");
        std::fs::write(&retry, "old").unwrap();
        let (_, left) = copy_then_place(&retry, &dest, "swap", |staged, dir, name| {
            std::fs::rename(&retry, base.join("saved")).unwrap();
            std::fs::write(&retry, "replacement").unwrap();
            move_into(staged, dir, name)
        }).unwrap();
        assert!(left);
        assert_eq!(std::fs::read_to_string(&retry).unwrap(), "replacement");
        assert!(copy_across(&base.join("bin/not-there"), &dest, "x").is_err());
        // a folder without write permission is removed for its owner
        std::fs::set_permissions(path.join("locked"), std::fs::Permissions::from_mode(0o555)).unwrap();
        remove_tree(&path).unwrap();
        assert!(!path.exists());
        std::fs::remove_dir_all(&base).unwrap();
    }

    #[cfg(target_os = "macos")]
    #[test]
    fn a_listing_takes_the_note_and_skips_the_companion_files() {
        let trash = std::env::temp_dir().join(format!("magpie-list-one-{}", std::process::id()));
        std::fs::create_dir_all(&trash).unwrap();
        std::fs::write(trash.join("x.txt"), "x").unwrap();
        std::fs::write(trash.join("._x.txt"), [0, 5, 22, 7]).unwrap();
        std::fs::write(trash.join("._lone"), "a name of its own").unwrap();
        let now = chrono::Utc::now().timestamp();
        xattr::set(trash.join("x.txt"), STAMP, &stamp_bytes(now, "/Users/me/Notes", "x.txt")).unwrap();
        let mut out = Vec::new();
        platform::list_one(&trash, "/", std::fs::read_dir(&trash).unwrap(), &mut out);
        out.sort_by(|a, b| a.name.cmp(&b.name));
        let got: Vec<(&str, Option<&str>)> = out.iter().map(|i| (i.name.as_str(), i.original_dir.as_deref())).collect();
        assert_eq!(got, [("._lone", None), ("x.txt", Some("/Users/me/Notes"))]);
        std::fs::remove_dir_all(&trash).unwrap();
    }

    #[cfg(target_os = "macos")]
    #[test]
    fn a_stamp_is_written_on_the_item_and_dropped_again() {
        let dir = std::env::temp_dir().join(format!("magpie-stamp-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let f = dir.join("a b.txt");
        std::fs::write(&f, "x").unwrap();
        let before = chrono::Utc::now().timestamp();
        stamp_origin(&f).unwrap();
        let s = parse_stamp(&xattr::get(&f, STAMP).unwrap().unwrap()).unwrap();
        assert_eq!((s.dir.as_str(), s.name.as_str()), (&*dir.to_string_lossy(), "a b.txt"));
        assert!(s.at >= before && s.at <= chrono::Utc::now().timestamp());
        drop_stamp(&f);
        assert_eq!(xattr::get(&f, STAMP).unwrap(), None);
        drop_stamp(&f); // none there: nothing to do, no error
        std::fs::remove_dir_all(&dir).unwrap();
    }

    /// A path that is not in the bin is refused, whatever it names, and the
    /// file stays; odd queries never panic. Reads the real bin (read only).
    #[test]
    fn only_bin_items_are_touched_and_odd_queries_are_harmless() {
        // restore and purge forget the listing: not while a cache test runs
        let _turn = CACHE_TESTS.lock().unwrap_or_else(|e| e.into_inner());
        let f = std::env::temp_dir().join(format!("magpie-not-in-bin-{}.txt", std::process::id()));
        std::fs::write(&f, "keep").unwrap();
        let id = f.to_string_lossy().into_owned();
        for bad in [id.as_str(), "", "..", "../x", "/", "C:\\"] {
            // no access (macOS without Full Disk Access) refuses too
            assert!(restore(bad, None).is_err(), "{bad:?}");
            assert!(purge(bad).is_err(), "{bad:?}");
        }
        assert_eq!(std::fs::read_to_string(&f).unwrap(), "keep");
        std::fs::remove_file(&f).unwrap();
        let items = [item("a b.txt", Some("/x"), 1), item("报价单.xlsx", None, 2), item("", None, 0)];
        let long = "a".repeat(10_000);
        for q in ["", "   ", "\0", "\\", "..", "报", "🙂", long.as_str()] {
            let hits = search(&items, q, 30);
            assert!(hits.iter().all(|&(i, _)| i < items.len()), "{q:?}");
        }
    }

    #[test]
    fn a_stamp_reads_back_and_counts_only_right_after_it_was_written() {
        let b = stamp_bytes(1_700_000_000, "/Users/me/Notes", "a.txt");
        let s = parse_stamp(&b).unwrap();
        assert_eq!((s.at, s.dir.as_str(), s.name.as_str()), (1_700_000_000, "/Users/me/Notes", "a.txt"));
        // another version, a missing part, an extra part, not a number, an
        // empty folder, not UTF-8, nothing: no stamp
        for bad in [
            b"2\x001\x00/d\x00a".to_vec(),
            b"1\x001\x00/d".to_vec(),
            b"1\x001\x00/d\x00a\x00x".to_vec(),
            b"1\x00x\x00/d\x00a".to_vec(),
            b"1\x001\x00\x00a".to_vec(),
            vec![0xff, 0xfe],
            Vec::new(),
        ] {
            assert_eq!(parse_stamp(&bad), None, "{bad:?}");
        }
        assert!(stamp_applies(100, 100) && stamp_applies(100, 100 + STAMP_FOR));
        assert!(!stamp_applies(100, 99), "trashed before it was written");
        assert!(!stamp_applies(100, 101 + STAMP_FOR), "deleted again later");
        assert!(!stamp_applies(i64::MIN, i64::MAX) && !stamp_applies(i64::MAX, i64::MIN), "no overflow");
        // FAT and exFAT report the modification time as the change time
        assert!(!has_change_time((5, 0), (5, 0)));
        assert!(has_change_time((6, 0), (5, 0)) && has_change_time((5, 1), (5, 0)));
    }

    #[test]
    fn a_record_older_than_the_item_is_not_used() {
        // written after the move, or in the same instant: it can be this item's
        assert!(record_applies((100, 5), (100, 5)));
        assert!(record_applies((100, 5), (100, 6)));
        assert!(record_applies((100, 999), (101, 0)));
        // written before the item came: an earlier item of that name
        assert!(!record_applies((100, 6), (100, 5)));
        assert!(!record_applies((101, 0), (100, 999)));
    }

    #[test]
    fn an_item_from_the_disk_root_goes_back_to_the_root() {
        use ds_store::build;
        let f = build::file(&[("r.txt", b"ptbL", b"ustr", build::ustr_value(""))]);
        assert_eq!(ds_store::put_back(&f, "/")["r.txt"].dir, "/");
        assert_eq!(ds_store::put_back(&f, "/Volumes/USB/")["r.txt"].dir, "/Volumes/USB");
    }

    #[test]
    fn a_corrupt_ds_store_yields_nothing_and_never_panics() {
        use ds_store::build;
        let good = build::file(&[("x", b"ptbL", b"ustr", build::ustr_value("Users/me/"))]);
        assert!(ds_store::put_back(b"", "/").is_empty());
        assert!(ds_store::put_back(b"\0\0\0\x01Bud1", "/").is_empty());
        // every truncation and a flipped byte at every offset
        for n in 0..good.len() {
            let _ = ds_store::put_back(&good[..n], "/");
        }
        for i in (0..good.len()).step_by(7) {
            let mut bad = good.clone();
            bad[i] ^= 0xff;
            let _ = ds_store::put_back(&bad, "/");
        }
    }
}
