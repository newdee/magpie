//! The embed queue and the incremental vector store (db::file_upkeep):
//! a pass embeds exactly the files whose text changed, and the store kept
//! up to date step by step holds what a full load would.
use magpie_core::rusqlite::{params, Connection};
use magpie_core::{db, embed, files, search};
use std::cell::Cell;

/// A stand-in model: a 4-dim unit vector from the passage text, so equal
/// text gives equal vectors and the store can be compared exactly.
fn vec_of(doc: &str) -> Vec<f32> {
    let h = embed::doc_hash(doc);
    let b = h.as_bytes();
    let mut v: Vec<f32> = (0..4).map(|i| b[i] as f32 - 80.0).collect();
    embed::normalize(&mut v);
    v
}

fn pass(conn: &Connection, calls: &Cell<usize>) -> usize {
    let mut fake = |docs: &[String]| {
        calls.set(calls.get() + docs.len());
        Ok(docs.iter().map(|d| vec_of(d)).collect())
    };
    files::embed_pending_files_with(conn, &mut fake, |_, _| {}, || {}).unwrap()
}

fn add(conn: &Connection, path: &str, content: Option<&str>) -> i64 {
    conn.execute(
        "INSERT INTO files(folder_id, path, name, ext, size, mtime, content) VALUES (1, ?1, ?1, 'txt', 1, 1, ?2)",
        params![path, content],
    )
    .unwrap();
    conn.last_insert_rowid()
}

fn chunk_rows(conn: &Connection, id: i64) -> i64 {
    conn.query_row("SELECT COUNT(*) FROM file_chunks WHERE file_id = ?1", [id], |r| r.get(0)).unwrap()
}

fn stored_hash(conn: &Connection, id: i64) -> Option<String> {
    conn.query_row("SELECT doc_hash FROM file_chunks WHERE file_id = ?1 LIMIT 1", [id], |r| r.get(0)).ok()
}

fn mem() -> Connection {
    let conn = db::open_in_memory().unwrap();
    conn.execute("INSERT INTO folders(path) VALUES ('/w')", []).unwrap();
    conn
}

#[test]
fn a_pass_embeds_exactly_the_files_whose_text_changed() {
    let conn = mem();
    let calls = Cell::new(0);
    let a = add(&conn, "/w/a", Some("alpha text"));
    let img = add(&conn, "/w/b.png", None);
    let c = add(&conn, "/w/c", Some("gamma text"));
    assert_eq!(files::embed_queue_len(&conn).unwrap(), 2, "text files only; an image has no text");
    assert_eq!(pass(&conn, &calls), 2);
    assert_eq!((chunk_rows(&conn, a), chunk_rows(&conn, c), chunk_rows(&conn, img)), (1, 1, 0));
    assert_eq!(files::embed_queue_len(&conn).unwrap(), 0);

    // nothing changed: no model run at all
    calls.set(0);
    assert_eq!(pass(&conn, &calls), 0);
    assert_eq!(calls.get(), 0);

    // columns that are not the text: not queued
    conn.execute("UPDATE files SET thumb = x'00', mtime = 5, ocr_mtime = 5, size = 9, changed = 7", []).unwrap();
    assert_eq!(files::embed_queue_len(&conn).unwrap(), 0);
    // the same text written again (the scan's upsert): not queued
    conn.execute("UPDATE files SET content = content, name = name, path = path", []).unwrap();
    assert_eq!(files::embed_queue_len(&conn).unwrap(), 0);

    // new text, then newer text: one row, its version moved
    conn.execute("UPDATE files SET content = 'alpha two' WHERE id = ?1", [a]).unwrap();
    conn.execute("UPDATE files SET content = 'alpha three' WHERE id = ?1", [a]).unwrap();
    let ver: i64 = conn.query_row("SELECT ver FROM embed_queue WHERE file_id = ?1", [a], |r| r.get(0)).unwrap();
    assert_eq!((files::embed_queue_len(&conn).unwrap(), ver), (1, 2));
    calls.set(0);
    assert_eq!(pass(&conn, &calls), 1);
    assert_eq!(calls.get(), 1);
    assert_eq!(stored_hash(&conn, a), Some(embed::doc_hash("/w/a\n/w/a\nalpha three")));

    // a move changes the passage (it carries the path): embedded again
    conn.execute("UPDATE files SET path = '/w/moved' WHERE id = ?1", [a]).unwrap();
    assert_eq!(pass(&conn, &calls), 1);
    assert_eq!(stored_hash(&conn, a), Some(embed::doc_hash("/w/a\n/w/moved\nalpha three")));

    // text gone (now over the size cap, say): its vectors go, no model run
    calls.set(0);
    conn.execute("UPDATE files SET content = NULL WHERE id = ?1", [c]).unwrap();
    assert_eq!(pass(&conn, &calls), 0);
    assert_eq!((chunk_rows(&conn, c), calls.get()), (0, 0));

    // a deleted file takes its queue row and its vectors, and the store hears of it
    conn.execute("UPDATE files SET content = 'alpha four' WHERE id = ?1", [a]).unwrap();
    conn.execute("DELETE FROM vec_dirty", []).unwrap();
    conn.execute("DELETE FROM files WHERE id = ?1", [a]).unwrap();
    assert_eq!((files::embed_queue_len(&conn).unwrap(), chunk_rows(&conn, a)), (0, 0));
    let dirty: i64 = conn
        .query_row("SELECT COUNT(*) FROM vec_dirty WHERE kind = 0 AND id = ?1", [a], |r| r.get(0))
        .unwrap();
    assert_eq!(dirty, 1, "the cascade's deletes reach the store too");
}

#[test]
fn the_full_text_entry_follows_only_name_path_and_content() {
    let conn = mem();
    let a = add(&conn, "/w/a", Some("quarterly figures"));
    let sql: String = conn
        .query_row("SELECT sql FROM sqlite_master WHERE type = 'trigger' AND name = 'files_au'", [], |r| r.get(0))
        .unwrap();
    assert!(sql.contains("UPDATE OF name, path, content"), "{sql}");
    conn.execute("UPDATE files SET thumb = x'00', mtime = 9 WHERE id = ?1", [a]).unwrap();
    assert_eq!(files::files_fts_search(&conn, "quarterly", 10).unwrap().len(), 1);
    conn.execute("UPDATE files SET content = 'annual figures' WHERE id = ?1", [a]).unwrap();
    assert!(files::files_fts_search(&conn, "quarterly", 10).unwrap().is_empty());
    assert_eq!(files::files_fts_search(&conn, "annual", 10).unwrap().len(), 1);
    conn.execute("UPDATE files SET name = 'renamed.txt' WHERE id = ?1", [a]).unwrap();
    assert_eq!(files::files_fts_search(&conn, "renamed", 10).unwrap().len(), 1);
    conn.execute("INSERT INTO files_fts(files_fts) VALUES ('integrity-check')", []).unwrap();
}

#[test]
fn text_that_changes_while_it_is_embedded_is_embedded_again() {
    let conn = mem();
    let a = add(&conn, "/w/a", Some("first words"));
    let changed = Cell::new(false);
    let mut fake = |docs: &[String]| {
        if !changed.replace(true) {
            // the watcher's scan writes the newer text meanwhile
            conn.execute("UPDATE files SET content = 'second words' WHERE id = ?1", [a]).unwrap();
        }
        Ok(docs.iter().map(|d| vec_of(d)).collect())
    };
    let n = files::embed_pending_files_with(&conn, &mut fake, |_, _| {}, || {}).unwrap();
    assert_eq!(n, 0, "the older text's vectors are not stored");
    assert_eq!(chunk_rows(&conn, a), 0);
    assert_eq!(files::embed_queue_len(&conn).unwrap(), 1, "the newer text is still queued");
    assert_eq!(pass(&conn, &Cell::new(0)), 1);
    assert_eq!(stored_hash(&conn, a), Some(embed::doc_hash("/w/a\n/w/a\nsecond words")));
}

#[test]
fn a_refresh_ends_on_rows_it_cannot_read_and_skips_broken_vectors() {
    let conn = mem();
    let a = add(&conn, "/w/a", Some("alpha"));
    let calls = Cell::new(0);
    pass(&conn, &calls);
    let mut store = search::VectorStore::load(&conn).unwrap();
    assert_eq!(store.file_chunks.len(), 1);
    // a kind from a newer build, and a chunk whose bytes do not match its dim
    conn.execute("INSERT INTO vec_dirty(kind, id) VALUES (7, 1)", []).unwrap();
    conn.execute(
        "INSERT INTO file_chunks(file_id, chunk_idx, doc_hash, dim, vec) VALUES (?1, 1, 'h', 4, x'0011')",
        [a],
    )
    .unwrap();
    store.refresh_files(&conn).unwrap(); // returns: every row it read is gone
    let left: i64 = conn.query_row("SELECT COUNT(*) FROM vec_dirty", [], |r| r.get(0)).unwrap();
    assert_eq!(left, 0);
    assert_eq!(store.file_chunks.len(), 1, "the broken chunk is skipped, the good one kept");
    assert_eq!(search::VectorStore::load(&conn).unwrap().file_chunks.len(), 1, "a full load agrees");
}

#[test]
fn a_file_the_model_fails_on_is_skipped_and_kept_and_many_in_a_row_stop_the_pass() {
    let conn = mem();
    let bad = add(&conn, "/w/bad", Some("poison"));
    let good = add(&conn, "/w/good", Some("fine text"));
    let mut picky = |docs: &[String]| {
        if docs.iter().any(|d| d.contains("poison")) {
            anyhow::bail!("the model refused");
        }
        Ok(docs.iter().map(|d| vec_of(d)).collect())
    };
    assert_eq!(files::embed_pending_files_with(&conn, &mut picky, |_, _| {}, || {}).unwrap(), 1);
    assert_eq!((chunk_rows(&conn, bad), chunk_rows(&conn, good)), (0, 1), "the file after it is not held up");
    assert_eq!(files::embed_queue_len(&conn).unwrap(), 1, "the failed one is tried again next pass");

    // a model that fails on everything ends the pass with its error
    for i in 0..4 {
        add(&conn, &format!("/w/more{i}"), Some("more"));
    }
    let mut broken = |_: &[String]| -> anyhow::Result<Vec<Vec<f32>>> { anyhow::bail!("no model") };
    let err = files::embed_pending_files_with(&conn, &mut broken, |_, _| {}, || {}).unwrap_err();
    assert!(format!("{err:#}").contains("no model"), "{err:#}");
    assert_eq!(files::embed_queue_len(&conn).unwrap(), 5, "nothing taken off the queue");
}

#[test]
fn an_index_from_before_the_queue_embeds_only_what_is_out_of_date() {
    let dir = std::env::temp_dir().join(format!("magpie-eq-boot-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let path = dir.join("i.db");
    let (fresh, stale, gone) = {
        let conn = db::open(&path).unwrap();
        conn.execute("INSERT INTO folders(path) VALUES ('/w')", []).unwrap();
        let fresh = add(&conn, "/w/fresh", Some("up to date"));
        let stale = add(&conn, "/w/stale", Some("edited since"));
        let gone = add(&conn, "/w/gone", Some("text that went"));
        let put = |id: i64, hash: &str| {
            conn.execute(
                "INSERT INTO file_chunks(file_id, chunk_idx, doc_hash, dim, vec) VALUES (?1, 0, ?2, 1, x'0000803f')",
                params![id, hash],
            )
            .unwrap();
        };
        put(fresh, &embed::doc_hash("/w/fresh\n/w/fresh\nup to date"));
        put(stale, "an older hash");
        put(gone, "an older hash");
        conn.execute("UPDATE files SET content = NULL WHERE id = ?1", [gone]).unwrap();
        // as a build before the queue left it
        conn.execute_batch("DELETE FROM embed_queue; DELETE FROM meta WHERE key = 'embed_queue';").unwrap();
        (fresh, stale, gone)
    };
    let conn = db::open(&path).unwrap();
    assert_eq!(files::embed_queue_len(&conn).unwrap(), 3, "every file with text or with vectors, once");
    let calls = Cell::new(0);
    assert_eq!(pass(&conn, &calls), 1, "only the stale one runs the model");
    assert_eq!(calls.get(), 1);
    assert_eq!(chunk_rows(&conn, fresh), 1);
    assert_eq!(stored_hash(&conn, stale), Some(embed::doc_hash("/w/stale\n/w/stale\nedited since")));
    assert_eq!(chunk_rows(&conn, gone), 0, "vectors of text that went are dropped");
    drop(conn);
    let conn = db::open(&path).unwrap();
    assert_eq!(files::embed_queue_len(&conn).unwrap(), 0, "the backfill runs once");
    drop(conn);
    let _ = std::fs::remove_dir_all(&dir);
}

/// Every owner the store holds, with its vectors, sorted: two stores hold
/// the same when these are equal.
type Ranked = (Vec<(i64, f32)>, Vec<(i64, f32)>, usize, usize);

fn top_all(store: &search::VectorStore, q: &[f32]) -> Ranked {
    (
        store.file_chunks.top(q, usize::MAX),
        store.images.top(q, usize::MAX),
        store.file_chunks.len(),
        store.images.len(),
    )
}

#[test]
fn a_store_kept_up_to_date_holds_what_a_full_load_would() {
    let conn = mem();
    let calls = Cell::new(0);
    // more files than one refresh step takes
    let long = "word ".repeat(1200); // several chunks
    let ids: Vec<i64> = (0..1300)
        .map(|i| add(&conn, &format!("/w/{i}"), Some(&format!("file {i} {}", if i % 7 == 0 { &long } else { "" }))))
        .collect();
    let put_image = |id: i64, v: &[f32]| {
        let bytes: Vec<u8> = v.iter().flat_map(|f| f.to_le_bytes()).collect();
        conn.execute(
            "INSERT INTO image_embeddings(file_id, doc_hash, dim, vec) VALUES (?1, 'h', ?2, ?3)
             ON CONFLICT(file_id) DO UPDATE SET dim = excluded.dim, vec = excluded.vec",
            params![id, v.len() as i64, bytes],
        )
        .unwrap();
    };
    put_image(ids[1], &vec_of("one"));
    put_image(ids[2], &vec_of("two"));
    let mut store = search::VectorStore::load(&conn).unwrap();
    assert_eq!(store.file_chunks.len(), 0);
    pass(&conn, &calls);
    store.refresh_files(&conn).unwrap();

    // edits, moves, deletions, images added, changed, failed and removed
    conn.execute("UPDATE files SET content = 'rewritten' WHERE id = ?1", [ids[7]]).unwrap();
    conn.execute("UPDATE files SET path = '/w/elsewhere' WHERE id = ?1", [ids[8]]).unwrap();
    conn.execute("DELETE FROM files WHERE id = ?1", [ids[14]]).unwrap();
    conn.execute("DELETE FROM files WHERE id = ?1", [ids[1]]).unwrap();
    put_image(ids[2], &vec_of("two again"));
    put_image(ids[3], &[]); // a failed image: dim 0, never searched
    // twice before the store reads it: the second upsert meets the first's
    // vec_dirty row (an INSERT OR IGNORE trigger failed there with UNIQUE)
    put_image(ids[4], &vec_of("for"));
    put_image(ids[4], &vec_of("four"));
    add(&conn, "/w/new", Some("brand new"));
    pass(&conn, &calls);
    store.refresh_files(&conn).unwrap();

    let full = search::VectorStore::load(&conn).unwrap();
    for q in ["one", "two again", "four", "brand new", "file 21"] {
        let q = vec_of(q);
        assert_eq!(top_all(&store, &q), top_all(&full, &q));
    }
    assert!(store.images.top(&vec_of("two again"), 1)[0].0 == ids[2]);
    assert_eq!(store.images.len(), 2, "two, four; one is deleted, three failed");
}
