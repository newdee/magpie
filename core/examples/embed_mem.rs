//! Memory probe for the text embedder: runs batches of passages at three
//! lengths and prints the process's memory after each phase.
//!
//! Usage: embed_mem <cache_dir> [batches_per_phase] [threads] [batch_size]
//! `batch_size` is passages per `embed_passages` call; the embedder splits
//! a call into model runs of at most its own `PASSAGE_BATCH`.
//! `<cache_dir>` is a models folder as the app keeps it (a copy, not the
//! app's own). Memory is read with `footprint` on macOS, private bytes on
//! Windows and `ps` RSS elsewhere. (malloc_zone_pressure_relief after a
//! phase was tried on a Mac: it handed back 0 MB.)

use magpie_core::embed::Embedder;
use std::path::Path;
use std::process::Command;
use std::time::Instant;

/// Words per passage for each phase: past 512 tokens, about 256, about 100.
const PHASES: [(&str, usize); 3] = [("long", 600), ("mid", 110), ("short", 40)];

fn memory(tag: &str) {
    let pid = std::process::id().to_string();
    let out = if cfg!(target_os = "macos") {
        Command::new("footprint").arg(&pid).output()
    } else if cfg!(windows) {
        let script = format!("[int64]((Get-Process -Id {pid}).PrivateMemorySize64 / 1024)");
        Command::new("powershell").args(["-NoProfile", "-Command", &script]).output()
    } else {
        Command::new("ps").args(["-o", "rss=", "-p", &pid]).output()
    };
    let text = out.map(|o| String::from_utf8_lossy(&o.stdout).into_owned()).unwrap_or_default();
    let line = text
        .lines()
        .find_map(|l| {
            let t = l.trim();
            match t.find("Footprint:") {
                Some(i) => Some(t[i..].split('(').next().unwrap_or(t).trim().to_string()),
                None if !t.is_empty() && t.chars().all(|c| c.is_ascii_digit()) => Some(format!("{t} KB")),
                None => None,
            }
        })
        .unwrap_or_else(|| "?".to_string());
    println!("[mem] {tag}: {line}");
}

fn passages(count: usize, words: usize, seed: usize) -> Vec<String> {
    (0..count)
        .map(|i| {
            (0..words)
                .map(|w| format!("term{} ", (w * 7919 + i * 104_729 + seed) % 50_000))
                .collect()
        })
        .collect()
}

fn main() -> anyhow::Result<()> {
    let args: Vec<String> = std::env::args().collect();
    let cache = Path::new(args.get(1).expect("usage: embed_mem <cache_dir> [batches] [threads] [batch]"));
    let batches: usize = args.get(2).map(|s| s.parse()).transpose()?.unwrap_or(8);
    let threads: usize = args.get(3).map(|s| s.parse()).transpose()?.unwrap_or(4);
    let batch: usize = args.get(4).map(|s| s.parse()).transpose()?.unwrap_or(16);
    anyhow::ensure!(batches > 0 && batch > 0, "batches and batch size must be positive");
    println!("batches {batches}, threads {threads}, batch size {batch}");
    memory("start");
    let mut embedder = Embedder::new_with_fallback(cache, threads, &mut |m| println!("[load] {m}"))?;
    memory("model loaded");
    let mut seed = 0;
    for (name, words) in PHASES {
        let t = Instant::now();
        // the same passages whatever the batch size: 16 per round
        for _ in 0..batches {
            seed += 1;
            for chunk in passages(16, words, seed).chunks(batch) {
                embedder.embed_passages(chunk)?;
            }
        }
        let per16 = t.elapsed().as_millis() / batches as u128;
        memory(&format!("after {batches}x16 {name} passages ({per16} ms per 16)"));
    }
    drop(embedder);
    memory("embedder dropped");
    Ok(())
}
