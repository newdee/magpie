//! How many CPU threads each ONNX session (text embedding, image embedding,
//! OCR) may use. One knob in meta, applied to every session at load time;
//! the app reloads the models when it changes.
//!
//! Without a cap ONNX Runtime takes every core it can see, which turns an
//! embed pass on a 32-core desktop into a 32-thread burst that the user
//! notices. Measured there with e5-small (chunks per second at cores used):
//! 1 thread 4.5 at 1.0, 4 threads 14.7 at 3.8, all 32 threads 26 at 21.8.
//! Four threads keep over half the throughput for under a fifth of the CPU
//! and leave the machine responsive; "every core" stays one click away for
//! a first index of a big folder.
//!
//! Also who gets a model when: the stop flags a reload uses, `want` for a
//! pass waiting for a model, and [`query_vector`], which gets a search its
//! query vector from the pass holding the model.

use crate::db;
use rusqlite::Connection;
use std::sync::atomic::{AtomicBool, Ordering};

pub const META_KEY: &str = "index_threads";

/// The CPU execution provider every ONNX session uses (text embedding, image
/// embedding, OCR), with ONNX Runtime's memory arena switched off.
///
/// The arena keeps the peak of every batch a session has ever run and never
/// hands it back, so a long-running app ends up holding the largest batch's
/// working memory forever: that was most of the gigabytes in issue #4.
/// Measured on e5-small after four batches of 16 passages at 512 tokens:
/// arena on 1910 MB private, arena off 784 MB, the model's own size. Speed
/// did not suffer: a batch took 1803 ms with the arena and 1432 ms without,
/// a single query 10.2 ms and 3.4 ms.
pub fn cpu_provider() -> ort::ep::ExecutionProviderDispatch {
    ort::ep::CPU::default().with_arena_allocator(false).build()
}

/// Which execution providers ONNX Runtime may add on its own: none. `ort`
/// sets `MaxEfficiency` on every new session, and on macOS that registers
/// CoreML beside [`cpu_provider`]. CoreML then runs the model and keeps
/// buffers for every input shape it meets: e5-small grew to a 15 GB
/// footprint within eight batches of 16 passages on a Mac, where Windows
/// (no CoreML) stays at 0.8 GB.
pub const DEVICE_POLICY: ort::session::builder::AutoDevicePolicy =
    ort::session::builder::AutoDevicePolicy::PreferCPU;

/// A session builder on [`cpu_provider`] alone, `threads` intra-op threads:
/// the one every ONNX session that is not fastembed's starts from (fastembed's
/// get [`DEVICE_POLICY`] through its own options).
pub fn session_builder(
    env: &ort::environment::Environment,
    threads: usize,
) -> anyhow::Result<ort::session::builder::SessionBuilder> {
    ort::session::Session::builder(env)?
        .with_auto_device(DEVICE_POLICY)
        .map_err(|e| anyhow::anyhow!("device policy: {e}"))?
        .with_intra_threads(threads)
        .map_err(|e| anyhow::anyhow!("intra threads: {e}"))?
        .with_execution_providers([cpu_provider()])
        .map_err(|e| anyhow::anyhow!("cpu provider: {e}"))
}

/// The model an embed pass drives. Each has its own stop flag, so reloading
/// one never interrupts a pass on the other. (OCR has none: its passes take
/// the engine per item, so a reload swaps it in between two items anyway.)
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Model {
    Text,
    Image,
}

static STOP: [AtomicBool; 2] = [const { AtomicBool::new(false) }; 2];

/// Ask every pass driving `model` to end at its next item. A pass holds the
/// model for its whole run, so without this a reload would wait for the run
/// to finish, at the old thread count, before it could swap the session in.
/// The reload's own catch-up pass then picks up where the run stopped.
pub fn stop(model: Model) {
    STOP[model as usize].store(true, Ordering::SeqCst);
}

/// Let passes on `model` run again: the reload swapped its session in, or
/// gave up. Every reload path must end here, or nothing embeds again.
pub fn resume(model: Model) {
    STOP[model as usize].store(false, Ordering::SeqCst);
}

/// Checked by the passes once per item (per batch where they batch): a
/// reload wants the model, or another pass is waiting for it.
pub fn stopping(model: Model) -> bool {
    if STOP[model as usize].load(Ordering::SeqCst) {
        return true;
    }
    if WAITING[model as usize].load(Ordering::SeqCst) > 0 {
        YIELDED[model as usize].store(true, Ordering::SeqCst);
        return true;
    }
    false
}

/// Passes blocked on a model's lock right now (see [`want`]).
static WAITING: [std::sync::atomic::AtomicUsize; 2] =
    [const { std::sync::atomic::AtomicUsize::new(0) }; 2];
/// Set when a long pass gave the model up for a waiter; its caller resumes.
static YIELDED: [AtomicBool; 2] = [const { AtomicBool::new(false) }; 2];

/// Say that this pass is about to wait for `model`. While the guard lives,
/// the long background passes (the startup catch-up, a stars sync) end at
/// their next batch and hand the lock over, instead of holding it for
/// minutes: a first launch spent about three minutes embedding browser
/// history, and a folder added meanwhile was not indexed until it finished.
/// Drop the guard once the lock is held.
pub fn want(model: Model) -> WantGuard {
    WAITING[model as usize].fetch_add(1, Ordering::SeqCst);
    WantGuard(model)
}

pub struct WantGuard(Model);

impl Drop for WantGuard {
    fn drop(&mut self) {
        WAITING[self.0 as usize].fetch_sub(1, Ordering::SeqCst);
    }
}

/// Is a pass waiting for `model`?
pub fn waited_for(model: Model) -> bool {
    WAITING[model as usize].load(Ordering::SeqCst) > 0
}

/// Did a pass stop early for a waiter since the last call? Clears the flag.
/// A caller that sees true runs the pass again once the waiter is served.
pub fn take_yielded(model: Model) -> bool {
    YIELDED[model as usize].swap(false, Ordering::SeqCst)
}

// ---------- query vectors while a pass holds the model ----------
//
// A search needs one query vector (a few ms), but an embed pass holds the
// model for its whole run: hours on a first index of a big folder. Taking
// the model away (`want`) would end the pass and throw away the file it was
// on, at every keystroke. Instead the search leaves its text here and the
// pass answers it between two runs of the model: in `Embedder::embed_passages`
// every few passages, and in `Siglip::embed_dynamic` before every image.

/// How long a search waits for a query vector from a model a pass holds
/// before it ranks by keywords alone. A pass answers within one model run
/// (four passages, or one image): measured on 4 threads during a first
/// index, 147 searches waited a median 239 ms, at most 549 ms.
pub const QUERY_WAIT: std::time::Duration = std::time::Duration::from_millis(1500);

enum Asked {
    /// On the desk, not yet picked up.
    Waiting,
    /// A pass is computing it.
    Taken,
    Done(Option<Vec<f32>>),
    /// The search stopped waiting; a pass skips it.
    Gone,
}

struct Ask {
    text: String,
    state: std::sync::Mutex<Asked>,
    ready: std::sync::Condvar,
}

/// Searches waiting for a query vector, per model.
static DESK: [std::sync::Mutex<Vec<std::sync::Arc<Ask>>>; 2] =
    [const { std::sync::Mutex::new(Vec::new()) }; 2];

fn lock<T>(m: &std::sync::Mutex<T>) -> std::sync::MutexGuard<'_, T> {
    m.lock().unwrap_or_else(|e| e.into_inner())
}

/// Answer the searches waiting for `model`'s query vector. Called by long
/// runs on the model between two model runs, with the model in hand.
pub fn answer_queries(model: Model, mut embed: impl FnMut(&str) -> anyhow::Result<Vec<f32>>) {
    let asks = {
        let mut desk = lock(&DESK[model as usize]);
        if desk.is_empty() {
            return;
        }
        std::mem::take(&mut *desk)
    };
    for ask in asks {
        {
            let mut state = lock(&ask.state);
            if !matches!(*state, Asked::Waiting) {
                continue;
            }
            *state = Asked::Taken;
        }
        let v = embed(&ask.text).ok();
        *lock(&ask.state) = Asked::Done(v);
        ask.ready.notify_all();
    }
}

/// A query vector from the model in `slot`: at once when the model is free,
/// otherwise from the pass holding it (see [`answer_queries`]), or from the
/// model itself if the pass lets it go meanwhile. None when no model is
/// loaded, the model fails, nothing answers within [`QUERY_WAIT`], or
/// `wanted` turns false while it waits (a newer keystroke replaced the
/// search: the pass then does not spend a model run on it).
pub fn query_vector<E>(
    slot: &std::sync::Mutex<Option<E>>,
    model: Model,
    text: &str,
    wanted: impl Fn() -> bool,
    embed: impl Fn(&mut E, &str) -> anyhow::Result<Vec<f32>>,
) -> Option<Vec<f32>> {
    query_vector_within(slot, model, text, QUERY_WAIT, wanted, embed)
}

fn query_vector_within<E>(
    slot: &std::sync::Mutex<Option<E>>,
    model: Model,
    text: &str,
    wait: std::time::Duration,
    wanted: impl Fn() -> bool,
    embed: impl Fn(&mut E, &str) -> anyhow::Result<Vec<f32>>,
) -> Option<Vec<f32>> {
    // a poisoned slot is a model that panicked: no vector, like a busy one
    if let Ok(mut held) = slot.try_lock() {
        return held.as_mut().and_then(|e| embed(e, text).ok());
    }
    let ask = std::sync::Arc::new(Ask {
        text: text.to_owned(),
        state: std::sync::Mutex::new(Asked::Waiting),
        ready: std::sync::Condvar::new(),
    });
    lock(&DESK[model as usize]).push(ask.clone());
    let deadline = std::time::Instant::now() + wait;
    let mut state = lock(&ask.state);
    loop {
        match &mut *state {
            Asked::Done(v) => return v.take(),
            Asked::Waiting => {
                // the pass may have ended and let the model go
                if let Ok(mut held) = slot.try_lock() {
                    *state = Asked::Gone;
                    drop(state);
                    lock(&DESK[model as usize]).retain(|a| !std::sync::Arc::ptr_eq(a, &ask));
                    return held.as_mut().and_then(|e| embed(e, text).ok());
                }
            }
            Asked::Taken | Asked::Gone => {}
        }
        let now = std::time::Instant::now();
        if now >= deadline || !wanted() {
            if matches!(*state, Asked::Waiting) {
                *state = Asked::Gone;
                drop(state);
                lock(&DESK[model as usize]).retain(|a| !std::sync::Arc::ptr_eq(a, &ask));
            }
            return None;
        }
        // short slices: a model let go is noticed without an answer to wake us
        let slice = (deadline - now).min(std::time::Duration::from_millis(20));
        state = ask.ready.wait_timeout(state, slice).unwrap_or_else(|e| e.into_inner()).0;
    }
}

/// Applied when nothing is stored.
pub const DEFAULT: usize = 4;

/// Logical cores on this machine (1 when the OS will not say).
pub fn cores() -> usize {
    std::thread::available_parallelism().map(|n| n.get()).unwrap_or(1)
}

/// Turn the stored setting into a thread count: `None` is the default cap,
/// `0` means every core, `n` means `n`. Always within `1..=cores`.
pub fn resolve(setting: Option<usize>, cores: usize) -> usize {
    let cores = cores.max(1);
    match setting {
        None => DEFAULT.min(cores),
        Some(0) => cores,
        Some(n) => n.min(cores),
    }
}

/// What the settings page shows: the stored choice clamped to the machine,
/// with `0` kept as "every core" so that choice stays selectable.
pub fn displayed(setting: Option<usize>, cores: usize) -> usize {
    match setting {
        Some(0) => 0,
        other => resolve(other, cores),
    }
}

/// The raw stored setting, if any (unparseable values count as unset).
pub fn setting(conn: &Connection) -> Option<usize> {
    db::meta_get(conn, META_KEY).ok().flatten().and_then(|v| v.parse().ok())
}

/// The thread count to load sessions with right now.
pub fn from_meta(conn: &Connection) -> usize {
    resolve(setting(conn), cores())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn default_caps_at_four_but_never_above_the_machine() {
        assert_eq!(resolve(None, 32), 4);
        assert_eq!(resolve(None, 4), 4);
        assert_eq!(resolve(None, 2), 2);
        assert_eq!(resolve(None, 1), 1);
    }

    #[test]
    fn zero_means_every_core() {
        assert_eq!(resolve(Some(0), 32), 32);
        assert_eq!(resolve(Some(0), 1), 1);
    }

    #[test]
    fn explicit_counts_are_clamped_to_the_machine() {
        assert_eq!(resolve(Some(2), 32), 2);
        assert_eq!(resolve(Some(8), 32), 8);
        assert_eq!(resolve(Some(8), 6), 6);
        assert_eq!(resolve(Some(1), 6), 1);
        assert_eq!(resolve(Some(usize::MAX), 6), 6);
    }

    #[test]
    fn a_machine_reporting_zero_cores_still_gets_one_thread() {
        assert_eq!(resolve(None, 0), 1);
        assert_eq!(resolve(Some(0), 0), 1);
        assert_eq!(resolve(Some(3), 0), 1);
    }

    #[test]
    fn the_settings_page_sees_the_clamped_choice_with_zero_kept() {
        assert_eq!(displayed(None, 32), 4);
        assert_eq!(displayed(None, 2), 2);
        assert_eq!(displayed(Some(0), 32), 0, "'every core' stays selectable");
        assert_eq!(displayed(Some(8), 32), 8);
        assert_eq!(displayed(Some(8), 6), 6, "imported from a bigger machine");
    }

    #[test]
    fn stop_flags_are_per_model_and_off_by_default() {
        // one test for both flags: they are process-global
        assert!(!stopping(Model::Text) && !stopping(Model::Image));
        stop(Model::Text);
        assert!(stopping(Model::Text), "text passes are told to stop");
        assert!(!stopping(Model::Image), "image passes are not");
        resume(Model::Text);
        stop(Model::Image);
        assert!(!stopping(Model::Text) && stopping(Model::Image));
        resume(Model::Image);
        assert!(!stopping(Model::Text) && !stopping(Model::Image));

        // a waiter makes the long passes let go, and says so once
        assert!(!take_yielded(Model::Text));
        {
            let _w = want(Model::Text);
            assert!(waited_for(Model::Text) && !waited_for(Model::Image));
            assert!(stopping(Model::Text), "the running pass ends its batch");
            assert!(!stopping(Model::Image), "the image passes are unaffected");
        }
        assert!(!waited_for(Model::Text), "the guard is gone once the lock is held");
        assert!(!stopping(Model::Text), "the waiter's own pass runs undisturbed");
        assert!(take_yielded(Model::Text), "the background pass learns it gave way");
        assert!(!take_yielded(Model::Text), "and only once");
        // a reload stop is not a yield: the caller must not loop on it
        stop(Model::Text);
        assert!(stopping(Model::Text));
        assert!(!take_yielded(Model::Text));
        resume(Model::Text);
        // two waiters: the flag holds until both have their lock
        let a = want(Model::Image);
        let b = want(Model::Image);
        drop(a);
        assert!(waited_for(Model::Image));
        drop(b);
        assert!(!waited_for(Model::Image));
    }

    /// Every case in one test: the desk is process-global.
    #[test]
    fn a_search_gets_its_query_vector_while_a_pass_holds_the_model() {
        use std::sync::atomic::AtomicUsize;
        use std::sync::{Arc, Mutex};
        use std::time::{Duration, Instant};
        // the "model": a counter of query runs; the vector is the text length
        let slot: Arc<Mutex<Option<Arc<AtomicUsize>>>> = Arc::new(Mutex::new(Some(Arc::new(AtomicUsize::new(0)))));
        let runs = slot.lock().unwrap().as_ref().unwrap().clone();
        let embed = |c: &mut Arc<AtomicUsize>, t: &str| {
            c.fetch_add(1, Ordering::SeqCst);
            Ok(vec![t.len() as f32])
        };
        let long = Duration::from_secs(5);
        let yes = || true;

        // a free model answers at once, with no pass involved
        assert_eq!(query_vector_within(&slot, Model::Text, "abc", long, yes, embed), Some(vec![3.0]));
        assert_eq!(runs.load(Ordering::SeqCst), 1);

        // a pass holds the model and answers between its runs
        let (held_tx, held_rx) = std::sync::mpsc::channel();
        let (stop_tx, stop_rx) = std::sync::mpsc::channel::<()>();
        let pass = {
            let slot = slot.clone();
            std::thread::spawn(move || {
                let mut g = slot.lock().unwrap();
                held_tx.send(()).unwrap();
                while stop_rx.try_recv().is_err() {
                    let m = g.as_mut().unwrap();
                    answer_queries(Model::Text, |t| embed(m, t));
                    std::thread::sleep(Duration::from_millis(30)); // a "model run"
                }
            })
        };
        held_rx.recv().unwrap();
        let t = Instant::now();
        assert_eq!(query_vector_within(&slot, Model::Text, "hello", long, yes, embed), Some(vec![5.0]));
        assert!(t.elapsed() < Duration::from_secs(1), "answered between runs: {:?}", t.elapsed());
        // the other model's desk is separate: nothing answers it
        let t = Instant::now();
        let other: Mutex<Option<Arc<AtomicUsize>>> = Mutex::new(None);
        let _hold_other = other.lock().unwrap();
        assert_eq!(query_vector_within(&other, Model::Image, "x", Duration::from_millis(100), yes, embed), None);
        assert!(t.elapsed() >= Duration::from_millis(100), "it waited its time out");
        drop(_hold_other);
        stop_tx.send(()).unwrap();
        pass.join().unwrap();
        assert_eq!(runs.load(Ordering::SeqCst), 2);

        // a holder that never answers: no vector after the wait, and the
        // ask is withdrawn, so a pass that comes later does not compute it
        let g = slot.lock().unwrap();
        let t = Instant::now();
        let waiter = {
            let slot = slot.clone();
            std::thread::spawn(move || query_vector_within(&slot, Model::Text, "late", Duration::from_millis(150), yes, embed))
        };
        assert_eq!(waiter.join().unwrap(), None);
        assert!(t.elapsed() >= Duration::from_millis(150));
        let mut g = g;
        let m = g.as_mut().unwrap();
        answer_queries(Model::Text, |t| embed(m, t));
        drop(g);
        assert_eq!(runs.load(Ordering::SeqCst), 2, "a withdrawn ask is not computed");
        assert!(lock(&DESK[Model::Text as usize]).is_empty());
        // the race where a pass took the desk just before the search gave up:
        // the ask is in the pass's hands but marked gone, and is skipped
        let gone = std::sync::Arc::new(Ask {
            text: "gone".into(),
            state: Mutex::new(Asked::Gone),
            ready: std::sync::Condvar::new(),
        });
        lock(&DESK[Model::Text as usize]).push(gone.clone());
        let mut g = slot.lock().unwrap();
        let m = g.as_mut().unwrap();
        answer_queries(Model::Text, |t| embed(m, t));
        drop(g);
        assert_eq!(runs.load(Ordering::SeqCst), 2, "an ask marked gone is not computed");
        assert!(matches!(*lock(&gone.state), Asked::Gone));

        // a newer keystroke replaces the search while it waits: it stops
        // waiting at once and withdraws, so the pass does not compute it
        let g = slot.lock().unwrap();
        let replaced = Arc::new(std::sync::atomic::AtomicBool::new(false));
        let t = Instant::now();
        let waiter = {
            let (slot, replaced) = (slot.clone(), replaced.clone());
            std::thread::spawn(move || {
                query_vector_within(&slot, Model::Text, "stale", long, || !replaced.load(Ordering::SeqCst), embed)
            })
        };
        std::thread::sleep(Duration::from_millis(60));
        replaced.store(true, Ordering::SeqCst);
        assert_eq!(waiter.join().unwrap(), None);
        assert!(t.elapsed() < Duration::from_secs(1), "not the whole wait: {:?}", t.elapsed());
        assert!(lock(&DESK[Model::Text as usize]).is_empty(), "the ask left the desk");
        let mut g = g;
        let m = g.as_mut().unwrap();
        answer_queries(Model::Text, |t| embed(m, t));
        drop(g);
        assert_eq!(runs.load(Ordering::SeqCst), 2, "a replaced search is not computed");

        // a holder that lets go without answering: the search takes the model
        let g = slot.lock().unwrap();
        let waiter = {
            let slot = slot.clone();
            std::thread::spawn(move || query_vector_within(&slot, Model::Text, "freed", long, yes, embed))
        };
        std::thread::sleep(Duration::from_millis(60));
        let t = Instant::now();
        drop(g);
        assert_eq!(waiter.join().unwrap(), Some(vec![5.0]));
        assert!(t.elapsed() < Duration::from_secs(1));
        assert_eq!(runs.load(Ordering::SeqCst), 3);
        assert!(lock(&DESK[Model::Text as usize]).is_empty(), "the ask left the desk");

        // no model loaded: no vector, no wait
        let empty: Mutex<Option<Arc<AtomicUsize>>> = Mutex::new(None);
        let t = Instant::now();
        assert_eq!(query_vector_within(&empty, Model::Text, "x", long, yes, embed), None);
        assert!(t.elapsed() < Duration::from_millis(100));

        // a model that fails: no vector
        let failing = |_: &mut Arc<AtomicUsize>, _: &str| -> anyhow::Result<Vec<f32>> { anyhow::bail!("model failed") };
        assert_eq!(query_vector_within(&slot, Model::Text, "x", long, yes, failing), None);
    }

    #[test]
    fn stored_values_round_trip_and_junk_is_unset() {
        let conn = db::open_in_memory().unwrap();
        assert_eq!(setting(&conn), None);
        db::meta_set(&conn, META_KEY, "8").unwrap();
        assert_eq!(setting(&conn), Some(8));
        db::meta_set(&conn, META_KEY, "0").unwrap();
        assert_eq!(setting(&conn), Some(0));
        db::meta_set(&conn, META_KEY, "lots").unwrap();
        assert_eq!(setting(&conn), None, "junk falls back to the default cap");
        assert!(from_meta(&conn) >= 1);
    }
}
