//! SQLite storage: repos, FTS5 index, embeddings, metadata.

use anyhow::{Context, Result};
use rusqlite::{params, Connection, OptionalExtension};
use serde::{Deserialize, Serialize};
use std::path::Path;

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Repo {
    pub id: i64,
    pub full_name: String,
    pub description: Option<String>,
    pub language: Option<String>,
    pub topics: Vec<String>,
    pub stars: i64,
    pub html_url: String,
    pub homepage: Option<String>,
    pub archived: bool,
    pub fork: bool,
    pub starred_at: Option<String>,
    pub pushed_at: Option<String>,
}

/// Sync-relevant state of a stored repo.
pub struct RepoSyncState {
    pub id: i64,
    pub pushed_at: Option<String>,
    pub readme_pushed_at: Option<String>,
    pub readme_etag: Option<String>,
    pub has_readme: bool,
}

pub fn open(path: &Path) -> Result<Connection> {
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent)?;
    }
    let conn = Connection::open(path).context("open sqlite db")?;
    conn.busy_timeout(std::time::Duration::from_secs(5))?;
    conn.pragma_update(None, "journal_mode", "WAL")?;
    conn.pragma_update(None, "synchronous", "NORMAL")?;
    conn.pragma_update(None, "foreign_keys", "ON")?;
    migrate(&conn)?;
    Ok(conn)
}

pub fn open_in_memory() -> Result<Connection> {
    let conn = Connection::open_in_memory()?;
    conn.pragma_update(None, "foreign_keys", "ON")?;
    migrate(&conn)?;
    Ok(conn)
}

/// Bring the schema up to date. Every open runs it, and the indexer, the
/// bookmark sync and the video pass open the database at the same moment, so
/// it runs as one write transaction: a second open waits for the first
/// (busy_timeout) instead of interleaving with it. Several steps check and
/// then change (drop and remake a trigger, add a missing column), and two
/// opens interleaving them failed with `already exists` or `duplicate column`.
fn migrate(conn: &Connection) -> Result<()> {
    use rusqlite::functions::FunctionFlags;
    conn.create_scalar_function(
        "magpie_hebrew_terms",
        1,
        FunctionFlags::SQLITE_UTF8
            | FunctionFlags::SQLITE_DETERMINISTIC
            | FunctionFlags::SQLITE_INNOCUOUS,
        |ctx| {
            let text = ctx
                .get_raw(0)
                .as_str()
                .map_err(|e| rusqlite::Error::UserFunctionError(Box::new(e)))?;
            Ok(crate::hebrew::index_terms(text))
        },
    )?;
    let tx = rusqlite::Transaction::new_unchecked(conn, rusqlite::TransactionBehavior::Immediate)
        .context("start the migration")?;
    migrate_steps(&tx)?;
    tx.commit().context("commit the migration")
}

fn migrate_steps(conn: &Connection) -> Result<()> {
    // additive migration for dbs created before thumbnails existed
    let _ = conn.execute("ALTER TABLE files ADD COLUMN thumb BLOB", []);
    // mtime at which OCR last ran for this file (NULL = never); files are
    // re-OCRed when their mtime moves past it
    let _ = conn.execute("ALTER TABLE files ADD COLUMN ocr_mtime INTEGER", []);
    let _ = conn.execute("ALTER TABLE video_shots ADD COLUMN ocr_text TEXT", []);
    let _ = conn.execute("ALTER TABLE clips ADD COLUMN pinned INTEGER NOT NULL DEFAULT 0", []);
    conn.execute_batch(
        r#"
        CREATE TABLE IF NOT EXISTS meta (
            key   TEXT PRIMARY KEY,
            value TEXT NOT NULL
        );

        CREATE TABLE IF NOT EXISTS repos (
            id               INTEGER PRIMARY KEY,
            full_name        TEXT NOT NULL,
            description      TEXT,
            language         TEXT,
            topics           TEXT NOT NULL DEFAULT '[]',
            stars            INTEGER NOT NULL DEFAULT 0,
            html_url         TEXT NOT NULL,
            homepage         TEXT,
            archived         INTEGER NOT NULL DEFAULT 0,
            fork             INTEGER NOT NULL DEFAULT 0,
            starred_at       TEXT,
            pushed_at        TEXT,
            readme           TEXT,
            readme_etag      TEXT,
            readme_pushed_at TEXT
        );

        CREATE VIRTUAL TABLE IF NOT EXISTS repo_fts USING fts5(
            full_name, description, topics, readme,
            content='repos', content_rowid='id', tokenize='unicode61'
        );

        CREATE TRIGGER IF NOT EXISTS repos_ai AFTER INSERT ON repos BEGIN
            INSERT INTO repo_fts(rowid, full_name, description, topics, readme)
            VALUES (new.id, new.full_name, new.description, new.topics, new.readme);
        END;
        CREATE TRIGGER IF NOT EXISTS repos_ad AFTER DELETE ON repos BEGIN
            INSERT INTO repo_fts(repo_fts, rowid, full_name, description, topics, readme)
            VALUES ('delete', old.id, old.full_name, old.description, old.topics, old.readme);
        END;
        CREATE TRIGGER IF NOT EXISTS repos_au AFTER UPDATE ON repos BEGIN
            INSERT INTO repo_fts(repo_fts, rowid, full_name, description, topics, readme)
            VALUES ('delete', old.id, old.full_name, old.description, old.topics, old.readme);
            INSERT INTO repo_fts(rowid, full_name, description, topics, readme)
            VALUES (new.id, new.full_name, new.description, new.topics, new.readme);
        END;

        -- pre-1.0 schema step: repo single-vector embeddings replaced by
        -- chunked ones; dropped vectors rebuild on the next embed pass
        DROP TABLE IF EXISTS embeddings;

        CREATE TABLE IF NOT EXISTS repo_chunks (
            repo_id   INTEGER NOT NULL REFERENCES repos(id) ON DELETE CASCADE,
            chunk_idx INTEGER NOT NULL,
            doc_hash  TEXT NOT NULL,
            dim       INTEGER NOT NULL,
            vec       BLOB NOT NULL,
            PRIMARY KEY (repo_id, chunk_idx)
        );

        CREATE INDEX IF NOT EXISTS idx_repos_starred_at ON repos(starred_at DESC);

        -- local file search: only explicitly added folders are ever scanned
        CREATE TABLE IF NOT EXISTS folders (
            id   INTEGER PRIMARY KEY AUTOINCREMENT,
            path TEXT NOT NULL UNIQUE
        );

        CREATE TABLE IF NOT EXISTS files (
            id        INTEGER PRIMARY KEY AUTOINCREMENT,
            folder_id INTEGER NOT NULL REFERENCES folders(id) ON DELETE CASCADE,
            path      TEXT NOT NULL UNIQUE,
            name      TEXT NOT NULL,
            ext       TEXT,
            size      INTEGER NOT NULL,
            mtime     INTEGER NOT NULL,
            content   TEXT,
            thumb     BLOB,
            ocr_mtime INTEGER,
            changed   INTEGER
        );

        CREATE VIRTUAL TABLE IF NOT EXISTS files_fts USING fts5(
            name, path, content,
            content='files', content_rowid='id', tokenize='unicode61'
        );

        CREATE TRIGGER IF NOT EXISTS files_ai AFTER INSERT ON files BEGIN
            INSERT INTO files_fts(rowid, name, path, content)
            VALUES (new.id, new.name, new.path, new.content);
        END;
        CREATE TRIGGER IF NOT EXISTS files_ad AFTER DELETE ON files BEGIN
            INSERT INTO files_fts(files_fts, rowid, name, path, content)
            VALUES ('delete', old.id, old.name, old.path, old.content);
        END;
        CREATE TRIGGER IF NOT EXISTS files_au AFTER UPDATE ON files BEGIN
            INSERT INTO files_fts(files_fts, rowid, name, path, content)
            VALUES ('delete', old.id, old.name, old.path, old.content);
            INSERT INTO files_fts(rowid, name, path, content)
            VALUES (new.id, new.name, new.path, new.content);
        END;

        -- the folders search (dir_search.rs) works its list out from the files and
        -- keeps it until this counter moves: every way a file comes, goes or
        -- moves passes through these, whichever code path did it
        CREATE TRIGGER IF NOT EXISTS files_rev_ai AFTER INSERT ON files BEGIN
            INSERT INTO meta(key, value) VALUES ('files_rev', '1')
            ON CONFLICT(key) DO UPDATE SET value = CAST(value AS INTEGER) + 1;
        END;
        CREATE TRIGGER IF NOT EXISTS files_rev_ad AFTER DELETE ON files BEGIN
            INSERT INTO meta(key, value) VALUES ('files_rev', '1')
            ON CONFLICT(key) DO UPDATE SET value = CAST(value AS INTEGER) + 1;
        END;

        -- pre-1.0 schema step: single-vector-per-file replaced by chunks;
        -- dropped vectors rebuild automatically on the next index pass
        DROP TABLE IF EXISTS file_embeddings;

        CREATE TABLE IF NOT EXISTS file_chunks (
            file_id   INTEGER NOT NULL REFERENCES files(id) ON DELETE CASCADE,
            chunk_idx INTEGER NOT NULL,
            doc_hash  TEXT NOT NULL,
            dim       INTEGER NOT NULL,
            vec       BLOB NOT NULL,
            PRIMARY KEY (file_id, chunk_idx)
        );

        -- browser bookmarks, mirrored from local browser stores
        CREATE TABLE IF NOT EXISTS bookmarks (
            id       INTEGER PRIMARY KEY AUTOINCREMENT,
            url      TEXT NOT NULL,
            title    TEXT NOT NULL,
            folder   TEXT NOT NULL DEFAULT '',
            browser  TEXT NOT NULL,
            added_at INTEGER,
            UNIQUE(browser, url, folder, title)
        );

        CREATE VIRTUAL TABLE IF NOT EXISTS bookmarks_fts USING fts5(
            title, url, folder,
            content='bookmarks', content_rowid='id', tokenize='unicode61'
        );

        CREATE TRIGGER IF NOT EXISTS bookmarks_ai AFTER INSERT ON bookmarks BEGIN
            INSERT INTO bookmarks_fts(rowid, title, url, folder)
            VALUES (new.id, new.title, new.url, new.folder);
        END;
        CREATE TRIGGER IF NOT EXISTS bookmarks_ad AFTER DELETE ON bookmarks BEGIN
            INSERT INTO bookmarks_fts(bookmarks_fts, rowid, title, url, folder)
            VALUES ('delete', old.id, old.title, old.url, old.folder);
        END;
        CREATE TRIGGER IF NOT EXISTS bookmarks_au AFTER UPDATE ON bookmarks BEGIN
            INSERT INTO bookmarks_fts(bookmarks_fts, rowid, title, url, folder)
            VALUES ('delete', old.id, old.title, old.url, old.folder);
            INSERT INTO bookmarks_fts(rowid, title, url, folder)
            VALUES (new.id, new.title, new.url, new.folder);
        END;

        CREATE TABLE IF NOT EXISTS bookmark_vecs (
            bookmark_id INTEGER PRIMARY KEY REFERENCES bookmarks(id) ON DELETE CASCADE,
            doc_hash    TEXT NOT NULL,
            dim         INTEGER NOT NULL,
            vec         BLOB NOT NULL
        );

        -- browser history, mirrored from local history stores (top pages only)
        CREATE TABLE IF NOT EXISTS history (
            id          INTEGER PRIMARY KEY AUTOINCREMENT,
            url         TEXT NOT NULL,
            title       TEXT NOT NULL,
            browser     TEXT NOT NULL,
            visit_count INTEGER NOT NULL DEFAULT 1,
            last_visit  INTEGER,
            UNIQUE(browser, url)
        );

        -- search results list every browser holding a URL (and frecency
        -- looks hits up by URL)
        CREATE INDEX IF NOT EXISTS bookmarks_url ON bookmarks(url);
        CREATE INDEX IF NOT EXISTS history_url ON history(url);

        CREATE VIRTUAL TABLE IF NOT EXISTS history_fts USING fts5(
            title, url,
            content='history', content_rowid='id', tokenize='unicode61'
        );

        CREATE TRIGGER IF NOT EXISTS history_ai AFTER INSERT ON history BEGIN
            INSERT INTO history_fts(rowid, title, url) VALUES (new.id, new.title, new.url);
        END;
        CREATE TRIGGER IF NOT EXISTS history_ad AFTER DELETE ON history BEGIN
            INSERT INTO history_fts(history_fts, rowid, title, url)
            VALUES ('delete', old.id, old.title, old.url);
        END;
        CREATE TRIGGER IF NOT EXISTS history_au AFTER UPDATE ON history BEGIN
            INSERT INTO history_fts(history_fts, rowid, title, url)
            VALUES ('delete', old.id, old.title, old.url);
            INSERT INTO history_fts(rowid, title, url) VALUES (new.id, new.title, new.url);
        END;

        CREATE TABLE IF NOT EXISTS history_vecs (
            history_id INTEGER PRIMARY KEY REFERENCES history(id) ON DELETE CASCADE,
            doc_hash   TEXT NOT NULL,
            dim        INTEGER NOT NULL,
            vec        BLOB NOT NULL
        );

        -- clipboard history (opt-in; text only). content_hash dedupes repeats.
        CREATE TABLE IF NOT EXISTS clips (
            id           INTEGER PRIMARY KEY AUTOINCREMENT,
            content      TEXT NOT NULL,
            content_hash TEXT NOT NULL UNIQUE,
            first_copied INTEGER NOT NULL,
            last_copied  INTEGER NOT NULL,
            copy_count   INTEGER NOT NULL DEFAULT 1,
            -- pinned clips float to the top and survive count/age pruning
            pinned       INTEGER NOT NULL DEFAULT 0
        );

        CREATE VIRTUAL TABLE IF NOT EXISTS clips_fts USING fts5(
            content,
            content='clips', content_rowid='id', tokenize='unicode61'
        );

        CREATE TRIGGER IF NOT EXISTS clips_ai AFTER INSERT ON clips BEGIN
            INSERT INTO clips_fts(rowid, content) VALUES (new.id, new.content);
        END;
        CREATE TRIGGER IF NOT EXISTS clips_ad AFTER DELETE ON clips BEGIN
            INSERT INTO clips_fts(clips_fts, rowid, content)
            VALUES ('delete', old.id, old.content);
        END;
        CREATE TRIGGER IF NOT EXISTS clips_au AFTER UPDATE ON clips BEGIN
            INSERT INTO clips_fts(clips_fts, rowid, content)
            VALUES ('delete', old.id, old.content);
            INSERT INTO clips_fts(rowid, content) VALUES (new.id, new.content);
        END;

        CREATE TABLE IF NOT EXISTS clip_vecs (
            clip_id  INTEGER PRIMARY KEY REFERENCES clips(id) ON DELETE CASCADE,
            doc_hash TEXT NOT NULL,
            dim      INTEGER NOT NULL,
            vec      BLOB NOT NULL
        );

        -- SigLIP space for images; separate from the e5 text space by design.
        -- dim = 0 marks "tried and failed" (corrupt file), so it is not retried.
        CREATE TABLE IF NOT EXISTS image_embeddings (
            file_id  INTEGER PRIMARY KEY REFERENCES files(id) ON DELETE CASCADE,
            doc_hash TEXT NOT NULL,
            dim      INTEGER NOT NULL,
            vec      BLOB NOT NULL
        );

        -- video shot index: per-file bookkeeping + one row per representative
        -- frame, each carrying its shot's time range and a SigLIP vector
        CREATE TABLE IF NOT EXISTS video_index (
            file_id     INTEGER PRIMARY KEY REFERENCES files(id) ON DELETE CASCADE,
            mtime       INTEGER NOT NULL,
            duration_ms INTEGER NOT NULL DEFAULT 0,
            shot_count  INTEGER NOT NULL DEFAULT 0,
            indexed_at  INTEGER
        );
        CREATE TABLE IF NOT EXISTS video_shots (
            id        INTEGER PRIMARY KEY AUTOINCREMENT,
            file_id   INTEGER NOT NULL REFERENCES files(id) ON DELETE CASCADE,
            start_ms  INTEGER NOT NULL,
            end_ms    INTEGER NOT NULL,
            ts_ms     INTEGER NOT NULL,
            thumb     TEXT,
            embedding BLOB,
            model     TEXT,
            -- OCR of the representative frame: NULL = not attempted yet,
            -- '' = attempted, no readable text
            ocr_text  TEXT
        );
        CREATE INDEX IF NOT EXISTS idx_video_shots_file ON video_shots(file_id);

        -- frecency: how often/recently the user picked a result. Keys are
        -- stable identities (path/url/target/repo id), never row ids.
        CREATE TABLE IF NOT EXISTS hit_stats (
            kind      TEXT NOT NULL,
            key       TEXT NOT NULL,
            uses      INTEGER NOT NULL DEFAULT 0,
            last_used INTEGER NOT NULL DEFAULT 0,
            PRIMARY KEY (kind, key)
        );

        -- things the user asked the daily recall card never to show again
        CREATE TABLE IF NOT EXISTS recall_skip (
            kind TEXT NOT NULL,
            key  TEXT NOT NULL,
            PRIMARY KEY (kind, key)
        );
        "#,
    )
    .context("run migrations")?;

    // only a real move: the indexer's upsert writes folder_id back unchanged
    // on every content change. A build of 2026-10-21 made it without the
    // WHEN, so that one is remade. Only then: dropping and remaking it on
    // every open changed the schema each time, and a write on another
    // connection that met the change failed with "no such table: clips"
    // (FTS5 tables do not recover from a schema change mid-statement).
    let rev_au: Option<String> = conn
        .query_row("SELECT sql FROM sqlite_master WHERE type = 'trigger' AND name = 'files_rev_au'", [], |r| r.get(0))
        .optional()?;
    if !rev_au.is_some_and(|sql| sql.contains("WHEN")) {
        conn.execute_batch(
            r#"
            DROP TRIGGER IF EXISTS files_rev_au;
            CREATE TRIGGER files_rev_au AFTER UPDATE OF path, folder_id ON files
            WHEN old.path IS NOT new.path OR old.folder_id IS NOT new.folder_id BEGIN
                INSERT INTO meta(key, value) VALUES ('files_rev', '1')
                ON CONFLICT(key) DO UPDATE SET value = CAST(value AS INTEGER) + 1;
            END;
            "#,
        )?;
    }

    // additive column migrations (SQLite has no ADD COLUMN IF NOT EXISTS):
    // clips grew image support in 0.1.19
    ensure_column(conn, "clips", "kind", "TEXT NOT NULL DEFAULT 'text'")?;
    ensure_column(conn, "clips", "image", "BLOB")?;
    ensure_column(conn, "clips", "thumb", "TEXT")?;
    ensure_column(conn, "clips", "width", "INTEGER")?;
    ensure_column(conn, "clips", "height", "INTEGER")?;
    // when a file last arrived or changed: the later of its mtime and its
    // creation time, since a copied or unzipped file keeps an old mtime (on
    // Windows; APFS moves the birth time back with it, so macOS cannot tell).
    // Rows indexed before it existed get their mtime, once, and only those
    // from the last week: older ones can never reach the list, and every
    // row updated here also rewrites its full-text entry (files_au).
    if ensure_column(conn, "files", "changed", "INTEGER")? {
        conn.execute(
            "UPDATE files SET changed = mtime WHERE mtime >= CAST(strftime('%s', 'now') AS INTEGER) - 8 * 86400",
            [],
        )?;
    }
    conn.execute("CREATE INDEX IF NOT EXISTS idx_files_changed ON files(changed)", [])?;
    // the last full walk could not open the folder (files::index_folders)
    ensure_column(conn, "folders", "unreachable", "INTEGER NOT NULL DEFAULT 0")?;
    // web preview details (#13): the earliest visit a browser still keeps,
    // and the page summary Firefox records; filled by the next history sync
    ensure_column(conn, "history", "first_visit", "INTEGER")?;
    ensure_column(conn, "history", "description", "TEXT")?;
    ensure_column(conn, "files", "text_embed_dirty", "INTEGER NOT NULL DEFAULT 1")?;
    conn.execute_batch(
        "CREATE INDEX IF NOT EXISTS idx_files_text_embed_pending
         ON files(id) WHERE text_embed_dirty = 1 AND content IS NOT NULL;",
    )?;
    conn.execute_batch(CHANGED_FILE_TEXT_TRIGGER)?;
    conn.execute_batch(CHANGED_FILE_VECTORS_TRIGGER)?;
    ensure_column(conn, "files", "ocr_revision", "TEXT")?;
    ensure_column(conn, "files", "thumb_revision", "INTEGER NOT NULL DEFAULT 0")?;
    ensure_column(conn, "files", "ocr_attempt_revision", "TEXT")?;
    ensure_column(conn, "video_shots", "ocr_revision", "TEXT")?;
    ensure_column(conn, "video_shots", "ocr_attempt_revision", "TEXT")?;
    // zips indexed before their entry lists were: once, mark them changed so
    // the next walk reads them again (the walk re-reads a file whose mtime
    // differs from the index's)
    if meta_get(conn, "zip_listing")?.as_deref() != Some("1") {
        conn.execute("UPDATE files SET mtime = -1 WHERE lower(ext) = 'zip' AND content IS NULL", [])?;
        meta_set(conn, "zip_listing", "1")?;
    }
    conn.execute_batch(
        r#"
        -- SigLIP vectors for image clips (text clips stay in clip_vecs/e5)
        CREATE TABLE IF NOT EXISTS clip_image_vecs (
            clip_id INTEGER PRIMARY KEY REFERENCES clips(id) ON DELETE CASCADE,
            dim     INTEGER NOT NULL,
            vec     BLOB NOT NULL
        );

        -- app icons across launches (apps::IconCache): a row stays valid
        -- while the app's stamp (its modification time) is unchanged; a
        -- NULL image records that the OS had no icon for it
        CREATE TABLE IF NOT EXISTS app_icons (
            target TEXT PRIMARY KEY,
            stamp  INTEGER NOT NULL,
            mime   TEXT,
            image  BLOB
        );
        "#,
    )?;
    repair_unc_folders(conn)?;
    migrate_hebrew_index(conn)?;
    migrate_vector_namespaces(conn)?;
    migrate_legacy_text_model(conn)?;
    Ok(())
}

const CHANGED_FILE_TEXT_TRIGGER: &str = "
    CREATE TRIGGER IF NOT EXISTS mark_changed_file_text_embedding
    AFTER UPDATE OF content, name, path ON files
    WHEN new.content IS NOT old.content OR new.name IS NOT old.name
      OR new.path IS NOT old.path BEGIN
        UPDATE files SET text_embed_dirty = 1 WHERE id = new.id;
        DELETE FROM file_chunks WHERE file_id = new.id;
    END;";

const CHANGED_FILE_VECTORS_TRIGGER: &str = "
    CREATE TRIGGER IF NOT EXISTS invalidate_changed_file_vectors
    AFTER UPDATE OF mtime, size ON files
    WHEN new.mtime IS NOT old.mtime OR new.size IS NOT old.size BEGIN
        DELETE FROM image_embeddings WHERE file_id = old.id;
        DELETE FROM video_shots WHERE file_id = old.id;
        DELETE FROM video_index WHERE file_id = old.id;
    END;";

/// Key file and image vectors by the model that produced them, so vectors
/// from another model, revision or export are never compared with the
/// active space and survive until a replacement has been built.
const LEGACY_TEXT_MODEL_CHECK: &str = "legacy_text_model_check";

/// Profiles from before the Base default ran E5 Small without recording
/// it. One that was used then (the evidence `semantic::choice` reads, or
/// the switch already on) keeps Small; an unused one gets the default.
/// Runs once, on a new profile's first open too, so later use never pins it.
fn migrate_legacy_text_model(conn: &Connection) -> Result<()> {
    if meta_get(conn, LEGACY_TEXT_MODEL_CHECK)?.as_deref() == Some("1") {
        return Ok(());
    }
    let used: bool = conn.query_row(
        "SELECT EXISTS(SELECT 1 FROM repo_chunks) OR EXISTS(SELECT 1 FROM file_chunks)
             OR EXISTS(SELECT 1 FROM bookmark_vecs) OR EXISTS(SELECT 1 FROM history_vecs)
             OR EXISTS(SELECT 1 FROM clip_vecs) OR EXISTS(SELECT 1 FROM image_embeddings)
             OR EXISTS(SELECT 1 FROM folders)
             OR EXISTS(SELECT 1 FROM meta WHERE key = 'token' OR (key = 'semantic' AND value = '1'))",
        [],
        |r| r.get(0),
    )?;
    if used && meta_get(conn, crate::models::TEXT_MODEL_META)?.is_none() {
        meta_set(conn, crate::models::TEXT_MODEL_META, crate::models::LEGACY_TEXT_KEY)?;
    }
    meta_set(conn, LEGACY_TEXT_MODEL_CHECK, "1")?;
    Ok(())
}

fn migrate_vector_namespaces(conn: &Connection) -> Result<()> {
    const KEY: &str = "vector_namespaces";
    if meta_get(conn, KEY)?.as_deref() == Some("1") {
        return Ok(());
    }
    // Earlier builds wiped image vectors whenever this id changed, so the
    // surviving rows all belong to the recorded model.
    let image_model = meta_get(conn, "image_embed_model")?
        .unwrap_or_else(|| "unrecorded".into());
    // A rename re-parses triggers that name the replaced tables.
    conn.execute_batch(
        "DROP TRIGGER IF EXISTS mark_changed_file_text_embedding;
         DROP TRIGGER IF EXISTS invalidate_changed_file_vectors;
         CREATE TABLE file_chunks_ns (
             file_id   INTEGER NOT NULL REFERENCES files(id) ON DELETE CASCADE,
             model     TEXT NOT NULL,
             chunk_idx INTEGER NOT NULL,
             doc_hash  TEXT NOT NULL,
             dim       INTEGER NOT NULL,
             vec       BLOB NOT NULL,
             PRIMARY KEY (file_id, model, chunk_idx)
         );
         CREATE TABLE image_embeddings_ns (
             file_id  INTEGER NOT NULL REFERENCES files(id) ON DELETE CASCADE,
             model    TEXT NOT NULL,
             doc_hash TEXT NOT NULL,
             dim      INTEGER NOT NULL,
             vec      BLOB NOT NULL,
             PRIMARY KEY (file_id, model)
         );",
    )?;
    conn.execute(
        "INSERT INTO file_chunks_ns SELECT file_id, ?1, chunk_idx, doc_hash, dim, vec FROM file_chunks",
        [crate::embed::TEXT_EMBED_MODEL_ID],
    )?;
    conn.execute(
        "INSERT INTO image_embeddings_ns SELECT file_id, ?1, doc_hash, dim, vec FROM image_embeddings",
        [image_model],
    )?;
    conn.execute_batch(
        "DROP TABLE file_chunks;
         ALTER TABLE file_chunks_ns RENAME TO file_chunks;
         DROP TABLE image_embeddings;
         ALTER TABLE image_embeddings_ns RENAME TO image_embeddings;",
    )?;
    conn.execute_batch(CHANGED_FILE_TEXT_TRIGGER)?;
    conn.execute_batch(CHANGED_FILE_VECTORS_TRIGGER)?;
    meta_set(conn, KEY, "1")?;
    Ok(())
}

fn migrate_hebrew_index(conn: &Connection) -> Result<()> {
    const KEY: &str = "file_hebrew_index";
    if meta_get(conn, KEY)?.as_deref() == Some("1") {
        return Ok(());
    }
    conn.execute_batch(
        "ALTER TABLE files ADD COLUMN he_terms TEXT AS (
            magpie_hebrew_terms(name || ' ' || path || ' ' || coalesce(content, ''))
         ) VIRTUAL;
         DROP TRIGGER files_ai;
         DROP TRIGGER files_ad;
         DROP TRIGGER files_au;
         DROP TABLE files_fts;
         CREATE VIRTUAL TABLE files_fts USING fts5(
             name, path, content, he_terms,
             content='files', content_rowid='id', tokenize='unicode61'
         );
         CREATE TRIGGER files_ai AFTER INSERT ON files BEGIN
             INSERT INTO files_fts(rowid, name, path, content, he_terms)
             VALUES (new.id, new.name, new.path, new.content, new.he_terms);
         END;
         CREATE TRIGGER files_ad AFTER DELETE ON files BEGIN
             INSERT INTO files_fts(files_fts, rowid, name, path, content, he_terms)
             VALUES ('delete', old.id, old.name, old.path, old.content, old.he_terms);
         END;
         CREATE TRIGGER files_au AFTER UPDATE ON files
             WHEN old.id IS NOT new.id OR old.name IS NOT new.name
               OR old.path IS NOT new.path OR old.content IS NOT new.content BEGIN
             INSERT INTO files_fts(files_fts, rowid, name, path, content, he_terms)
             VALUES ('delete', old.id, old.name, old.path, old.content, old.he_terms);
             INSERT INTO files_fts(rowid, name, path, content, he_terms)
             VALUES (new.id, new.name, new.path, new.content, new.he_terms);
         END;
         INSERT INTO files_fts(files_fts) VALUES ('rebuild');
         INSERT INTO files_fts(files_fts, rank) VALUES ('integrity-check', 1);",
    ).context("rebuild the file index with Hebrew search terms")?;
    meta_set(conn, KEY, "1")?;
    Ok(())
}

/// Folders added from a network share before issue #29 was fixed were
/// stored as `UNC\server\share\..`: the verbatim `\\?\UNC\` with only `\\?\`
/// cut off, a relative path that walks no files. Give them back their
/// `\\server\share\..` form; the next walk fills them in. Should that path be
/// in the list already, the broken row goes (it never held a file).
fn repair_unc_folders(conn: &Connection) -> Result<()> {
    const BROKEN: &str = "substr(path, 1, 4) = 'UNC\\'";
    conn.execute(
        &format!("UPDATE OR IGNORE folders SET path = '\\\\' || substr(path, 5) WHERE {BROKEN}"),
        [],
    )?;
    conn.execute(
        &format!("DELETE FROM files WHERE folder_id IN (SELECT id FROM folders WHERE {BROKEN})"),
        [],
    )?;
    conn.execute(&format!("DELETE FROM folders WHERE {BROKEN}"), [])?;
    Ok(())
}

/// ALTER TABLE … ADD COLUMN, only when the column is missing. True when it
/// was added just now.
fn ensure_column(conn: &Connection, table: &str, col: &str, ddl: &str) -> Result<bool> {
    let mut stmt = conn.prepare(&format!("PRAGMA table_info({table})"))?;
    let existing: Vec<String> = stmt
        .query_map([], |r| r.get::<_, String>(1))?
        .collect::<rusqlite::Result<_>>()?;
    if existing.iter().any(|c| c == col) {
        return Ok(false);
    }
    conn.execute(&format!("ALTER TABLE {table} ADD COLUMN {col} {ddl}"), [])?;
    Ok(true)
}

// ---------- meta ----------

/// A transaction that takes the write lock at BEGIN (IMMEDIATE), where the
/// busy timeout covers the wait. A deferred one that writes after another
/// connection committed fails at once with SQLITE_BUSY_SNAPSHOT (517), no
/// waiting: the bookmark sync hit that during first-start indexing.
pub fn write_tx(conn: &Connection) -> Result<rusqlite::Transaction<'_>> {
    Ok(rusqlite::Transaction::new_unchecked(conn, rusqlite::TransactionBehavior::Immediate)?)
}

pub fn meta_get(conn: &Connection, key: &str) -> Result<Option<String>> {
    Ok(conn
        .query_row("SELECT value FROM meta WHERE key = ?1", [key], |r| {
            r.get(0)
        })
        .optional()?)
}

pub fn meta_set(conn: &Connection, key: &str, value: &str) -> Result<()> {
    conn.execute(
        "INSERT INTO meta(key, value) VALUES (?1, ?2)
         ON CONFLICT(key) DO UPDATE SET value = excluded.value",
        params![key, value],
    )?;
    Ok(())
}

/// Whether GitHub turned the stored token down (401) the last time it was
/// used. Set by a failed sync, cleared by a sync that gets through and by a
/// new token; while set, the launch sync does not try the dead token again.
pub fn token_rejected(conn: &Connection) -> Result<bool> {
    Ok(meta_get(conn, "token_rejected")?.as_deref() == Some("1"))
}

pub fn set_token_rejected(conn: &Connection, rejected: bool) -> Result<()> {
    meta_set(conn, "token_rejected", if rejected { "1" } else { "0" })
}

/// The verdict of a sync that used `token`, recorded only while `token` is
/// still the stored one: one statement, so a new token saved while the sync
/// ran is never marked by the old one's 401. Returns whether it was recorded.
pub fn set_token_rejected_for(conn: &Connection, token: &str, rejected: bool) -> Result<bool> {
    let n = conn.execute(
        "INSERT INTO meta(key, value)
         SELECT 'token_rejected', ?2 WHERE (SELECT value FROM meta WHERE key = 'token') = ?1
         ON CONFLICT(key) DO UPDATE SET value = excluded.value",
        params![token, if rejected { "1" } else { "0" }],
    )?;
    Ok(n > 0)
}

/// Disconnect GitHub (issue #6): the token, the account name, the star
/// index with its READMEs and vectors, and which repos were opened. One
/// transaction, so a crash leaves either the old account or none.
pub fn forget_github(conn: &mut Connection) -> Result<()> {
    let tx = conn.transaction_with_behavior(rusqlite::TransactionBehavior::Immediate)?;
    tx.execute("DELETE FROM meta WHERE key IN ('token', 'username', 'last_sync', 'token_rejected')", [])?;
    tx.execute("DELETE FROM repos", [])?; // chunks and FTS rows follow (cascade, trigger)
    tx.execute("DELETE FROM hit_stats WHERE kind = 'repo'", [])?;
    tx.commit()?;
    Ok(())
}

// ---------- repos ----------

pub fn upsert_repo(conn: &Connection, repo: &Repo) -> Result<()> {
    let topics = serde_json::to_string(&repo.topics)?;
    conn.execute(
        r#"
        INSERT INTO repos (id, full_name, description, language, topics, stars,
                           html_url, homepage, archived, fork, starred_at, pushed_at)
        VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12)
        ON CONFLICT(id) DO UPDATE SET
            full_name = excluded.full_name,
            description = excluded.description,
            language = excluded.language,
            topics = excluded.topics,
            stars = excluded.stars,
            html_url = excluded.html_url,
            homepage = excluded.homepage,
            archived = excluded.archived,
            fork = excluded.fork,
            starred_at = excluded.starred_at,
            pushed_at = excluded.pushed_at
        "#,
        params![
            repo.id,
            repo.full_name,
            repo.description,
            repo.language,
            topics,
            repo.stars,
            repo.html_url,
            repo.homepage,
            repo.archived as i64,
            repo.fork as i64,
            repo.starred_at,
            repo.pushed_at,
        ],
    )?;
    Ok(())
}

/// Delete repos whose id is NOT in `keep` (unstarred). Returns number removed.
pub fn delete_repos_not_in(conn: &mut Connection, keep: &[i64]) -> Result<usize> {
    let tx = conn.transaction_with_behavior(rusqlite::TransactionBehavior::Immediate)?;
    tx.execute("CREATE TEMP TABLE IF NOT EXISTS keep_ids (id INTEGER PRIMARY KEY)", [])?;
    tx.execute("DELETE FROM keep_ids", [])?;
    {
        let mut stmt = tx.prepare("INSERT OR IGNORE INTO keep_ids(id) VALUES (?1)")?;
        for id in keep {
            stmt.execute([id])?;
        }
    }
    let removed = tx.execute(
        "DELETE FROM repos WHERE id NOT IN (SELECT id FROM keep_ids)",
        [],
    )?;
    tx.execute("DELETE FROM keep_ids", [])?;
    tx.commit()?;
    Ok(removed)
}

pub fn repo_sync_states(conn: &Connection) -> Result<Vec<RepoSyncState>> {
    let mut stmt = conn.prepare(
        "SELECT id, pushed_at, readme_pushed_at, readme_etag, readme IS NOT NULL FROM repos",
    )?;
    let rows = stmt
        .query_map([], |r| {
            Ok(RepoSyncState {
                id: r.get(0)?,
                pushed_at: r.get(1)?,
                readme_pushed_at: r.get(2)?,
                readme_etag: r.get(3)?,
                has_readme: r.get(4)?,
            })
        })?
        .collect::<rusqlite::Result<Vec<_>>>()?;
    Ok(rows)
}

pub fn set_readme(
    conn: &Connection,
    repo_id: i64,
    readme: Option<&str>,
    etag: Option<&str>,
    pushed_at: Option<&str>,
) -> Result<()> {
    conn.execute(
        "UPDATE repos SET readme = ?2, readme_etag = ?3, readme_pushed_at = ?4 WHERE id = ?1",
        params![repo_id, readme, etag, pushed_at],
    )?;
    Ok(())
}

/// Mark readme as still-fresh (etag 304) without touching content.
pub fn touch_readme(conn: &Connection, repo_id: i64, pushed_at: Option<&str>) -> Result<()> {
    conn.execute(
        "UPDATE repos SET readme_pushed_at = ?2 WHERE id = ?1",
        params![repo_id, pushed_at],
    )?;
    Ok(())
}

fn row_to_repo(r: &rusqlite::Row<'_>) -> rusqlite::Result<Repo> {
    let topics_json: String = r.get(4)?;
    Ok(Repo {
        id: r.get(0)?,
        full_name: r.get(1)?,
        description: r.get(2)?,
        language: r.get(3)?,
        topics: serde_json::from_str(&topics_json).unwrap_or_default(),
        stars: r.get(5)?,
        html_url: r.get(6)?,
        homepage: r.get(7)?,
        archived: r.get::<_, i64>(8)? != 0,
        fork: r.get::<_, i64>(9)? != 0,
        starred_at: r.get(10)?,
        pushed_at: r.get(11)?,
    })
}

const REPO_COLS: &str = "id, full_name, description, language, topics, stars, \
                         html_url, homepage, archived, fork, starred_at, pushed_at";

/// Fetch repos by id, preserving the order of `ids`.
pub fn repos_by_ids(conn: &Connection, ids: &[i64]) -> Result<Vec<Repo>> {
    let mut out = Vec::with_capacity(ids.len());
    let mut stmt = conn.prepare(&format!("SELECT {REPO_COLS} FROM repos WHERE id = ?1"))?;
    for id in ids {
        if let Some(repo) = stmt.query_row([id], row_to_repo).optional()? {
            out.push(repo);
        }
    }
    Ok(out)
}

pub fn recent_repos(conn: &Connection, limit: usize) -> Result<Vec<Repo>> {
    let mut stmt = conn.prepare(&format!(
        "SELECT {REPO_COLS} FROM repos ORDER BY starred_at DESC, id DESC LIMIT ?1"
    ))?;
    let rows = stmt
        .query_map([limit as i64], row_to_repo)?
        .collect::<rusqlite::Result<Vec<_>>>()?;
    Ok(rows)
}

pub fn repo_count(conn: &Connection) -> Result<i64> {
    Ok(conn.query_row("SELECT COUNT(*) FROM repos", [], |r| r.get(0))?)
}

/// (id, composed-doc source fields) for docs whose embedding is missing or stale.
pub struct EmbedCandidate {
    pub id: i64,
    pub full_name: String,
    pub description: Option<String>,
    pub topics: Vec<String>,
    pub language: Option<String>,
    pub readme: Option<String>,
}

pub fn embed_candidates(conn: &Connection) -> Result<Vec<EmbedCandidate>> {
    let mut stmt = conn.prepare(
        "SELECT r.id, r.full_name, r.description, r.topics, r.language, r.readme
         FROM repos r",
    )?;
    let rows = stmt
        .query_map([], |r| {
            let topics_json: String = r.get(3)?;
            Ok(EmbedCandidate {
                id: r.get(0)?,
                full_name: r.get(1)?,
                description: r.get(2)?,
                topics: serde_json::from_str(&topics_json).unwrap_or_default(),
                language: r.get(4)?,
                readme: r.get(5)?,
            })
        })?
        .collect::<rusqlite::Result<Vec<_>>>()?;
    Ok(rows)
}

/// repo_id -> per-repo doc_hash (identical across a repo's chunks).
pub fn repo_chunk_hashes(conn: &Connection) -> Result<std::collections::HashMap<i64, String>> {
    let mut stmt = conn.prepare("SELECT DISTINCT repo_id, doc_hash FROM repo_chunks")?;
    let rows = stmt
        .query_map([], |r| Ok((r.get::<_, i64>(0)?, r.get::<_, String>(1)?)))?
        .collect::<rusqlite::Result<std::collections::HashMap<_, _>>>()?;
    Ok(rows)
}

pub fn clear_repo_chunks(conn: &Connection) -> Result<()> {
    conn.execute("DELETE FROM repo_chunks", [])?;
    Ok(())
}

/// Replace a repo's chunk vectors atomically (a crash must never leave the
/// new hash with a partial chunk set).
pub fn put_repo_chunks(
    conn: &Connection,
    repo_id: i64,
    doc_hash: &str,
    vecs: &[Vec<f32>],
) -> Result<()> {
    let tx = write_tx(conn)?;
    tx.execute("DELETE FROM repo_chunks WHERE repo_id = ?1", [repo_id])?;
    for (idx, vec) in vecs.iter().enumerate() {
        let bytes: Vec<u8> = vec.iter().flat_map(|f| f.to_le_bytes()).collect();
        tx.execute(
            "INSERT INTO repo_chunks(repo_id, chunk_idx, doc_hash, dim, vec)
             VALUES (?1, ?2, ?3, ?4, ?5)",
            params![repo_id, idx as i64, doc_hash, vec.len() as i64, bytes],
        )?;
    }
    tx.commit()?;
    Ok(())
}

/// All repo chunk vectors as (repo_id, vec); repo_id repeats across chunks.
pub fn all_repo_chunk_embeddings(conn: &Connection) -> Result<Vec<(i64, Vec<f32>)>> {
    let mut stmt = conn.prepare("SELECT repo_id, dim, vec FROM repo_chunks")?;
    let rows = stmt
        .query_map([], |r| {
            let id: i64 = r.get(0)?;
            let dim: i64 = r.get(1)?;
            let bytes: Vec<u8> = r.get(2)?;
            Ok((id, dim as usize, bytes))
        })?
        .collect::<rusqlite::Result<Vec<_>>>()?;
    let mut out = Vec::with_capacity(rows.len());
    for (id, dim, bytes) in rows {
        if bytes.len() != dim * 4 {
            continue; // corrupt row; skip rather than crash
        }
        let (chunks, _) = bytes.as_chunks::<4>();
        let vec: Vec<f32> = chunks.iter().map(|c| f32::from_le_bytes(*c)).collect();
        out.push((id, vec));
    }
    Ok(out)
}

/// FTS5 BM25 search. Returns repo ids, best match first.
pub fn fts_search(conn: &Connection, query: &str, limit: usize) -> Result<Vec<i64>> {
    let fts_query = build_fts_query(query);
    if fts_query.is_empty() {
        return Ok(Vec::new());
    }
    let mut stmt = conn.prepare(
        "SELECT rowid FROM repo_fts WHERE repo_fts MATCH ?1
         ORDER BY bm25(repo_fts, 8.0, 4.0, 4.0, 1.0) LIMIT ?2",
    )?;
    let rows = stmt
        .query_map(params![fts_query, limit as i64], |r| r.get::<_, i64>(0))?
        .collect::<rusqlite::Result<Vec<_>>>()?;
    Ok(rows)
}

/// Sanitize free text into an FTS5 query: each token quoted, prefix-matched, AND-joined.
pub fn build_fts_query(input: &str) -> String {
    input
        .split_whitespace()
        .map(|tok| tok.replace('"', ""))
        .filter(|tok| !tok.is_empty())
        .map(|tok| format!("\"{tok}\"*"))
        .collect::<Vec<_>>()
        .join(" AND ")
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Several threads open the same database at once, as the indexer, the
    /// bookmark sync and the video pass do at startup: every open succeeds.
    /// The migration once ran statement by statement, and two of them could
    /// interleave (`trigger files_rev_au already exists`, `duplicate column`).
    #[test]
    fn concurrent_opens_all_succeed() {
        const ROUNDS: usize = 20;
        const THREADS: usize = 8;
        let dir = std::env::temp_dir().join(format!("magpie-db-race-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let mut failures = Vec::new();
        for round in 0..ROUNDS {
            let path = dir.join(format!("r{round}.db"));
            // a database from before the newer columns: they get added now
            {
                let conn = open(&path).unwrap();
                conn.execute_batch("ALTER TABLE history DROP COLUMN description").unwrap();
            }
            let barrier = std::sync::Arc::new(std::sync::Barrier::new(THREADS));
            let handles: Vec<_> = (0..THREADS)
                .map(|_| {
                    let (path, barrier) = (path.clone(), barrier.clone());
                    std::thread::spawn(move || {
                        barrier.wait();
                        open(&path).map(|_| ()).map_err(|e| format!("{e:#}"))
                    })
                })
                .collect();
            failures.extend(handles.into_iter().filter_map(|h| h.join().unwrap().err()));
        }
        let _ = std::fs::remove_dir_all(&dir);
        assert!(failures.is_empty(), "{} of {} opens failed, first: {}", failures.len(), ROUNDS * THREADS, failures[0]);
    }

    #[test]
    fn legacy_vectors_keep_their_model_and_other_spaces_are_never_loaded() {
        let conn = open_in_memory().unwrap();
        conn.execute_batch(
            "INSERT INTO folders(id, path) VALUES (1, '/w');
             INSERT INTO files(id, folder_id, path, name, ext, size, mtime, content, text_embed_dirty)
             VALUES (1, 1, '/w/a.txt', 'a.txt', 'txt', 1, 1, 'alpha', 0),
                    (2, 1, '/w/b.png', 'b.png', 'png', 1, 1, NULL, 0);
             DROP TRIGGER mark_changed_file_text_embedding;
             DROP TRIGGER invalidate_changed_file_vectors;
             DROP TABLE file_chunks;
             DROP TABLE image_embeddings;
             CREATE TABLE file_chunks (file_id INTEGER NOT NULL, chunk_idx INTEGER NOT NULL,
                 doc_hash TEXT NOT NULL, dim INTEGER NOT NULL, vec BLOB NOT NULL,
                 PRIMARY KEY (file_id, chunk_idx));
             CREATE TABLE image_embeddings (file_id INTEGER PRIMARY KEY, doc_hash TEXT NOT NULL,
                 dim INTEGER NOT NULL, vec BLOB NOT NULL);
             INSERT INTO file_chunks VALUES (1, 0, 'h', 1, x'0000803f');
             INSERT INTO image_embeddings VALUES (2, 'h', 1, x'0000803f');
             DELETE FROM meta WHERE key = 'vector_namespaces';",
        )
        .unwrap();
        meta_set(&conn, "image_embed_model", crate::siglip::IMAGE_EMBED_MODEL_ID).unwrap();
        migrate(&conn).unwrap();
        let models = |table: &str| -> Vec<String> {
            let mut stmt = conn.prepare(&format!("SELECT model FROM {table} ORDER BY model")).unwrap();
            stmt.query_map([], |r| r.get(0)).unwrap().collect::<rusqlite::Result<_>>().unwrap()
        };
        assert_eq!(models("file_chunks"), [crate::embed::TEXT_EMBED_MODEL_ID]);
        assert_eq!(models("image_embeddings"), [crate::siglip::IMAGE_EMBED_MODEL_ID]);
        assert_eq!(crate::files::all_file_chunk_embeddings(&conn, crate::embed::TEXT_EMBED_MODEL_ID).unwrap(), [(1, vec![1.0])]);
        assert_eq!(crate::files::all_image_embeddings(&conn, crate::siglip::IMAGE_EMBED_MODEL_ID).unwrap(), [(2, vec![1.0])]);

        // Another model's rows coexist and stay out of the active space.
        conn.execute_batch(
            "INSERT INTO file_chunks VALUES (1, 'other-text', 0, 'h', 2, x'0000803f0000803f');
             INSERT INTO image_embeddings VALUES (2, 'other-image', 'h', 2, x'0000803f0000803f');",
        )
        .unwrap();
        assert_eq!(crate::files::all_file_chunk_embeddings(&conn, crate::embed::TEXT_EMBED_MODEL_ID).unwrap(), [(1, vec![1.0])]);
        assert_eq!(crate::files::all_image_embeddings(&conn, crate::siglip::IMAGE_EMBED_MODEL_ID).unwrap(), [(2, vec![1.0])]);
        conn.execute("DELETE FROM file_chunks WHERE model = ?1", [crate::embed::TEXT_EMBED_MODEL_ID])
            .unwrap();
        assert!(crate::files::file_chunk_hashes(&conn, crate::embed::TEXT_EMBED_MODEL_ID).unwrap().is_empty());
        let pending: i64 = conn
            .query_row(
                &format!("SELECT count(*) FROM files WHERE {}", crate::files::TEXT_EMBED_PENDING),
                [crate::embed::TEXT_EMBED_MODEL_ID],
                |r| r.get(0),
            )
            .unwrap();
        assert_eq!(pending, 1, "a file without active-model vectors is queued");

        // A touched file with the same text keeps its text vectors.
        conn.execute("UPDATE files SET mtime = 5 WHERE id = 1", []).unwrap();
        assert_eq!(models("file_chunks"), ["other-text"]);

        // Changed files lose every model's vectors and shots; a rerun is a no-op.
        conn.execute_batch(
            "INSERT INTO video_index(file_id, mtime) VALUES (2, 1);
             INSERT INTO video_shots(file_id, start_ms, end_ms, ts_ms) VALUES (2, 0, 1, 0);",
        )
        .unwrap();
        conn.execute("UPDATE files SET content = 'beta' WHERE id = 1", []).unwrap();
        conn.execute("UPDATE files SET mtime = 2 WHERE id = 2", []).unwrap();
        assert!(models("file_chunks").is_empty() && models("image_embeddings").is_empty());
        let shots: i64 = conn
            .query_row("SELECT (SELECT count(*) FROM video_shots) + (SELECT count(*) FROM video_index)", [], |r| r.get(0))
            .unwrap();
        assert_eq!(shots, 0);
        migrate(&conn).unwrap();
    }

    #[test]
    fn switching_models_loads_only_their_spaces_and_switching_back_reuses_vectors() {
        use crate::models::{IMAGE_MODEL_META, TEXT_MODEL_META};
        use crate::search::VectorStore;
        let conn = open_in_memory().unwrap();
        let small = crate::embed::TEXT_EMBED_MODEL_ID;
        let base = crate::models::text_model("e5-base-int8").unwrap().namespace;
        let siglip = crate::siglip::IMAGE_EMBED_MODEL_ID;
        let retired = "siglip2-large-patch16-256-c03fb63d-int8-1024";
        conn.execute_batch(
            "INSERT INTO folders(id, path) VALUES (1, '/w');
             INSERT INTO files(id, folder_id, path, name, ext, size, mtime, content, text_embed_dirty)
             VALUES (1, 1, '/w/a.txt', 'a.txt', 'txt', 1, 1, 'alpha', 0),
                    (2, 1, '/w/b.png', 'b.png', 'png', 1, 1, NULL, 0);
             INSERT INTO clips(id, content, content_hash, first_copied, last_copied) VALUES (1, 'c', 'h', 1, 1);
             INSERT INTO clip_vecs VALUES (1, 'h', 1, x'0000803f');",
        )
        .unwrap();
        for (model, file, dim) in [(small, 1, 1), (base, 1, 2), (siglip, 2, 1), (retired, 2, 2)] {
            let table = if file == 1 { "file_chunks(file_id, model, chunk_idx," } else { "image_embeddings(file_id, model," };
            let idx = if file == 1 { "0," } else { "" };
            let vec = [0u8, 0, 0x80, 0x3f].repeat(dim);
            conn.execute(
                &format!("INSERT INTO {table} doc_hash, dim, vec) VALUES (?1, ?2, {idx} 'h', ?3, ?4)"),
                params![file, model, dim as i64, vec],
            )
            .unwrap();
        }
        let dims = |s: &VectorStore| (s.file_chunks[0].1.len(), s.images[0].1.len(), s.clips.len());

        assert_eq!(dims(&VectorStore::load(&conn).unwrap()), (2, 1, 0), "the Base default never loads E5 Small vectors");
        meta_set(&conn, TEXT_MODEL_META, "e5-small").unwrap();
        assert_eq!(dims(&VectorStore::load(&conn).unwrap()), (1, 1, 1));
        meta_set(&conn, TEXT_MODEL_META, "e5-base-int8").unwrap();
        meta_set(&conn, IMAGE_MODEL_META, "siglip2-large-256-int8").unwrap();
        let store = VectorStore::load(&conn).unwrap();
        assert_eq!(dims(&store), (2, 1, 0), "Small-only sources stay out of other spaces; retired image keys fall back");
        assert_eq!((store.file_chunks.len(), store.images.len()), (1, 1));
        meta_set(&conn, TEXT_MODEL_META, "e5-small").unwrap();
        meta_set(&conn, IMAGE_MODEL_META, "siglip2-base-224-int8").unwrap();
        assert_eq!(dims(&VectorStore::load(&conn).unwrap()), (1, 1, 1), "earlier vectors are reused");
        let pending: i64 = conn
            .query_row(
                &format!("SELECT count(*) FROM files WHERE {}", crate::files::TEXT_EMBED_PENDING),
                [small],
                |r| r.get(0),
            )
            .unwrap();
        assert_eq!(pending, 0, "switching back queues nothing");
    }

    #[test]
    fn hebrew_keyword_search_preserves_text_and_ranks_exact_matches_first() {
        let conn = open_in_memory().unwrap();
        conn.execute("INSERT INTO folders(id, path) VALUES (1, '/w')", [])
            .unwrap();
        let fixtures = [
            (1, "הבית הבית הבית"),
            (2, "בַּיִת־עִבְרִית English"),
            (3, "ובבית"),
            (4, "צה״ל מלון המלון מים"),
            (5, "מֶלֶכְ עבודתו"),
        ];
        for (id, content) in fixtures {
            conn.execute(
                "INSERT INTO files(id, folder_id, path, name, size, mtime, content)
                 VALUES (?1, 1, '/w/' || ?1, 'n', 1, 1, ?2)",
                params![id, content],
            )
            .unwrap();
        }
        let hits = |query| {
            crate::files::files_fts_search(&conn, query, 10)
                .unwrap()
                .into_iter()
                .map(|(id, _)| id)
                .collect::<Vec<_>>()
        };
        let house = hits("בית");
        assert_eq!(house.first(), Some(&2));
        assert_eq!(house.len(), 3);
        assert!(house.contains(&1) && house.contains(&3));
        assert_eq!(hits("בבית English"), [2]);
        assert_eq!(hits("בַּיִת־עִבְרִית"), [2]);
        assert_eq!(hits("צה\"ל"), [4]);
        assert_eq!(hits("מלכ"), [5]);
        assert!(hits("עבודה").is_empty());
        assert!(hits("לון").is_empty());
        assert!(hits("ים").is_empty());
        assert_eq!(hits("Engl"), [2]);
        let raw: String = conn
            .query_row("SELECT content FROM files WHERE id = 2", [], |r| r.get(0))
            .unwrap();
        assert_eq!(raw, fixtures[1].1);
    }

    #[test]
    fn hebrew_index_rebuild_rolls_back_then_migrates_legacy_rows() {
        let conn = Connection::open_in_memory().unwrap();
        conn.execute_batch(
            "CREATE TABLE meta(key TEXT PRIMARY KEY, value TEXT NOT NULL);
             CREATE TABLE folders(id INTEGER PRIMARY KEY, path TEXT NOT NULL UNIQUE);
             INSERT INTO folders VALUES (1, '/w');
             CREATE TABLE files (
                 id INTEGER PRIMARY KEY, folder_id INTEGER NOT NULL REFERENCES folders(id),
                 path TEXT NOT NULL UNIQUE, name TEXT NOT NULL, ext TEXT,
                 size INTEGER NOT NULL, mtime INTEGER NOT NULL, content TEXT
             );
             INSERT INTO files VALUES (1, 1, '/w/a.txt', 'a.txt', 'txt', 1, 1, 'English ובבית');
             CREATE VIRTUAL TABLE files_fts USING fts5(
                 name, path, content, content='files', content_rowid='id', tokenize='unicode61'
             );
             INSERT INTO files_fts(files_fts) VALUES ('rebuild');
             CREATE TEMP TRIGGER fail_index_marker BEFORE INSERT ON meta
               WHEN new.key = 'file_hebrew_index' BEGIN
                 SELECT RAISE(ABORT, 'test failure before commit');
               END;",
        )
        .unwrap();
        assert!(migrate(&conn).is_err());
        assert_eq!(meta_get(&conn, "file_hebrew_index").unwrap(), None);
        let english: i64 = conn
            .query_row(
                "SELECT count(*) FROM files_fts WHERE files_fts MATCH 'English'",
                [],
                |r| r.get(0),
            )
            .unwrap();
        assert_eq!(english, 1);
        assert!(conn.prepare("SELECT he_terms FROM files").is_err());

        conn.execute("DROP TRIGGER fail_index_marker", []).unwrap();
        migrate(&conn).unwrap();
        migrate(&conn).unwrap();
        assert_eq!(
            meta_get(&conn, "file_hebrew_index").unwrap().as_deref(),
            Some("1")
        );
        let rows_match: bool = conn
            .query_row(
                "SELECT (SELECT count(*) FROM files) = (SELECT count(*) FROM files_fts_docsize)",
                [],
                |r| r.get(0),
            )
            .unwrap();
        assert!(rows_match);
        let count = |query| crate::files::files_fts_search(&conn, query, 10).unwrap().len();
        assert_eq!(count("בית"), 1);
        assert_eq!(count("English"), 1);
        conn.execute("UPDATE files SET content = 'בַּלוֹן' WHERE id = 1", [])
            .unwrap();
        assert_eq!(count("בית"), 0);
        assert_eq!(count("בלון"), 1);
        conn.execute("DELETE FROM files WHERE id = 1", []).unwrap();
        assert_eq!(count("בלון"), 0);
        conn.execute(
            "INSERT INTO files_fts(files_fts, rank) VALUES ('integrity-check', 1)",
            [],
        )
        .unwrap();
    }

    #[test]
    fn zips_indexed_without_their_list_are_walked_again_once() {
        let conn = open_in_memory().unwrap();
        conn.execute("INSERT INTO folders(id, path) VALUES (1, '/w')", []).unwrap();
        for (p, ext, content) in [("/w/a.zip", "zip", None), ("/w/b.ZIP", "ZIP", None), ("/w/c.zip", "zip", Some("x.txt")), ("/w/d.txt", "txt", None)] {
            conn.execute(
                "INSERT INTO files(folder_id, path, name, ext, size, mtime, content) VALUES (1, ?1, 'n', ?2, 1, 100, ?3)",
                rusqlite::params![p, ext, content],
            )
            .unwrap();
        }
        // a database from before: the flag not set yet
        conn.execute("DELETE FROM meta WHERE key = 'zip_listing'", []).unwrap();
        migrate(&conn).unwrap();
        let mtimes: Vec<(String, i64)> = conn
            .prepare("SELECT path, mtime FROM files ORDER BY path")
            .unwrap()
            .query_map([], |r| Ok((r.get(0)?, r.get(1)?)))
            .unwrap()
            .collect::<rusqlite::Result<_>>()
            .unwrap();
        assert_eq!(
            mtimes,
            vec![("/w/a.zip".into(), -1), ("/w/b.ZIP".into(), -1), ("/w/c.zip".into(), 100), ("/w/d.txt".into(), 100)]
        );
        // once: a zip added later with no list (an unreadable one) stays put
        conn.execute("UPDATE files SET mtime = 200 WHERE path = '/w/a.zip'", []).unwrap();
        migrate(&conn).unwrap();
        let a: i64 = conn.query_row("SELECT mtime FROM files WHERE path = '/w/a.zip'", [], |r| r.get(0)).unwrap();
        assert_eq!(a, 200);
    }

    #[test]
    fn files_indexed_before_the_changed_column_get_it_from_a_recent_mtime() {
        // a database from before the column: build today's, then take it out
        let conn = open_in_memory().unwrap();
        let now: i64 = conn.query_row("SELECT CAST(strftime('%s', 'now') AS INTEGER)", [], |r| r.get(0)).unwrap();
        conn.execute("INSERT INTO folders(id, path) VALUES (1, '/w')", []).unwrap();
        for (p, m) in [("/w/recent", now - 3600), ("/w/old", now - 30 * 86400)] {
            conn.execute(
                "INSERT INTO files(folder_id, path, name, size, mtime, content) VALUES (1, ?1, 'n', 1, ?2, 'searchable words')",
                rusqlite::params![p, m],
            )
            .unwrap();
        }
        conn.execute_batch("DROP INDEX idx_files_changed; ALTER TABLE files DROP COLUMN changed;").unwrap();
        migrate(&conn).unwrap();
        let got: Vec<(String, Option<i64>)> = conn
            .prepare("SELECT path, changed FROM files ORDER BY path")
            .unwrap()
            .query_map([], |r| Ok((r.get(0)?, r.get(1)?)))
            .unwrap()
            .collect::<rusqlite::Result<_>>()
            .unwrap();
        assert_eq!(got, vec![("/w/old".into(), None), ("/w/recent".into(), Some(now - 3600))]);
        // the full-text index survived the rewrite of the recent row
        let hits: i64 = conn
            .query_row("SELECT COUNT(*) FROM files_fts WHERE files_fts MATCH 'searchable'", [], |r| r.get(0))
            .unwrap();
        assert_eq!(hits, 2);
        // a second open adds nothing and touches nothing
        assert!(!ensure_column(&conn, "files", "changed", "INTEGER").unwrap());
        migrate(&conn).unwrap();
    }

    fn sample(id: i64, name: &str, desc: &str) -> Repo {
        Repo {
            id,
            full_name: name.into(),
            description: Some(desc.into()),
            language: Some("Rust".into()),
            topics: vec!["cli".into()],
            stars: 42,
            html_url: format!("https://github.com/{name}"),
            homepage: None,
            archived: false,
            fork: false,
            starred_at: Some(format!("2026-01-{:02}T00:00:00Z", id)),
            pushed_at: Some("2026-02-01T00:00:00Z".into()),
        }
    }

    #[test]
    fn upsert_fts_and_delete_roundtrip() {
        let mut conn = open_in_memory().unwrap();
        upsert_repo(&conn, &sample(1, "alice/scraper", "web scraping framework")).unwrap();
        upsert_repo(&conn, &sample(2, "bob/parser", "json parser")).unwrap();
        assert_eq!(repo_count(&conn).unwrap(), 2);

        let hits = fts_search(&conn, "scraping", 10).unwrap();
        assert_eq!(hits, vec![1]);

        // update flows into FTS via trigger
        upsert_repo(&conn, &sample(2, "bob/parser", "yaml parser")).unwrap();
        assert_eq!(fts_search(&conn, "yaml", 10).unwrap(), vec![2]);
        assert!(fts_search(&conn, "json", 10).unwrap().is_empty());

        // unstar removes from repos + FTS + embeddings
        put_repo_chunks(&conn, 1, "h", &[vec![0.1, 0.2]]).unwrap();
        let removed = delete_repos_not_in(&mut conn, &[2]).unwrap();
        assert_eq!(removed, 1);
        assert!(fts_search(&conn, "scraping", 10).unwrap().is_empty());
        assert!(all_repo_chunk_embeddings(&conn).unwrap().is_empty());
    }

    fn schema_version(conn: &Connection) -> i64 {
        conn.query_row("PRAGMA schema_version", [], |r| r.get(0)).unwrap()
    }

    /// Every open runs the migration. On an up-to-date database it must not
    /// change the schema: a change makes writes on the app's other
    /// connections fail at random ("no such table: clips" from the FTS5
    /// triggers), which is how a clip once refused to be deleted.
    #[test]
    fn opening_an_up_to_date_database_leaves_its_schema_alone() {
        let dir = std::env::temp_dir().join(format!("magpie-schema-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let path = dir.join("t.db");
        let first = open(&path).unwrap();
        let before = schema_version(&first);
        for _ in 0..3 {
            drop(open(&path).unwrap());
        }
        assert_eq!(schema_version(&first), before, "an open changed the schema");
        drop(first);
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// Issue #29: folders stored as `UNC\server\share` get their
    /// `\\server\share` form back on the next open; a broken row whose
    /// repaired path is listed already goes, with its files; other folders
    /// stay as they were.
    #[test]
    fn broken_unc_folders_are_repaired_on_open() {
        let dir = std::env::temp_dir().join(format!("magpie-unc-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let path = dir.join("t.db");
        let conn = open(&path).unwrap();
        conn.execute_batch(
            r"INSERT INTO folders(path) VALUES ('UNC\nas\share\docs'), ('UNC\nas\music'),
                  ('\\nas\music'), ('C:\Users\a'), ('/Volumes/share');
              INSERT INTO files(folder_id, path, name, size, mtime)
                  SELECT id, 'UNC\nas\music\x.mp3', 'x.mp3', 1, 1 FROM folders WHERE path = 'UNC\nas\music';",
        )
        .unwrap();
        drop(conn);
        let conn = open(&path).unwrap();
        let mut folders: Vec<String> = conn
            .prepare("SELECT path FROM folders ORDER BY path")
            .unwrap()
            .query_map([], |r| r.get(0))
            .unwrap()
            .collect::<rusqlite::Result<_>>()
            .unwrap();
        folders.sort();
        let mut want = vec![r"/Volumes/share", r"C:\Users\a", r"\\nas\music", r"\\nas\share\docs"];
        want.sort();
        assert_eq!(folders, want);
        let files: i64 = conn.query_row("SELECT COUNT(*) FROM files", [], |r| r.get(0)).unwrap();
        assert_eq!(files, 0, "the broken duplicate's file went with it");
        drop(conn);
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// The 2026-10-21 build made files_rev_au without its WHEN: that one is
    /// still remade, once.
    #[test]
    fn the_old_files_rev_au_is_remade_with_its_when_once() {
        let dir = std::env::temp_dir().join(format!("magpie-revau-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let path = dir.join("t.db");
        let conn = open(&path).unwrap();
        conn.execute_batch(
            "DROP TRIGGER files_rev_au;
             CREATE TRIGGER files_rev_au AFTER UPDATE OF path, folder_id ON files BEGIN
                 INSERT INTO meta(key, value) VALUES ('files_rev', '1')
                 ON CONFLICT(key) DO UPDATE SET value = CAST(value AS INTEGER) + 1;
             END;",
        )
        .unwrap();
        drop(conn);
        let trigger = |c: &Connection| -> String {
            c.query_row("SELECT sql FROM sqlite_master WHERE type = 'trigger' AND name = 'files_rev_au'", [], |r| r.get(0))
                .unwrap()
        };
        let conn = open(&path).unwrap();
        assert!(trigger(&conn).contains("WHEN"), "the old trigger was remade");
        let after_fix = schema_version(&conn);
        drop(open(&path).unwrap());
        assert_eq!(schema_version(&conn), after_fix, "and only once");
        drop(conn);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn profiles_from_before_the_base_default_keep_e5_small_and_new_ones_get_base() {
        use crate::models::{selected_text, TEXT_MODEL_META};
        let dir = std::env::temp_dir().join(format!("magpie-text-default-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let selected = |name: &str| {
            let conn = open(&dir.join(name)).unwrap();
            (meta_get(&conn, TEXT_MODEL_META).unwrap(), selected_text(&conn).unwrap().key)
        };
        // an earlier build: same schema, no selection and no record of this check
        let legacy = |name: &str, state: &str| {
            let conn = open(&dir.join(name)).unwrap();
            conn.execute(
                "DELETE FROM meta WHERE key IN (?1, ?2)",
                [LEGACY_TEXT_MODEL_CHECK, TEXT_MODEL_META],
            )
            .unwrap();
            conn.execute_batch(state).unwrap();
        };

        assert_eq!(selected("fresh.db"), (None, "e5-base-int8"));
        {
            let conn = open(&dir.join("fresh.db")).unwrap();
            conn.execute_batch(
                "INSERT INTO folders(id, path) VALUES (1, '/w');
                 INSERT INTO meta(key, value) VALUES ('semantic', '1');",
            )
            .unwrap();
        }
        assert_eq!(selected("fresh.db"), (None, "e5-base-int8"), "later use never pins a fresh profile");

        legacy("vectors.db", "INSERT INTO clips(id, content, content_hash, first_copied, last_copied) VALUES (1, 'c', 'h', 1, 1);
                              INSERT INTO clip_vecs VALUES (1, 'h', 1, x'0000803f');");
        assert_eq!(selected("vectors.db"), (Some("e5-small".into()), "e5-small"));
        let conn = open(&dir.join("vectors.db")).unwrap();
        assert_eq!(crate::search::VectorStore::load(&conn).unwrap().clips.len(), 1, "384-d vectors stay searchable");
        drop(conn);
        legacy("semantic-on.db", "INSERT INTO meta(key, value) VALUES ('semantic', '1')");
        assert_eq!(selected("semantic-on.db").1, "e5-small");
        legacy("folders.db", "INSERT INTO folders(id, path) VALUES (1, '/w')");
        assert_eq!(selected("folders.db").1, "e5-small");

        legacy("explicit.db", "INSERT INTO folders(id, path) VALUES (1, '/w');
                               INSERT INTO meta(key, value) VALUES ('text_model', 'e5-large-int8');");
        assert_eq!(selected("explicit.db"), (Some("e5-large-int8".into()), "e5-large-int8"));

        legacy("unused.db", "INSERT INTO meta(key, value) VALUES ('ui_lang', 'en')");
        assert_eq!(selected("unused.db"), (None, "e5-base-int8"), "nothing to stay compatible with");
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn write_tx_waits_for_another_writer_where_a_deferred_one_fails() {
        let dir = std::env::temp_dir().join(format!("magpie-busy-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let path = dir.join("t.db");
        let a = open(&path).unwrap();
        let b = open(&path).unwrap();
        meta_set(&a, "k", "0").unwrap();

        // the failure the bookmark sync hit: a deferred transaction reads,
        // another connection commits, the write then fails at once (517)
        let tx = a.unchecked_transaction().unwrap();
        let _: i64 = tx.query_row("SELECT count(*) FROM meta", [], |r| r.get(0)).unwrap();
        meta_set(&b, "k", "1").unwrap();
        let err = tx.execute("UPDATE meta SET value = '2' WHERE key = 'k'", []).unwrap_err();
        assert_eq!(err.sqlite_error().map(|e| e.extended_code), Some(517), "SQLITE_BUSY_SNAPSHOT: {err}");
        drop(tx);

        // write_tx takes the lock at BEGIN, so the busy timeout covers the
        // wait: another writer holds the lock for 300 ms, this one waits and
        // then succeeds instead of failing
        // (a signal, not a sleep: under load opening the connection alone can
        // take longer than any fixed head start)
        let (locked, is_locked) = std::sync::mpsc::channel();
        let holder = std::thread::spawn({
            let path = path.clone();
            move || {
                let c = open(&path).unwrap();
                let t = write_tx(&c).unwrap();
                t.execute("UPDATE meta SET value = '3' WHERE key = 'k'", []).unwrap();
                locked.send(()).unwrap();
                std::thread::sleep(std::time::Duration::from_millis(300));
                t.commit().unwrap();
            }
        });
        is_locked.recv().unwrap();
        let t0 = std::time::Instant::now();
        let tx = write_tx(&a).unwrap();
        let _: i64 = tx.query_row("SELECT count(*) FROM meta", [], |r| r.get(0)).unwrap();
        tx.execute("UPDATE meta SET value = '4' WHERE key = 'k'", []).unwrap();
        tx.commit().unwrap();
        holder.join().unwrap();
        assert!(t0.elapsed().as_millis() >= 150, "it waited for the other writer ({:?})", t0.elapsed());
        assert_eq!(meta_get(&a, "k").unwrap().as_deref(), Some("4"));
        drop((a, b));
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn forget_github_clears_the_account_and_its_index_only() {
        let mut conn = open_in_memory().unwrap();
        upsert_repo(&conn, &sample(1, "alice/scraper", "web scraping framework")).unwrap();
        put_repo_chunks(&conn, 1, "h", &[vec![0.1, 0.2]]).unwrap();
        for (k, v) in [("token", "t"), ("username", "alice"), ("last_sync", "1"), ("ui_lang", "zh")] {
            meta_set(&conn, k, v).unwrap();
        }
        assert!(!token_rejected(&conn).unwrap(), "unmarked until a 401");
        set_token_rejected(&conn, true).unwrap();
        assert!(token_rejected(&conn).unwrap(), "the verdict reads back");
        set_token_rejected(&conn, false).unwrap();
        assert!(!token_rejected(&conn).unwrap(), "and clears");
        meta_set(&conn, "token_rejected", "garbage").unwrap();
        assert!(!token_rejected(&conn).unwrap(), "an unreadable verdict is no verdict: the launch sync runs");
        // a verdict counts only for the token stored now
        set_token_rejected(&conn, false).unwrap();
        assert!(!set_token_rejected_for(&conn, "old", true).unwrap(), "a replaced token's 401");
        assert!(!token_rejected(&conn).unwrap(), "does not mark the new token");
        assert!(set_token_rejected_for(&conn, "t", true).unwrap());
        assert!(token_rejected(&conn).unwrap(), "the stored token's 401 does");
        assert!(set_token_rejected_for(&conn, "t", false).unwrap());
        assert!(!token_rejected(&conn).unwrap(), "and its success clears it");
        set_token_rejected(&conn, true).unwrap();
        crate::frecency::record_use(&conn, "repo", "https://github.com/alice/scraper", 1).unwrap();
        crate::frecency::record_use(&conn, "app", "notepad", 1).unwrap();

        forget_github(&mut conn).unwrap();
        assert_eq!(repo_count(&conn).unwrap(), 0);
        assert!(fts_search(&conn, "scraping", 10).unwrap().is_empty());
        assert!(all_repo_chunk_embeddings(&conn).unwrap().is_empty());
        for k in ["token", "username", "last_sync", "token_rejected"] {
            assert_eq!(meta_get(&conn, k).unwrap(), None, "{k}");
        }
        assert!(!token_rejected(&conn).unwrap(), "a new account starts unrejected");
        assert_eq!(meta_get(&conn, "ui_lang").unwrap().as_deref(), Some("zh"), "other settings stay");
        let kinds: Vec<String> = conn
            .prepare("SELECT kind FROM hit_stats")
            .unwrap()
            .query_map([], |r| r.get(0))
            .unwrap()
            .collect::<rusqlite::Result<_>>()
            .unwrap();
        assert_eq!(kinds, ["app"], "only the repo history goes");
    }

    #[test]
    fn embedding_blob_roundtrip() {
        let conn = open_in_memory().unwrap();
        upsert_repo(&conn, &sample(7, "x/y", "d")).unwrap();
        let v = vec![0.25f32, -1.5, 3.75];
        let v2 = vec![9.0f32, 8.0, 7.0];
        put_repo_chunks(&conn, 7, "abc", &[v.clone(), v2.clone()]).unwrap();
        let all = all_repo_chunk_embeddings(&conn).unwrap();
        assert_eq!(all.len(), 2, "two chunks stored");
        assert_eq!(all[0], (7, v.clone())); // byte-exact roundtrip
        assert_eq!(all[1], (7, v2));
        assert_eq!(repo_chunk_hashes(&conn).unwrap().get(&7).map(String::as_str), Some("abc"));
        // replacing swaps the whole chunk set atomically
        put_repo_chunks(&conn, 7, "def", std::slice::from_ref(&v)).unwrap();
        assert_eq!(all_repo_chunk_embeddings(&conn).unwrap().len(), 1);
    }

    #[test]
    fn fts_query_sanitized() {
        assert_eq!(build_fts_query("hello world"), "\"hello\"* AND \"world\"*");
        assert_eq!(build_fts_query("a \"b\" NOT"), "\"a\"* AND \"b\"* AND \"NOT\"*");
        assert_eq!(build_fts_query("  "), "");
        // FTS operators are neutralized inside quotes
        let conn = open_in_memory().unwrap();
        upsert_repo(&conn, &sample(1, "a/b", "c")).unwrap();
        assert!(fts_search(&conn, "AND OR ( ) *", 5).is_ok());
    }

    #[test]
    fn recent_ordering() {
        let conn = open_in_memory().unwrap();
        upsert_repo(&conn, &sample(1, "a/a", "x")).unwrap();
        upsert_repo(&conn, &sample(3, "c/c", "x")).unwrap();
        upsert_repo(&conn, &sample(2, "b/b", "x")).unwrap();
        let recents = recent_repos(&conn, 10).unwrap();
        let ids: Vec<i64> = recents.iter().map(|r| r.id).collect();
        assert_eq!(ids, vec![3, 2, 1]);
    }
}
