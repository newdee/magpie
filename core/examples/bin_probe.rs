//! Probe the Recycle Bin scope on a real machine. Touches only files it makes
//! itself: trashes them, finds them in the bin, reads one there, restores
//! (also into a taken name, a folder that is gone, another folder), and
//! purges one. Prints one line per check; names of other items are never
//! printed.
//!
//! Usage: bin_probe [trash <path> | list]
//!   trash <path>     move it to the bin the way magpie does, then exit
//!   list             print the probe's own items in the bin (names starting
//!                    magpie-bin-probe) with their origin, then exit
//!   (no arguments)   the checks below
//!   BIN_PROBE_DIR    where its files are made (default: the temp folder);
//!                    on macOS a folder on a mounted disk image tests the
//!                    Trash of another disk
//!   BIN_PROBE_OTHER  a folder on another disk: "put back to…" across disks
use magpie_core::{files, recycle};
use recycle::Reach;
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

/// Finder writes its put-back record a moment after the move.
const RECORD_WAIT: Duration = Duration::from_secs(10);

fn main() -> anyhow::Result<()> {
    let args: Vec<String> = std::env::args().skip(1).collect();
    match args.iter().map(String::as_str).collect::<Vec<_>>().as_slice() {
        ["trash", path] => return files::move_to_trash(path),
        ["list"] => {
            for i in recycle::list(Reach::Every)?.iter().filter(|i| i.name.starts_with("magpie-bin-probe")) {
                println!("{} from {:?}", i.name, i.original_dir);
            }
            return Ok(());
        }
        [] => {}
        _ => anyhow::bail!("usage: bin_probe [trash <path> | list]"),
    }
    let t = Instant::now();
    let all = recycle::list(Reach::Every)?;
    println!("list: {} items in {} ms", all.len(), t.elapsed().as_millis());
    let stored_ok = all.iter().filter(|i| Path::new(&i.stored).exists()).count();
    let with_dir = all.iter().filter(|i| i.original_dir.is_some()).count();
    let dated = all.iter().filter(|i| i.deleted > 0).count();
    println!("stored path exists: {stored_ok}/{}, origin known: {with_dir}, dated: {dated}", all.len());
    let t = Instant::now();
    let hits = recycle::search(&all, "a", 30);
    println!("search 'a': {} hits in {} us", hits.len(), t.elapsed().as_micros());

    let base = std::env::var_os("BIN_PROBE_DIR").map_or_else(std::env::temp_dir, PathBuf::from);
    let dir = base.join(format!("magpie-bin-probe-{}", std::process::id()));
    std::fs::create_dir(&dir)?;
    let name = format!("magpie-bin-probe-{}-{}.txt", std::process::id(), std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH)?.as_nanos());
    let path = dir.join(&name);
    // the probe's own items in the bin now, with where they came from (only
    // its own names are printed)
    for i in all.iter().filter(|i| i.name.starts_with("magpie-bin-probe")) {
        println!("own item already in the bin: {} from {:?}", i.name, i.original_dir);
    }
    // the item named `name` in the bin; its origin must be `from` once
    // recorded. macOS: Finder writes the record later (when it next saves the
    // Trash's .DS_Store), so after RECORD_WAIT an item without one is taken
    let find = |from: &Path| -> anyhow::Result<recycle::BinItem> {
        let until = Instant::now() + RECORD_WAIT;
        loop {
            let hit = recycle::list(Reach::Every)?.into_iter().find(|i| i.name == name);
            match hit {
                Some(i) if i.original_dir.as_deref() == Some(&*from.to_string_lossy()) => return Ok(i),
                Some(i) if i.original_dir.is_some() => anyhow::bail!("wrong origin {:?}", i.original_dir),
                Some(i) if Instant::now() >= until => {
                    println!("  (origin not recorded yet)");
                    return Ok(i);
                }
                None if Instant::now() >= until => anyhow::bail!("probe file not in the bin"),
                _ => std::thread::sleep(Duration::from_millis(250)),
            }
        }
    };
    // put back where it came from; with no record yet, into that folder named
    let put_back = |it: &recycle::BinItem, from: &Path| {
        recycle::restore(&it.id, it.original_dir.is_none().then_some(from)).map(|r| r.path)
    };

    std::fs::write(&path, "hello from the bin probe")?;
    trash::delete(&path)?;
    let it = find(&dir)?;
    println!("found with origin, deleted {}s ago", chrono::Utc::now().timestamp() - it.deleted);
    println!("text in the bin: {:?}", files::text_of_unindexed(Path::new(&it.stored), Path::new(&it.name)));
    let hit = recycle::search(&recycle::list(Reach::Every)?, &format!("bin-probe-{}", std::process::id()), 5);
    println!("search finds it: {}", hit.len());

    // 1. plain restore
    let back = put_back(&it, &dir)?;
    println!("restored to original: {}, content kept: {}", back == path, std::fs::read_to_string(&back)? == "hello from the bin probe");

    // 2. restore into a taken name, and into a folder that is gone
    trash::delete(&path)?;
    let it = find(&dir)?;
    std::fs::write(&path, "the new one")?;
    let back = put_back(&it, &dir)?;
    println!("collision: came back as {:?}, the new one untouched: {}", back.file_name().unwrap_or_default(), std::fs::read_to_string(&path)? == "the new one");
    std::fs::remove_file(&back)?;
    std::fs::remove_file(&path)?;
    let gone = dir.join("sub");
    std::fs::create_dir_all(&gone)?;
    let deep = gone.join(&name);
    std::fs::write(&deep, "deep")?;
    trash::delete(&deep)?;
    std::fs::remove_dir(&gone)?;
    let it = find(&gone)?;
    let back = put_back(&it, &gone)?;
    println!("folder remade: {}", back == deep && deep.exists());
    std::fs::remove_file(&deep)?;
    std::fs::remove_dir(&gone)?;

    // 3. restore somewhere else, and across disks when one is given
    let mut elsewhere = vec![dir.join("other")];
    if let Some(o) = std::env::var_os("BIN_PROBE_OTHER") {
        elsewhere.push(PathBuf::from(o).join(format!("magpie-bin-probe-other-{}", std::process::id())));
    }
    for other in &elsewhere {
        std::fs::create_dir(other)?;
        std::fs::write(&path, "elsewhere")?;
        trash::delete(&path)?;
        let it = find(&dir)?;
        let back = recycle::restore(&it.id, Some(other))?.path;
        println!(
            "restored to {}: {}, content kept: {}, gone from the bin: {}",
            if other.starts_with(&dir) { "another folder" } else { "another disk" },
            back == other.join(&name),
            std::fs::read_to_string(&back)? == "elsewhere",
            !Path::new(&it.stored).exists(),
        );
        std::fs::remove_file(back)?;
        std::fs::remove_dir(other)?;
    }

    // 4. magpie's own delete: the origin is known at once (macOS: from its
    // note on the item, not Finder's later record)
    std::fs::write(&path, "own")?;
    files::move_to_trash(&path.to_string_lossy())?;
    let own = recycle::list(Reach::Every)?.into_iter().find(|i| i.name == name);
    println!("magpie's delete, origin at once: {}", own.as_ref().is_some_and(|i| i.original_dir.as_deref() == Some(&*dir.to_string_lossy())));
    if let Some(i) = own {
        // FAT, exFAT: no change time to check a note by, so not known (by design)
        let back = put_back(&i, &dir)?;
        std::fs::remove_file(&back)?;
    }

    // 5. purge, and a bad id is refused
    std::fs::write(&path, "purge me")?;
    trash::delete(&path)?;
    let it = find(&dir)?;
    recycle::purge(&it.id)?;
    println!("purged gone from bin: {}, stored gone: {}", !recycle::list(Reach::Every)?.iter().any(|i| i.name == name), !Path::new(&it.stored).exists());
    println!("unknown id refused: {}", recycle::purge(&path.to_string_lossy()).is_err());
    std::fs::remove_dir(&dir)?;
    println!("bin count back to start: {}", recycle::list(Reach::Every)?.len() == all.len());
    Ok(())
}
