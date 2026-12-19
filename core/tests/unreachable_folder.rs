//! A folder the scan cannot open (a network share offline, a mapped drive
//! disconnected, a volume not mounted) is unreachable, not empty: its files
//! stay in the index until it is back or the user removes it. A file that is
//! really gone from a folder that answers still leaves the index.
use magpie_core::{db, files};
use rusqlite::Connection;
use std::path::{Path, PathBuf};

fn scratch(tag: &str) -> PathBuf {
    let d = std::env::temp_dir().join(format!("magpie-unreach-{tag}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&d);
    std::fs::create_dir_all(d.join("share").join("sub")).unwrap();
    std::fs::write(d.join("share").join("a.txt"), "top file").unwrap();
    std::fs::write(d.join("share").join("sub").join("b.txt"), "deeper file").unwrap();
    d
}

fn indexed(conn: &Connection) -> (i64, bool) {
    let f = &files::list_folders(conn).unwrap()[0];
    (f.file_count, f.unreachable)
}

#[test]
fn a_folder_that_goes_away_keeps_its_files_and_comes_back() {
    let base = scratch("root");
    let share = base.join("share");
    let conn = db::open_in_memory().unwrap();
    files::add_folder(&conn, &share.to_string_lossy()).unwrap();
    let stored = files::list_folders(&conn).unwrap()[0].path.clone();
    assert_eq!(files::index_folders(&conn, |_| {}).unwrap().scanned, 2);
    assert_eq!(indexed(&conn), (2, false));

    // the share drops off the network: the path no longer opens
    let away = base.join("away");
    std::fs::rename(&share, &away).unwrap();
    let report = files::index_folders(&conn, |_| {}).unwrap();
    assert_eq!((report.scanned, report.removed), (0, 0));
    assert_eq!(report.unreachable, vec![stored.clone()]);
    assert_eq!(indexed(&conn), (2, true), "rows kept, folder marked");
    // the watcher reporting a file under it changes nothing either
    let under = Path::new(&stored).join("a.txt");
    assert_eq!(files::index_changed(&conn, std::slice::from_ref(&under), |_| {}).unwrap().removed, 0);
    assert_eq!(indexed(&conn), (2, true));
    // and its files are still there to be found
    assert!(files::file_by_path(&conn, &under.to_string_lossy()).unwrap().is_some());
    // a rebuild now would lose them: refused, nothing removed
    let id = files::list_folders(&conn).unwrap()[0].id;
    assert!(files::clear_folder_files(&conn, id).is_err());
    assert_eq!(indexed(&conn), (2, true));

    // back online: unchanged files are not read again, the mark clears
    std::fs::rename(&away, &share).unwrap();
    let report = files::index_folders(&conn, |_| {}).unwrap();
    assert_eq!((report.scanned, report.indexed, report.removed), (2, 0, 0));
    assert!(report.unreachable.is_empty());
    assert_eq!(indexed(&conn), (2, false));
    // and a rebuild works again, as before
    let id = files::list_folders(&conn).unwrap()[0].id;
    files::clear_folder_files(&conn, id).unwrap();
    assert_eq!(indexed(&conn), (0, false));
    assert_eq!(files::index_folders(&conn, |_| {}).unwrap().indexed, 2);
    // a folder removed meanwhile: nothing to do, no error, as before
    files::clear_folder_files(&conn, id + 1000).unwrap();
    let _ = std::fs::remove_dir_all(&base);
}

/// Changing the size cap reads every file again without dropping a row: a
/// file the old cap skipped gets its text under the same id, and a folder
/// that is offline meanwhile keeps its files.
#[test]
fn a_new_size_cap_rereads_files_and_drops_none() {
    let base = scratch("cap");
    let share = base.join("share");
    let other = base.join("other");
    std::fs::create_dir_all(&other).unwrap();
    std::fs::write(share.join("big.txt"), "needle ".repeat(200_000)).unwrap(); // 1.4 MB
    std::fs::write(other.join("c.txt"), "elsewhere").unwrap();
    let conn = db::open_in_memory().unwrap();
    db::meta_set(&conn, "max_file_mb", "1").unwrap();
    files::add_folder(&conn, &share.to_string_lossy()).unwrap();
    files::add_folder(&conn, &other.to_string_lossy()).unwrap();
    files::index_folders(&conn, |_| {}).unwrap();
    let text_of = |name: &str| -> (i64, Option<String>) {
        conn.query_row("SELECT id, content FROM files WHERE name = ?1", [name], |r| Ok((r.get(0)?, r.get(1)?)))
            .unwrap()
    };
    let (big_id, big_text) = text_of("big.txt");
    assert!(big_text.is_none(), "over the 1 MB cap: name only");
    let total: i64 = conn.query_row("SELECT COUNT(*) FROM files", [], |r| r.get(0)).unwrap();

    let away = base.join("other-away");
    std::fs::rename(&other, &away).unwrap();
    db::meta_set(&conn, "max_file_mb", "4").unwrap();
    files::reread_all(&conn).unwrap();
    let report = files::index_folders(&conn, |_| {}).unwrap();
    assert_eq!((report.indexed, report.removed), (3, 0), "share's 3 files read again");
    let (id, text) = text_of("big.txt");
    assert_eq!(id, big_id, "same row");
    assert!(text.is_some_and(|t| t.contains("needle")));
    let after: i64 = conn.query_row("SELECT COUNT(*) FROM files", [], |r| r.get(0)).unwrap();
    assert_eq!(after, total, "the offline folder's file is still there");
    let _ = std::fs::rename(&away, &other);
    let _ = std::fs::remove_dir_all(&base);
}

/// What worked before still works: in a folder that answers, a deleted file
/// and a deleted subfolder leave the index, by the full walk and by a
/// watcher event.
#[test]
fn files_really_gone_from_a_reachable_folder_still_leave() {
    let base = scratch("gone");
    let share = base.join("share");
    let conn = db::open_in_memory().unwrap();
    files::add_folder(&conn, &share.to_string_lossy()).unwrap();
    let stored = PathBuf::from(&files::list_folders(&conn).unwrap()[0].path);
    files::index_folders(&conn, |_| {}).unwrap();

    std::fs::remove_dir_all(share.join("sub")).unwrap();
    let report = files::index_folders(&conn, |_| {}).unwrap();
    assert_eq!(report.removed, 1);
    assert_eq!(indexed(&conn), (1, false));

    std::fs::remove_file(share.join("a.txt")).unwrap();
    let report = files::index_changed(&conn, &[stored.join("a.txt")], |_| {}).unwrap();
    assert_eq!(report.removed, 1);
    assert_eq!(indexed(&conn), (0, false));
    let _ = std::fs::remove_dir_all(&base);
}

/// A subfolder that cannot be listed (here: access denied) keeps its files;
/// the rest of the folder is scanned as usual.
#[test]
fn a_subfolder_that_cannot_be_read_keeps_its_files() {
    let base = scratch("deny");
    let share = base.join("share");
    let sub = share.join("sub");
    let conn = db::open_in_memory().unwrap();
    files::add_folder(&conn, &share.to_string_lossy()).unwrap();
    files::index_folders(&conn, |_| {}).unwrap();
    assert_eq!(indexed(&conn), (2, false));

    let denied = Deny::new(&sub);
    if std::fs::read_dir(&sub).is_ok() {
        eprintln!("SKIPPED: could not take away the right to list {} here", sub.display());
        drop(denied);
        let _ = std::fs::remove_dir_all(&base);
        return;
    }
    std::fs::write(share.join("c.txt"), "new beside it").unwrap();
    let report = files::index_folders(&conn, |_| {}).unwrap();
    drop(denied);
    assert_eq!((report.indexed, report.removed), (1, 0));
    assert!(report.unreachable.is_empty(), "the folder itself answered");
    assert_eq!(indexed(&conn), (3, false));
    let _ = std::fs::remove_dir_all(&base);
}

/// A file the walk lists but cannot stat (here: a folder readable but not
/// searchable, `r--`) keeps its row; only "not found" removes one.
#[cfg(unix)]
#[test]
fn a_file_that_cannot_be_stat_keeps_its_row() {
    use std::os::unix::fs::PermissionsExt;
    let base = scratch("stat");
    let share = base.join("share");
    let sub = share.join("sub");
    let conn = db::open_in_memory().unwrap();
    files::add_folder(&conn, &share.to_string_lossy()).unwrap();
    files::index_folders(&conn, |_| {}).unwrap();
    assert_eq!(indexed(&conn), (2, false));

    std::fs::set_permissions(&sub, std::fs::Permissions::from_mode(0o444)).unwrap();
    let blocked = std::fs::metadata(sub.join("b.txt")).is_err() && std::fs::read_dir(&sub).is_ok();
    let report = files::index_folders(&conn, |_| {}).unwrap();
    std::fs::set_permissions(&sub, std::fs::Permissions::from_mode(0o755)).unwrap();
    if !blocked {
        eprintln!("SKIPPED: r-- did not block stat here (running as root?)");
    } else {
        assert_eq!(report.removed, 0);
        assert_eq!(indexed(&conn), (2, false));
    }
    let _ = std::fs::remove_dir_all(&base);
}

/// Takes away the right to list a directory, and gives it back on drop.
struct Deny(PathBuf);

impl Deny {
    fn new(dir: &Path) -> Self {
        // Everyone, by SID: the test may run under another account than
        // %USERNAME% (a sandbox), and the name is localized
        #[cfg(windows)]
        let _ = std::process::Command::new("icacls")
            .arg(dir)
            .args(["/deny", "*S-1-1-0:(RD)"])
            .output();
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            let _ = std::fs::set_permissions(dir, std::fs::Permissions::from_mode(0o000));
        }
        Deny(dir.to_path_buf())
    }
}

impl Drop for Deny {
    fn drop(&mut self) {
        #[cfg(windows)]
        let _ = std::process::Command::new("icacls")
            .arg(&self.0)
            .args(["/remove:d", "*S-1-1-0"])
            .output();
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            let _ = std::fs::set_permissions(&self.0, std::fs::Permissions::from_mode(0o755));
        }
    }
}

#[cfg(target_os = "linux")]
#[test]
fn a_readable_mountpoint_on_another_device_keeps_the_index() {
    let base = scratch("device");
    let share = base.join("share");
    let conn = db::open_in_memory().unwrap();
    let id = files::add_folder(&conn, &share.to_string_lossy()).unwrap();
    files::index_folders(&conn, |_| {}).unwrap();
    db::meta_set(&conn, &format!("folder_device_{id}"), "different").unwrap();
    let missing = share.join("a.txt");
    std::fs::remove_file(&missing).unwrap();
    assert_eq!(files::index_changed(&conn, &[missing], |_| {}).unwrap().removed, 0);
    assert_eq!(files::index_folders(&conn, |_| {}).unwrap().removed, 0);
    assert_eq!(indexed(&conn), (2, true));
    assert!(files::clear_folder_files(&conn, id).is_err());
    std::fs::remove_dir_all(base).unwrap();
}

#[cfg(target_os = "linux")]
#[test]
fn upgrade_does_not_trust_an_empty_mountpoint() {
    let base = scratch("upgrade");
    let share = base.join("share");
    let conn = db::open_in_memory().unwrap();
    let id = files::add_folder(&conn, &share.to_string_lossy()).unwrap();
    files::index_folders(&conn, |_| {}).unwrap();
    let key = format!("folder_device_{id}");
    conn.execute("DELETE FROM meta WHERE key = ?1", [&key]).unwrap();
    let away = base.join("unmounted");
    std::fs::rename(&share, &away).unwrap();
    std::fs::create_dir(&share).unwrap();
    assert!(files::clear_folder_files(&conn, id).is_err());
    assert_eq!(files::index_folders(&conn, |_| {}).unwrap().removed, 0);
    assert_eq!(indexed(&conn), (2, true));
    assert_eq!(db::meta_get(&conn, &key).unwrap(), None);
    std::fs::remove_dir(&share).unwrap();
    std::fs::rename(away, &share).unwrap();
    files::index_folders(&conn, |_| {}).unwrap();
    assert_eq!(indexed(&conn), (2, false));
    assert!(db::meta_get(&conn, &key).unwrap().is_some());
    std::fs::remove_dir_all(base).unwrap();
}
