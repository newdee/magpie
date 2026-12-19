//! A pass told to stop mid-file (a model reload, or another pass waiting
//! for the model) stores nothing for that file and leaves it queued. Its
//! own binary: the stop flag is process-wide.
use magpie_core::rusqlite::params;
use magpie_core::threads::{self, Model};
use magpie_core::{db, files};

#[test]
fn a_pass_stopped_mid_file_leaves_it_queued_and_the_next_one_finishes_it() {
    let conn = db::open_in_memory().unwrap();
    conn.execute("INSERT INTO folders(path) VALUES ('/w')", []).unwrap();
    // many batches of passages: the pass checks the flag between them
    let long = "line of text\n".repeat(8000);
    conn.execute(
        "INSERT INTO files(folder_id, path, name, size, mtime, content) VALUES (1, '/w/long', 'long', 1, 1, ?1)",
        params![long],
    )
    .unwrap();
    let mut batches = 0;
    let mut stop_after_one = |docs: &[String]| {
        batches += 1;
        threads::stop(Model::Text); // a reload wants the model
        Ok(docs.iter().map(|_| vec![1.0f32]).collect())
    };
    let n = files::embed_pending_files_with(&conn, &mut stop_after_one, |_, _| {}, || {}).unwrap();
    assert_eq!((n, batches), (0, 1));
    let rows: i64 = conn.query_row("SELECT COUNT(*) FROM file_chunks", [], |r| r.get(0)).unwrap();
    assert_eq!(rows, 0, "no file is left with part of its chunks");
    assert_eq!(files::embed_queue_len(&conn).unwrap(), 1);

    threads::resume(Model::Text);
    let mut model = |docs: &[String]| Ok(docs.iter().map(|_| vec![1.0f32]).collect());
    assert_eq!(files::embed_pending_files_with(&conn, &mut model, |_, _| {}, || {}).unwrap(), 1);
    let rows: i64 = conn.query_row("SELECT COUNT(*) FROM file_chunks", [], |r| r.get(0)).unwrap();
    assert!(rows > 16, "every chunk stored: {rows}");
    assert_eq!(files::embed_queue_len(&conn).unwrap(), 0);
}
