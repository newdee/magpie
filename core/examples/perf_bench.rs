//! Timing and memory of the index and search paths on a real database copy.
//! Never point it at the app's own database: `db::open` migrates.
//!
//! perf_bench prepass <db>   the work an embed pass does before its first model run
//! perf_bench load <db>      loading the resident vector store
//! perf_bench search <db>    file searches, keyword only and with a vector
//! perf_bench synth <chunks> a vector scan over that many synthetic chunks

use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::Arc;
use std::time::Instant;

use magpie_core::{db, files, search};

/// Peak working set and private bytes of this process while `f` runs, in MB.
fn with_peak<T>(f: impl FnOnce() -> T) -> (T, u64, u64) {
    use sysinfo::{Pid, ProcessRefreshKind, ProcessesToUpdate, System};
    let done = Arc::new(AtomicBool::new(false));
    let (ws, private) = (Arc::new(AtomicU64::new(0)), Arc::new(AtomicU64::new(0)));
    let sampler = {
        let (done, ws, private) = (done.clone(), ws.clone(), private.clone());
        std::thread::spawn(move || {
            let pid = Pid::from_u32(std::process::id());
            let mut sys = System::new();
            loop {
                sys.refresh_processes_specifics(
                    ProcessesToUpdate::Some(&[pid]),
                    true,
                    ProcessRefreshKind::nothing().with_memory(),
                );
                if let Some(p) = sys.process(pid) {
                    ws.fetch_max(p.memory(), Ordering::SeqCst);
                    private.fetch_max(p.virtual_memory(), Ordering::SeqCst);
                }
                if done.load(Ordering::SeqCst) {
                    break;
                }
                std::thread::sleep(std::time::Duration::from_millis(20));
            }
        })
    };
    let out = f();
    done.store(true, Ordering::SeqCst);
    sampler.join().unwrap();
    let mb = |a: &AtomicU64| a.load(Ordering::SeqCst) / (1 << 20);
    (out, mb(&ws), mb(&private))
}

fn median_ms(mut f: impl FnMut(), runs: usize) -> f64 {
    let mut times: Vec<f64> = (0..runs)
        .map(|_| {
            let t = Instant::now();
            f();
            t.elapsed().as_secs_f64() * 1000.0
        })
        .collect();
    times.sort_by(f64::total_cmp);
    times[runs / 2]
}

/// A deterministic unit vector (xorshift), so runs compare.
fn unit_vec(seed: u64, dim: usize) -> Vec<f32> {
    let mut s = seed.wrapping_mul(0x9E37_79B9_7F4A_7C15) | 1;
    let mut v: Vec<f32> = (0..dim)
        .map(|_| {
            s ^= s << 13;
            s ^= s >> 7;
            s ^= s << 17;
            (s % 2000) as f32 / 1000.0 - 1.0
        })
        .collect();
    magpie_core::embed::normalize(&mut v);
    v
}

fn main() -> anyhow::Result<()> {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let what = args.first().map(String::as_str).unwrap_or("");
    match what {
        "prepass" => {
            // until the pass first asks the model for vectors; the stand-in
            // model then stops it
            let conn = db::open(std::path::Path::new(&args[1]))?;
            println!("queue: {} files", files::embed_queue_len(&conn)?);
            let t = Instant::now();
            let mut first: Option<f64> = None;
            let mut fake = |docs: &[String]| {
                first.get_or_insert(t.elapsed().as_secs_f64() * 1000.0);
                magpie_core::threads::stop(magpie_core::threads::Model::Text);
                Ok(docs.iter().map(|_| unit_vec(1, 384)).collect())
            };
            let (r, ws, private) = with_peak(|| files::embed_pending_files_with(&conn, &mut fake, |_, _| {}, || {}));
            r?;
            magpie_core::threads::resume(magpie_core::threads::Model::Text);
            println!(
                "prepass: first model run after {:.0} ms, peak working set {ws} MB, private {private} MB",
                first.unwrap_or(f64::NAN)
            );
        }
        "watcher" => {
            // a watcher pass after one file was saved: the queue holds it alone
            let conn = db::open(std::path::Path::new(&args[1]))?;
            conn.execute("DELETE FROM embed_queue", [])?;
            conn.execute(
                "UPDATE files SET content = content || ' saved' WHERE id = (SELECT MIN(id) FROM files WHERE content IS NOT NULL)",
                [],
            )?;
            let mut fake = |docs: &[String]| Ok(docs.iter().map(|_| unit_vec(1, 384)).collect());
            let t = Instant::now();
            let (n, ws, private) = with_peak(|| files::embed_pending_files_with(&conn, &mut fake, |_, _| {}, || {}));
            println!(
                "watcher pass: {} file embedded, {:.0} ms, peak working set {ws} MB, private {private} MB",
                n?,
                t.elapsed().as_secs_f64() * 1000.0
            );
        }
        "load" => {
            let conn = db::open(std::path::Path::new(&args[1]))?;
            let (_, ws0, p0) = with_peak(|| ());
            let t = Instant::now();
            let (store, ws, private) = with_peak(|| search::VectorStore::load(&conn));
            let store = store?;
            println!(
                "load: {} file chunks, {:.0} ms, peak working set {ws} MB (+{}), private {private} MB (+{})",
                store.file_chunks.len(),
                t.elapsed().as_secs_f64() * 1000.0,
                ws - ws0,
                private - p0
            );
        }
        "search" => {
            let conn = db::open(std::path::Path::new(&args[1]))?;
            let store = search::VectorStore::load(&conn)?;
            let qvec = unit_vec(7, 384);
            let queries = ["c", "co", "con", "contract", "agreement term", "合同", "季度报告", "zzqxv"];
            for q in queries {
                let fts = median_ms(
                    || {
                        search::search_files(&conn, &store, q, None, None, search::LocalScope::All, 50).unwrap();
                    },
                    5,
                );
                let hybrid = median_ms(
                    || {
                        search::search_files(&conn, &store, q, Some(&qvec), None, search::LocalScope::All, 50)
                            .unwrap();
                    },
                    5,
                );
                println!("search {q:>16}: keyword {fts:>8.1} ms, with vector {hybrid:>8.1} ms");
            }
            let scan = median_ms(
                || {
                    store.file_chunks.top(&qvec, 50);
                },
                9,
            );
            println!("vector scan over {} chunks: {scan:.1} ms", store.file_chunks.len());
            // the same input gives the same output, run to run
            let shown: Vec<String> = queries
                .iter()
                .flat_map(|q| {
                    search::search_files(&conn, &store, q, Some(&qvec), None, search::LocalScope::All, 50)
                        .unwrap()
                        .into_iter()
                        .map(|h| format!("{} {:.6}", h.id, h.score))
                })
                .chain(store.file_chunks.top(&qvec, 50).iter().map(|(id, s)| format!("{id} {s:.6}")))
                .collect();
            println!("results fingerprint: {} ({} rows)", magpie_core::embed::doc_hash(&shown.join("\n")), shown.len());
        }
        "open" => {
            // the first open after an upgrade migrates; later ones do not
            for _ in 0..2 {
                let t = Instant::now();
                drop(db::open(std::path::Path::new(&args[1]))?);
                println!("open: {:.0} ms", t.elapsed().as_secs_f64() * 1000.0);
            }
        }
        "fts" => {
            let conn = db::open(std::path::Path::new(&args[1]))?;
            let v: String = conn.query_row("SELECT sqlite_version()", [], |r| r.get(0))?;
            println!("sqlite {v}");
            for q in ["c", "contract", "合同", "zzqxv"] {
                let mut n = 0;
                let ms = median_ms(|| n = files::files_fts_search(&conn, q, 50).unwrap().len(), 3);
                println!("files_fts_search {q:>10}: {ms:>8.1} ms, {n} hits");
            }
        }
        "drop-folder" => {
            // the biggest folder removed: the cascade marks every owner dirty,
            // and the store takes them out step by step
            let conn = db::open(std::path::Path::new(&args[1]))?;
            let mut store = search::VectorStore::load(&conn)?;
            let (folder, files): (i64, i64) = conn.query_row(
                "SELECT folder_id, COUNT(*) FROM files GROUP BY folder_id ORDER BY 2 DESC LIMIT 1",
                [],
                |r| Ok((r.get(0)?, r.get(1)?)),
            )?;
            let before = store.file_chunks.len();
            let t = Instant::now();
            conn.execute("DELETE FROM files WHERE folder_id = ?1", [folder])?;
            let delete = t.elapsed().as_secs_f64() * 1000.0;
            let dirty: i64 = conn.query_row("SELECT COUNT(*) FROM vec_dirty", [], |r| r.get(0))?;
            let t = Instant::now();
            store.refresh_files(&conn)?;
            println!(
                "drop-folder: {files} files, delete {delete:.0} ms, {dirty} dirty owners, refresh {:.0} ms, chunks {before} -> {}",
                t.elapsed().as_secs_f64() * 1000.0,
                store.file_chunks.len()
            );
        }
        "synth-old" => {
            // the per-vector layout and scan the store had before
            let n: usize = args[1].parse()?;
            let (pairs, ws, private) = with_peak(|| {
                (0..n).map(|i| ((i / 16) as i64, unit_vec(i as u64 + 1, 384))).collect::<Vec<_>>()
            });
            println!("synth-old: {n} chunks, peak working set {ws} MB, private {private} MB");
            let qvec = unit_vec(7, 384);
            let scan = median_ms(
                || {
                    search::top_similar_grouped(&pairs, &qvec, 50);
                },
                5,
            );
            println!("old vector scan over {n} chunks: {scan:.1} ms");
        }
        "synth" => {
            let n: usize = args[1].parse()?;
            let dim = 384;
            let per_file = 16;
            let (store, ws, private) = with_peak(|| {
                let mut store = search::VectorStore::empty();
                let mut buf = Vec::with_capacity(per_file * dim);
                for i in 0..n {
                    buf.extend(unit_vec(i as u64 + 1, dim));
                    if buf.len() == per_file * dim || i + 1 == n {
                        store.file_chunks.put((i / per_file) as i64, Some((dim, std::mem::take(&mut buf))));
                    }
                }
                store
            });
            println!("synth: {} chunks, peak working set {ws} MB, private {private} MB", store.file_chunks.len());
            let qvec = unit_vec(7, dim);
            let scan = median_ms(
                || {
                    store.file_chunks.top(&qvec, 50);
                },
                9,
            );
            println!("vector scan over {n} chunks: {scan:.1} ms");
        }
        _ => anyhow::bail!("usage: perf_bench prepass|load|search <db> | synth <chunks>"),
    }
    Ok(())
}
