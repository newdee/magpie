//! Hybrid retrieval: FTS5 BM25 + vector cosine, fused with Reciprocal Rank Fusion.

use anyhow::Result;
use rusqlite::Connection;
use serde::Serialize;

use crate::db::{self, Repo};
use crate::embed::dot;

const RRF_K: f32 = 60.0;
const CANDIDATES_PER_LIST: usize = 50;
/// Cosine similarity contributes a small additive term on top of RRF: rank
/// structure dominates, similarity magnitude breaks ties and nudges close calls.
const VEC_SIM_WEIGHT: f32 = 0.005;

#[derive(Debug, Serialize)]
pub struct SearchResult {
    #[serde(flatten)]
    pub repo: Repo,
    pub score: f32,
}

/// Reciprocal Rank Fusion over ranked id lists. Input lists are best-first.
pub fn rrf_fuse(lists: &[Vec<i64>]) -> Vec<(i64, f32)> {
    use std::collections::HashMap;
    let mut scores: HashMap<i64, f32> = HashMap::new();
    for list in lists {
        for (rank, id) in list.iter().enumerate() {
            *scores.entry(*id).or_default() += 1.0 / (RRF_K + rank as f32 + 1.0);
        }
    }
    let mut out: Vec<(i64, f32)> = scores.into_iter().collect();
    out.sort_by(|a, b| b.1.total_cmp(&a.1).then(a.0.cmp(&b.0)));
    out
}

/// All embedding vectors held resident in memory; per-query loading from
/// SQLite does not survive chunk-scale corpora (tens of MB per keystroke).
///
/// The two that grow with the folders, file chunks and images, are kept up
/// to date owner by owner ([`FilesDelta`]): reloading them after every pass
/// read every vector again (3 GB at two million chunks) and held the old
/// and the new copy at once. The rest are small and reloaded whole
/// ([`Self::read_small`]).
pub struct VectorStore {
    /// (repo_id, chunk vector); repo_id repeats across a repo's README chunks.
    pub repos: Vec<(i64, Vec<f32>)>,
    /// Each text file's chunk vectors (e5).
    pub file_chunks: ChunkIndex,
    /// Each image's vector (SigLIP).
    pub images: ChunkIndex,
    pub bookmarks: Vec<(i64, Vec<f32>)>,
    pub history: Vec<(i64, Vec<f32>)>,
    pub clips: Vec<(i64, Vec<f32>)>,
    /// (shot_id, SigLIP vector) — one entry per representative video frame.
    pub video_shots: Vec<(i64, Vec<f32>)>,
    /// (clip_id, SigLIP vector) — image clips, searchable by description.
    pub clip_images: Vec<(i64, Vec<f32>)>,
}

const FILE_CHUNKS_SQL: &str = "SELECT file_id, dim, vec FROM file_chunks";
const IMAGES_SQL: &str = "SELECT file_id, dim, vec FROM image_embeddings WHERE dim > 0";
/// Owners [`VectorStore::refresh_files`] reads per step: bounds the memory
/// a big change (a folder added or removed) takes on top of the store.
const REFRESH_STEP: usize = 512;

impl VectorStore {
    /// Every vector, from scratch. Only reads: what `vec_dirty` still lists
    /// is read again by the next refresh, which replaces owners whole, so a
    /// change made while this reads is never lost and reading one twice
    /// changes nothing. (Clearing it here took the write lock, and a busy
    /// index pass could make the launch's load fail.) Callers must not run a
    /// refresh at the same time: one applied before this one's older read
    /// would be overwritten (see the app's store lock).
    pub fn load(conn: &Connection) -> Result<Self> {
        let mut store = Self::empty();
        store.file_chunks = ChunkIndex::load(conn, FILE_CHUNKS_SQL, "SELECT file_id, COUNT(*) FROM file_chunks GROUP BY file_id")?;
        store.images = ChunkIndex::load(conn, IMAGES_SQL, "SELECT file_id, 1 FROM image_embeddings WHERE dim > 0")?;
        store.reload_small(conn)?;
        Ok(store)
    }

    pub fn empty() -> Self {
        Self {
            repos: Vec::new(),
            file_chunks: ChunkIndex::default(),
            images: ChunkIndex::default(),
            bookmarks: Vec::new(),
            history: Vec::new(),
            clips: Vec::new(),
            video_shots: Vec::new(),
            clip_images: Vec::new(),
        }
    }

    /// Reload the small kinds whole (repos, web, clips, video shots).
    fn reload_small(&mut self, conn: &Connection) -> Result<()> {
        self.repos = db::all_repo_chunk_embeddings(conn)?;
        self.bookmarks = crate::bookmarks::all_bookmark_embeddings(conn)?;
        self.history = crate::history::all_history_embeddings(conn)?;
        self.clips = crate::clips::all_clip_embeddings(conn)?;
        self.video_shots = crate::videos::all_shot_embeddings(conn)?;
        self.clip_images = crate::clips::all_clip_image_embeddings(conn)?;
        Ok(())
    }

    /// The small kinds read fresh, for [`Self::apply_small`]: read without
    /// the store's lock, swapped in under it.
    pub fn read_small(conn: &Connection) -> Result<Self> {
        let mut fresh = Self::empty();
        fresh.reload_small(conn)?;
        Ok(fresh)
    }

    /// Take the small kinds of a [`Self::read_small`].
    pub fn apply_small(&mut self, fresh: Self) {
        self.repos = fresh.repos;
        self.bookmarks = fresh.bookmarks;
        self.history = fresh.history;
        self.clips = fresh.clips;
        self.video_shots = fresh.video_shots;
        self.clip_images = fresh.clip_images;
    }
}

/// The owners whose file chunks or image vectors changed since the last
/// read, with what is stored for them now: a step of
/// [`VectorStore::refresh_files`], read without the store's lock and applied
/// under it. Reading takes those owners off `vec_dirty` in the same
/// transaction, so nothing written later is lost.
pub struct FilesDelta {
    chunks: Vec<(i64, Stored)>,
    images: Vec<(i64, Stored)>,
}

impl FilesDelta {
    /// Up to [`REFRESH_STEP`] changed owners; None when nothing changed.
    pub fn read(conn: &Connection) -> Result<Option<Self>> {
        let tx = db::write_tx(conn)?;
        let dirty: Vec<(i64, i64)> = tx
            .prepare_cached("SELECT kind, id FROM vec_dirty LIMIT ?1")?
            .query_map([REFRESH_STEP as i64], |r| Ok((r.get(0)?, r.get(1)?)))?
            .collect::<rusqlite::Result<_>>()?;
        if dirty.is_empty() {
            return Ok(None);
        }
        let mut delta = Self { chunks: Vec::new(), images: Vec::new() };
        for (kind, id) in dirty {
            tx.execute("DELETE FROM vec_dirty WHERE kind = ?1 AND id = ?2", [kind, id])?;
            match kind {
                db::DIRTY_FILE_CHUNKS => delta
                    .chunks
                    .push((id, read_owner(&tx, &format!("{FILE_CHUNKS_SQL} WHERE file_id = ?1"), id)?)),
                db::DIRTY_IMAGES => {
                    delta.images.push((id, read_owner(&tx, &format!("{IMAGES_SQL} AND file_id = ?1"), id)?))
                }
                _ => {} // a kind from a newer build: nothing here reads it
            }
        }
        tx.commit()?;
        Ok(Some(delta))
    }

    /// Owners in this step.
    pub fn len(&self) -> usize {
        self.chunks.len() + self.images.len()
    }

    pub fn is_empty(&self) -> bool {
        self.len() == 0
    }
}

impl VectorStore {
    /// Put a [`FilesDelta`] in.
    pub fn apply_files(&mut self, delta: FilesDelta) {
        for (id, owner) in delta.chunks {
            self.file_chunks.put(id, owner);
        }
        for (id, owner) in delta.images {
            self.images.put(id, owner);
        }
    }

    /// Bring the file chunks and images up to date, all in this store's own
    /// thread (tests, tools). The app reads each step without holding the
    /// store's lock instead; see its `refresh_store`.
    pub fn refresh_files(&mut self, conn: &Connection) -> Result<()> {
        while let Some(delta) = FilesDelta::read(conn)? {
            self.apply_files(delta);
        }
        Ok(())
    }
}

/// What is stored for one owner now: (dim, its vectors back to back), or
/// None when it has none.
pub type Stored = Option<(usize, Vec<f32>)>;

/// One owner's [`Stored`], by `sql` with its id as `?1`.
fn read_owner(conn: &Connection, sql: &str, id: i64) -> Result<Stored> {
    let mut stmt = conn.prepare_cached(sql)?;
    let mut rows = stmt.query([id])?;
    let mut owner: Option<(usize, Vec<f32>)> = None;
    while let Some(r) = rows.next()? {
        let dim = r.get::<_, i64>(1)? as usize;
        let bytes = r.get_ref(2)?.as_blob()?;
        if dim == 0 || bytes.len() != dim * 4 {
            continue; // corrupt row; skip rather than crash
        }
        let (d, data) = owner.get_or_insert_with(|| (dim, Vec::new()));
        if *d == dim {
            extend_le_f32(data, bytes);
        }
    }
    Ok(owner)
}

fn extend_le_f32(out: &mut Vec<f32>, bytes: &[u8]) {
    let (words, _) = bytes.as_chunks::<4>();
    out.extend(words.iter().map(|w| f32::from_le_bytes(*w)));
}

/// Vectors grouped by owner: a file's chunks, or an image's one vector.
/// Each owner's vectors sit back to back in one allocation (not one per
/// vector), owners can be replaced or dropped one at a time, and a search
/// scores each owner by its best vector, owners split across cores.
#[derive(Default)]
pub struct ChunkIndex {
    owners: Vec<Owner>,
    pos: std::collections::HashMap<i64, usize>,
    vectors: usize,
}

struct Owner {
    id: i64,
    dim: usize,
    data: Vec<f32>,
}

impl ChunkIndex {
    /// Stream `sql` (id, dim, vec) in. `counts_sql` (id, vectors) sizes each
    /// owner first, so nothing is allocated twice or left over.
    fn load(conn: &Connection, sql: &str, counts_sql: &str) -> Result<Self> {
        let mut counts: std::collections::HashMap<i64, usize> = std::collections::HashMap::new();
        {
            let mut stmt = conn.prepare(counts_sql)?;
            let mut rows = stmt.query([])?;
            while let Some(r) = rows.next()? {
                counts.insert(r.get(0)?, r.get::<_, i64>(1)? as usize);
            }
        }
        let mut idx = Self::default();
        idx.owners.reserve_exact(counts.len());
        idx.pos.reserve(counts.len());
        let mut stmt = conn.prepare(sql)?;
        let mut rows = stmt.query([])?;
        while let Some(r) = rows.next()? {
            let id: i64 = r.get(0)?;
            let dim = r.get::<_, i64>(1)? as usize;
            let bytes = r.get_ref(2)?.as_blob()?;
            if dim == 0 || bytes.len() != dim * 4 {
                continue; // corrupt row; skip rather than crash
            }
            let at = match idx.pos.get(&id) {
                Some(&at) => at,
                None => {
                    let cap = counts.get(&id).copied().unwrap_or(1) * dim;
                    idx.owners.push(Owner { id, dim, data: Vec::with_capacity(cap) });
                    idx.pos.insert(id, idx.owners.len() - 1);
                    idx.owners.len() - 1
                }
            };
            let owner = &mut idx.owners[at];
            if owner.dim == dim {
                extend_le_f32(&mut owner.data, bytes);
                idx.vectors += 1;
            }
        }
        Ok(idx)
    }

    /// Vectors held, over all owners.
    pub fn len(&self) -> usize {
        self.vectors
    }

    pub fn is_empty(&self) -> bool {
        self.vectors == 0
    }

    /// Replace an owner's vectors (dim, back to back); None drops it.
    pub fn put(&mut self, id: i64, owner: Stored) {
        if let Some(at) = self.pos.remove(&id) {
            let old = self.owners.swap_remove(at);
            self.vectors -= old.data.len() / old.dim;
            if let Some(moved) = self.owners.get(at) {
                self.pos.insert(moved.id, at);
            }
        }
        if let Some((dim, mut data)) = owner.filter(|(dim, data)| *dim > 0 && !data.is_empty()) {
            data.shrink_to_fit();
            self.vectors += data.len() / dim;
            self.pos.insert(id, self.owners.len());
            self.owners.push(Owner { id, dim, data });
        }
    }

    /// The `limit` owners nearest to `q`, each by its best vector: (id,
    /// similarity), best first, ties by id. Owners of another dimension
    /// match nothing.
    pub fn top(&self, q: &[f32], limit: usize) -> Vec<(i64, f32)> {
        use rayon::prelude::*;
        let mut scored: Vec<(i64, f32)> = self
            .owners
            .par_iter()
            .with_min_len(256)
            .filter(|o| o.dim == q.len())
            .map(|o| {
                let best = o
                    .data
                    .chunks_exact(o.dim)
                    .map(|v| dot(q, v))
                    .fold(f32::NEG_INFINITY, f32::max);
                (o.id, best)
            })
            .collect();
        let order = |a: &(i64, f32), b: &(i64, f32)| b.1.total_cmp(&a.1).then(a.0.cmp(&b.0));
        if limit == 0 {
            return Vec::new();
        }
        if scored.len() > limit {
            scored.select_nth_unstable_by(limit - 1, order);
            scored.truncate(limit);
        }
        scored.sort_by(order);
        scored
    }
}

impl From<Vec<(i64, Vec<f32>)>> for ChunkIndex {
    /// Pairs as the store held them before, an owner's id repeating across
    /// its vectors (tests).
    fn from(pairs: Vec<(i64, Vec<f32>)>) -> Self {
        let mut grouped: Vec<(i64, Stored)> = Vec::new();
        for (id, v) in pairs {
            match grouped.iter_mut().find(|(gid, _)| *gid == id) {
                Some((_, Some((dim, data)))) if *dim == v.len() => data.extend(v),
                Some(_) => {}
                None => grouped.push((id, Some((v.len(), v)))),
            }
        }
        let mut idx = Self::default();
        for (id, owner) in grouped {
            idx.put(id, owner);
        }
        idx
    }
}

/// Brute-force top-k over embeddings. Returns (id, similarity), best first.
pub fn top_similar(all: &[(i64, Vec<f32>)], qvec: &[f32], limit: usize) -> Vec<(i64, f32)> {
    let mut scored: Vec<(i64, f32)> = all
        .iter()
        .filter(|(_, v)| v.len() == qvec.len())
        .map(|(id, v)| (*id, dot(qvec, v)))
        .collect();
    scored.sort_by(|a, b| b.1.total_cmp(&a.1).then(a.0.cmp(&b.0)));
    scored.truncate(limit);
    scored
}

/// Like top_similar, but ids repeat (chunks): a file scores as its best chunk.
pub fn top_similar_grouped(
    all: &[(i64, Vec<f32>)],
    qvec: &[f32],
    limit: usize,
) -> Vec<(i64, f32)> {
    let mut best: std::collections::HashMap<i64, f32> = std::collections::HashMap::new();
    for (id, v) in all {
        if v.len() != qvec.len() {
            continue;
        }
        let sim = dot(qvec, v);
        let entry = best.entry(*id).or_insert(f32::NEG_INFINITY);
        if sim > *entry {
            *entry = sim;
        }
    }
    let mut scored: Vec<(i64, f32)> = best.into_iter().collect();
    scored.sort_by(|a, b| b.1.total_cmp(&a.1).then(a.0.cmp(&b.0)));
    scored.truncate(limit);
    scored
}

/// Fuse an FTS ranking with any number of vector candidate lists: RRF over
/// ranks plus a small summed similarity term. Returns (id, score), best first.
pub fn rank_hybrid(fts: Vec<i64>, vecs: Vec<Vec<(i64, f32)>>) -> Vec<(i64, f32)> {
    let mut lists = vec![fts];
    let mut sims: std::collections::HashMap<i64, f32> = std::collections::HashMap::new();
    for vs in vecs {
        for (id, sim) in &vs {
            *sims.entry(*id).or_default() += sim;
        }
        lists.push(vs.into_iter().map(|(id, _)| id).collect());
    }
    let mut fused = rrf_fuse(&lists);
    for (id, score) in fused.iter_mut() {
        *score += VEC_SIM_WEIGHT * sims.get(id).copied().unwrap_or(0.0);
    }
    fused.sort_by(|a, b| b.1.total_cmp(&a.1).then(a.0.cmp(&b.0)));
    fused
}

/// Ordering applied to matched repos.
#[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum RepoSort {
    /// Hybrid retrieval score (default).
    Relevance,
    /// Most recently starred first.
    Starred,
    /// Highest star count first.
    Stars,
}

/// Hybrid search. `qvec` is None when the embedding model is not ready — FTS-only
/// then. Non-relevance sorts reorder the matched candidate set.
pub fn search(
    conn: &Connection,
    store: &VectorStore,
    query: &str,
    qvec: Option<&[f32]>,
    sort: RepoSort,
    limit: usize,
) -> Result<Vec<SearchResult>> {
    // sorting only applies to search matches; the empty-query browse view is
    // always the recently-starred list
    if query.trim().is_empty() {
        return Ok(db::recent_repos(conn, limit)?
            .into_iter()
            .map(|repo| SearchResult { repo, score: 0.0 })
            .collect());
    }

    let fts = db::fts_search(conn, query, CANDIDATES_PER_LIST)?;
    let vecs = match qvec {
        // a repo ranks by its best README chunk
        Some(qvec) => vec![top_similar_grouped(&store.repos, qvec, CANDIDATES_PER_LIST)],
        None => vec![],
    };
    let fused = rank_hybrid(fts, vecs);
    let scores: std::collections::HashMap<i64, f32> = fused.iter().copied().collect();
    // alternate sorts reorder exactly the top-`limit` relevant matches — never
    // a wider pool, so a famous-but-barely-related repo cannot crowd in
    let ids: Vec<i64> = fused.iter().take(limit).map(|(id, _)| *id).collect();
    let mut results: Vec<SearchResult> = db::repos_by_ids(conn, &ids)?
        .into_iter()
        .map(|repo| {
            let score = scores.get(&repo.id).copied().unwrap_or(0.0);
            SearchResult { repo, score }
        })
        .collect();
    results.truncate(limit);
    match sort {
        RepoSort::Relevance => {}
        RepoSort::Starred => results.sort_by(|a, b| {
            b.repo
                .starred_at
                .cmp(&a.repo.starred_at)
                .then(a.repo.id.cmp(&b.repo.id))
        }),
        RepoSort::Stars => results.sort_by(|a, b| {
            b.repo
                .stars
                .cmp(&a.repo.stars)
                .then(a.repo.id.cmp(&b.repo.id))
        }),
    }
    Ok(results)
}

/// What a local search may return.
#[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum LocalScope {
    /// Text files and images mixed (default).
    All,
    /// Text files only.
    Text,
    /// Images only.
    Images,
    /// Videos only (filename matches + semantic shot search — handled by
    /// [`search_videos_scope`], not [`search_files`]).
    Videos,
    /// Folders by name (#24), no files: handled by [`crate::dir_search`],
    /// not [`search_files`].
    Folders,
}

/// Hybrid search over local files: filename/content FTS + e5 text vectors +
/// SigLIP image vectors, all fused by rank. The two vector spaces cover
/// disjoint id sets (text files vs images), so their similarities never mix.
/// `scope` restricts which kinds of files come back.
pub fn search_files(
    conn: &Connection,
    store: &VectorStore,
    query: &str,
    qvec: Option<&[f32]>,
    image_qvec: Option<&[f32]>,
    scope: LocalScope,
    limit: usize,
) -> Result<Vec<crate::files::FileHit>> {
    use crate::files;
    // `ext:pdf`, `>10mb`, `7d`, `in:docs` come out of the text first; the
    // caller has already embedded the cleaned text (see search_local)
    let (filters, text) = crate::filters::parse(query);
    let now = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_secs() as i64)
        .unwrap_or(0);
    if text.trim().is_empty() {
        return if filters.is_empty() {
            files::recent_files(conn, limit)
        } else {
            files::files_matching(conn, &filters, now, limit)
        };
    }
    let query = text.as_str();
    // filters sieve the candidates after ranking, so widen the net when any
    // are set or a narrow filter could empty a full page of good matches
    let per_list = if filters.is_empty() { CANDIDATES_PER_LIST } else { CANDIDATES_PER_LIST * 8 };
    let fts_hits = files::files_fts_search(conn, query, per_list)?;
    let snippets: std::collections::HashMap<i64, String> = fts_hits
        .iter()
        .filter(|(_, s)| s.contains('\u{1}'))
        .map(|(id, s)| (*id, s.clone()))
        .collect();
    let fts: Vec<i64> = fts_hits.into_iter().map(|(id, _)| id).collect();
    let mut vecs = Vec::new();
    if let Some(qvec) = qvec {
        // a file ranks by its best chunk. This used to be skipped for the
        // Images scope (images had no text), but OCR text now lives in the
        // same chunk space — images without text simply aren't in it, so
        // there is nothing to exclude anymore.
        vecs.push(store.file_chunks.top(qvec, per_list));
    }
    if scope != LocalScope::Text {
        if let Some(image_qvec) = image_qvec {
            vecs.push(store.images.top(image_qvec, per_list));
        }
    }
    let fused = rank_hybrid(fts, vecs);
    let scores: std::collections::HashMap<i64, f32> = fused.iter().copied().collect();
    // fetch the full candidate set, filter by scope, then truncate
    let ids: Vec<i64> = fused.iter().map(|(id, _)| *id).collect();
    let mut hits = files::files_by_ids(conn, &ids, &scores)?;
    if !filters.is_empty() {
        hits.retain(|h| filters.matches(h.ext.as_deref(), h.size, h.mtime, &h.path, now));
    }
    match scope {
        LocalScope::All => {}
        LocalScope::Text => hits.retain(|h| !files::is_image_ext(h.ext.as_deref())),
        LocalScope::Images => hits.retain(|h| files::is_image_ext(h.ext.as_deref())),
        // the videos scope never reaches search_files (see search_videos_scope);
        // returning video-ext files here keeps the function total anyway
        LocalScope::Videos => {
            hits.retain(|h| crate::videos::is_video_ext(h.ext.as_deref()));
        }
        // the folders scope never reaches search_files either; no file is a folder
        LocalScope::Folders => hits.clear(),
    }
    hits.truncate(limit);
    for h in &mut hits {
        h.snippet = snippets.get(&h.id).cloned();
    }
    Ok(hits)
}

/// Hybrid search over browser bookmarks: title/url/folder FTS + one e5
/// vector per bookmark.
pub fn search_bookmarks(
    conn: &Connection,
    store: &VectorStore,
    query: &str,
    qvec: Option<&[f32]>,
    limit: usize,
) -> Result<Vec<crate::bookmarks::BookmarkHit>> {
    use crate::bookmarks;
    if query.trim().is_empty() {
        return Ok(Vec::new());
    }
    let fts = bookmarks::bookmarks_fts_search(conn, query, CANDIDATES_PER_LIST)?;
    let keyword: std::collections::HashSet<i64> = fts.iter().copied().collect();
    let vecs = match qvec {
        Some(qvec) => vec![top_similar(&store.bookmarks, qvec, CANDIDATES_PER_LIST)],
        None => vec![],
    };
    let fused = rank_hybrid(fts, vecs);
    let scores: std::collections::HashMap<i64, f32> = fused.iter().copied().collect();
    // over-fetch, then collapse the same URL bookmarked in several browsers
    // (Edge + Edge SxS…) into its best-ranked row
    let ids: Vec<i64> = fused.iter().take(limit * 2).map(|(id, _)| *id).collect();
    let mut hits = bookmarks::bookmarks_by_ids(conn, &ids, &scores)?;
    let keyword_urls: std::collections::HashSet<String> =
        hits.iter().filter(|h| keyword.contains(&h.id)).map(|h| h.url.clone()).collect();
    let mut seen = std::collections::HashSet::new();
    hits.retain(|h| seen.insert(h.url.clone()));
    hits.truncate(limit);
    let urls: Vec<String> = hits.iter().map(|h| h.url.clone()).collect();
    let mut by_url = browsers_by_url(conn, "bookmarks", &urls)?;
    for h in &mut hits {
        h.fuzzy = !keyword_urls.contains(&h.url);
        h.browsers = by_url.remove(&h.url).unwrap_or_else(|| vec![h.browser.clone()]);
    }
    Ok(hits)
}

/// Hybrid search over browser history: title/url FTS + one e5 vector each,
/// with a visit-count boost so frequently-visited pages float up.
pub fn search_history(
    conn: &Connection,
    store: &VectorStore,
    query: &str,
    qvec: Option<&[f32]>,
    limit: usize,
) -> Result<Vec<crate::history::HistoryHit>> {
    use crate::history;
    if query.trim().is_empty() {
        return Ok(Vec::new());
    }
    let fts = history::history_fts_search(conn, query, CANDIDATES_PER_LIST)?;
    let keyword: std::collections::HashSet<i64> = fts.iter().copied().collect();
    let vecs = match qvec {
        Some(qvec) => vec![top_similar(&store.history, qvec, CANDIDATES_PER_LIST)],
        None => vec![],
    };
    let fused = rank_hybrid(fts, vecs);
    let scores: std::collections::HashMap<i64, f32> = fused.iter().copied().collect();
    // over-fetch so the cross-browser URL dedup below can't starve the limit
    let ids: Vec<i64> = fused.iter().take(limit * 2).map(|(id, _)| *id).collect();
    let mut hits = history::history_by_ids(conn, &ids, &scores)?;
    // light visit-count boost: log-scaled so a popular page nudges ahead of a
    // once-visited one at similar relevance, without dominating the ranking
    for h in &mut hits {
        h.score += 0.001 * ((h.visit_count.max(1) as f32).ln());
    }
    hits.sort_by(|a, b| b.score.total_cmp(&a.score));
    let keyword_urls: std::collections::HashSet<String> =
        hits.iter().filter(|h| keyword.contains(&h.id)).map(|h| h.url.clone()).collect();
    // the same page visited in several browsers (Edge + Edge SxS…) collapses
    // into its best-scoring row
    let mut seen = std::collections::HashSet::new();
    hits.retain(|h| seen.insert(h.url.clone()));
    hits.truncate(limit);
    let urls: Vec<String> = hits.iter().map(|h| h.url.clone()).collect();
    let mut by_url = browsers_by_url(conn, "history", &urls)?;
    for h in &mut hits {
        h.fuzzy = !keyword_urls.contains(&h.url);
        h.browsers = by_url.remove(&h.url).unwrap_or_else(|| vec![h.browser.clone()]);
    }
    Ok(hits)
}

/// Every browser holding each of `urls` in `table` ("bookmarks" or
/// "history"), sorted, for the rows that collapse one URL kept in several.
fn browsers_by_url(
    conn: &Connection,
    table: &str,
    urls: &[String],
) -> Result<std::collections::HashMap<String, Vec<String>>> {
    debug_assert!(table == "bookmarks" || table == "history");
    let mut out: std::collections::HashMap<String, Vec<String>> = std::collections::HashMap::new();
    if urls.is_empty() {
        return Ok(out);
    }
    let marks = vec!["?"; urls.len()].join(",");
    let mut stmt = conn.prepare(&format!(
        "SELECT DISTINCT url, browser FROM {table} WHERE url IN ({marks}) ORDER BY browser"
    ))?;
    let rows = stmt.query_map(rusqlite::params_from_iter(urls.iter()), |r| {
        Ok((r.get::<_, String>(0)?, r.get::<_, String>(1)?))
    })?;
    for row in rows {
        let (url, browser) = row?;
        out.entry(url).or_default().push(browser);
    }
    Ok(out)
}

/// Hybrid search over clipboard history; empty query shows most recent clips.
/// Text clips answer via FTS + e5; image clips via SigLIP text→image
/// (`image_qvec`) — rank fusion keeps the two score spaces apart.
pub fn search_clips(
    conn: &Connection,
    store: &VectorStore,
    query: &str,
    qvec: Option<&[f32]>,
    image_qvec: Option<&[f32]>,
    limit: usize,
) -> Result<Vec<crate::clips::ClipHit>> {
    use crate::clips;
    if query.trim().is_empty() {
        return clips::recent_clips(conn, limit);
    }
    let fts = clips::clips_fts_search(conn, query, CANDIDATES_PER_LIST)?;
    let mut vecs = Vec::new();
    if let Some(qvec) = qvec {
        vecs.push(top_similar(&store.clips, qvec, CANDIDATES_PER_LIST));
    }
    if let Some(iq) = image_qvec {
        vecs.push(top_similar(&store.clip_images, iq, CANDIDATES_PER_LIST));
    }
    let fused = rank_hybrid(fts, vecs);
    let scores: std::collections::HashMap<i64, f32> = fused.iter().copied().collect();
    let ids: Vec<i64> = fused.iter().take(limit).map(|(id, _)| *id).collect();
    clips::clips_by_ids(conn, &ids, &scores)
}

/// Image-to-image search: a query image's SigLIP vector against all indexed
/// image vectors. Scores are raw cosine similarities.
pub fn search_images(
    conn: &Connection,
    store: &VectorStore,
    image_qvec: &[f32],
    limit: usize,
) -> Result<Vec<crate::files::FileHit>> {
    let scored = store.images.top(image_qvec, limit);
    let scores: std::collections::HashMap<i64, f32> = scored.iter().copied().collect();
    let ids: Vec<i64> = scored.into_iter().map(|(id, _)| id).collect();
    crate::files::files_by_ids(conn, &ids, &scores)
}

/// Best shot per video for a SigLIP query vector: (file_id, shot_id, sim),
/// ranked best-first.
fn best_shot_per_video(
    conn: &Connection,
    store: &VectorStore,
    qvec: &[f32],
) -> Result<Vec<(i64, i64, f32)>> {
    if store.video_shots.is_empty() {
        return Ok(Vec::new());
    }
    let owners = crate::videos::shot_owners(conn)?;
    let scored = top_similar(&store.video_shots, qvec, store.video_shots.len());
    let mut best: std::collections::HashMap<i64, (i64, f32)> = std::collections::HashMap::new();
    for (shot_id, sim) in scored {
        let Some(&file_id) = owners.get(&shot_id) else { continue };
        let e = best.entry(file_id).or_insert((shot_id, f32::NEG_INFINITY));
        if sim > e.1 {
            *e = (shot_id, sim);
        }
    }
    let mut winners: Vec<(i64, i64, f32)> =
        best.into_iter().map(|(fid, (sid, sim))| (fid, sid, sim)).collect();
    winners.sort_by(|a, b| b.2.total_cmp(&a.2).then(a.1.cmp(&b.1)));
    Ok(winners)
}

/// Video-shot search in the same SigLIP space (image or text query vector).
/// Shots are grouped per video — a video answers with its best shot only.
pub fn search_video_shots(
    conn: &Connection,
    store: &VectorStore,
    qvec: &[f32],
    limit: usize,
) -> Result<Vec<crate::videos::VideoHit>> {
    let winners = best_shot_per_video(conn, store, qvec)?;
    let scores: std::collections::HashMap<i64, f32> =
        winners.iter().map(|(_, sid, sim)| (*sid, *sim)).collect();
    let ids: Vec<i64> = winners.into_iter().take(limit).map(|(_, sid, _)| sid).collect();
    crate::videos::hits_by_shot_ids(conn, &ids, &scores)
}

/// The dedicated "videos" scope: filename matches and semantic shot matches,
/// rank-fused (RRF — the two scores live on different scales). A video that
/// matches both ways answers once, preferring its shot representation (it
/// carries the time range and scene thumbnail).
pub fn search_videos_scope(
    conn: &Connection,
    store: &VectorStore,
    query: &str,
    image_qvec: Option<&[f32]>,
    limit: usize,
) -> Result<Vec<crate::videos::VideoHit>> {
    if query.trim().is_empty() {
        return Ok(Vec::new());
    }
    let name_ids = crate::videos::video_name_search(conn, query, CANDIDATES_PER_LIST)?;
    let shot_winners = match image_qvec {
        Some(qv) => best_shot_per_video(conn, store, qv)?,
        None => Vec::new(),
    };
    let sem_ids: Vec<i64> = shot_winners.iter().take(CANDIDATES_PER_LIST).map(|(f, _, _)| *f).collect();
    let mut shot_of: std::collections::HashMap<i64, (i64, f32)> =
        shot_winners.into_iter().map(|(f, s, sim)| (f, (s, sim))).collect();
    // third list: shots whose OCR text contains the query. An exact text hit
    // pins the shot too — it wins over the SigLIP pick, so Enter jumps to
    // where the text actually appears.
    let ocr_hits = crate::videos::video_ocr_search(conn, query, CANDIDATES_PER_LIST)?;
    let ocr_ids: Vec<i64> = ocr_hits.iter().map(|(f, _)| *f).collect();
    for (file_id, shot_id) in ocr_hits {
        shot_of.insert(file_id, (shot_id, 1.0));
    }
    let fused = rrf_fuse(&[name_ids, sem_ids, ocr_ids]);
    let mut out = Vec::new();
    for (file_id, score) in fused.into_iter().take(limit) {
        match shot_of.get(&file_id) {
            Some((shot_id, _)) => {
                let scores: std::collections::HashMap<i64, f32> =
                    [(*shot_id, score)].into_iter().collect();
                out.extend(crate::videos::hits_by_shot_ids(conn, &[*shot_id], &scores)?);
            }
            None => {
                if let Some(h) = crate::videos::file_level_hit(conn, file_id, score)? {
                    out.push(h);
                }
            }
        }
    }
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rrf_prefers_items_in_both_lists() {
        // 2 appears in both lists (ranks 1 and 0) → must beat 1 and 3.
        let fused = rrf_fuse(&[vec![1, 2], vec![2, 3]]);
        assert_eq!(fused[0].0, 2);
        let ids: Vec<i64> = fused.iter().map(|(id, _)| *id).collect();
        assert_eq!(ids.len(), 3);
        // deterministic tie-break: 1 (rank 0) vs 3 (rank 1) → 1 scores higher
        assert_eq!(ids, vec![2, 1, 3]);
    }

    #[test]
    fn web_search_finds_mid_token_substrings_and_dedupes_browsers() {
        // repro of issue #1: "sms" must reach "longsms" (FTS tokenizes it as
        // one token, so only the LIKE supplement can), and the same URL from
        // Edge + Edge SxS must collapse to one row
        let conn = crate::db::open_in_memory().unwrap();
        conn.execute_batch(
            "INSERT INTO bookmarks (url, title, folder, browser, added_at) VALUES
               ('https://longsms.net/app/shop', '选购号码 · longsms', '公网', 'edge', 1),
               ('https://longsms.net/app/shop', '选购号码 · longsms', '公网', 'edge sxs', 1);
             INSERT INTO history (url, title, browser, visit_count, last_visit) VALUES
               ('https://hero-sms.com/cn', '接码平台 – HeroSMS', 'edge', 5, 1),
               ('https://longsms.net/app/shop', 'Buy numbers · longsms', 'edge', 11, 1),
               ('https://longsms.net/app/shop', 'Buy numbers · longsms', 'edge sxs', 11, 1);",
        )
        .unwrap();
        let store = VectorStore::empty();

        // raw FTS really cannot see it (guards the root-cause diagnosis)
        assert!(!crate::db::build_fts_query("sms").is_empty());
        let raw: i64 = conn
            .query_row(
                "SELECT COUNT(*) FROM bookmarks_fts WHERE bookmarks_fts MATCH 'sms*'",
                [],
                |r| r.get(0),
            )
            .unwrap();
        assert_eq!(raw, 0, "unicode61 FTS matches token prefixes only");

        let hits = search_bookmarks(&conn, &store, "sms", None, 10).unwrap();
        assert_eq!(hits.len(), 1, "substring supplement + cross-browser dedup");
        assert!(hits[0].url.contains("longsms"));

        let hits = search_history(&conn, &store, "sms", None, 10).unwrap();
        assert_eq!(hits.len(), 2, "hero-sms (FTS) + longsms (substring), deduped");
        let urls: Vec<&str> = hits.iter().map(|h| h.url.as_str()).collect();
        assert!(urls.contains(&"https://hero-sms.com/cn"));
        assert!(urls.contains(&"https://longsms.net/app/shop"));

        // LIKE wildcards in user input stay literal
        assert!(search_bookmarks(&conn, &store, "%", None, 10).unwrap().is_empty());
    }

    /// issue #5: one row per URL lists every browser holding it, and a hit
    /// found only by its vector is marked fuzzy.
    #[test]
    fn web_hits_list_all_browsers_and_mark_meaning_only_matches() {
        let conn = crate::db::open_in_memory().unwrap();
        conn.execute_batch(
            "INSERT INTO bookmarks (id, url, title, folder, browser, added_at) VALUES
               (1, 'https://www.bilibili.com/', '哔哩哔哩', 'fun', 'librewolf', 1),
               (2, 'https://www.bilibili.com/', 'bilibili', 'video', 'helium', 1),
               (3, 'https://techcrunch.com/', 'TechCrunch', 'news', 'helium', 1);
             INSERT INTO history (id, url, title, browser, visit_count, last_visit) VALUES
               (1, 'https://www.bilibili.com/', 'bilibili', 'librewolf', 9, 1),
               (2, 'https://www.bilibili.com/', 'bilibili', 'chrome', 2, 1),
               (3, 'https://techcrunch.com/', 'TechCrunch', 'helium', 1, 1);",
        )
        .unwrap();
        // every vector points the same way: each bookmark is a "semantic" hit
        let mut store = VectorStore::empty();
        store.bookmarks = (1..=3).map(|id| (id, vec![1.0, 0.0])).collect();
        store.history = (1..=3).map(|id| (id, vec![1.0, 0.0])).collect();
        let q = [1.0, 0.0];

        let hits = search_bookmarks(&conn, &store, "bili", Some(&q), 10).unwrap();
        let bili = hits.iter().find(|h| h.url.contains("bilibili")).unwrap();
        assert_eq!(bili.browsers, vec!["helium", "librewolf"], "one row, both browsers, sorted");
        assert!(!bili.fuzzy, "matched by keyword");
        let tc = hits.iter().find(|h| h.url.contains("techcrunch")).unwrap();
        assert!(tc.fuzzy, "only the vector matched");
        assert_eq!(tc.browsers, vec!["helium"]);
        assert_eq!(hits.len(), 2);

        let hits = search_history(&conn, &store, "bili", Some(&q), 10).unwrap();
        let bili = hits.iter().find(|h| h.url.contains("bilibili")).unwrap();
        assert_eq!(bili.browsers, vec!["chrome", "librewolf"]);
        assert!(!bili.fuzzy);
        assert!(hits.iter().find(|h| h.url.contains("techcrunch")).unwrap().fuzzy);

        // no vector: only keyword hits, none fuzzy
        let hits = search_bookmarks(&conn, &store, "bili", None, 10).unwrap();
        assert_eq!(hits.len(), 1);
        assert!(!hits[0].fuzzy);
    }

    #[test]
    fn images_scope_ranks_by_ocr_text_semantics() {
        // an image whose only searchable signal is its OCR text's e5 chunk
        // vector must surface in the Images scope (the old code skipped the
        // chunk-vector list there, which predates OCR)
        let conn = crate::db::open_in_memory().unwrap();
        conn.execute_batch(
            "INSERT INTO folders (path) VALUES ('/p');
             INSERT INTO files (folder_id, path, name, ext, size, mtime, content) VALUES
               (1, '/p/receipt.png', 'receipt.png', 'png', 1, 1, 'refund policy screenshot'),
               (1, '/p/beach.png', 'beach.png', 'png', 1, 1, NULL);",
        )
        .unwrap();
        let store = VectorStore {
            file_chunks: vec![(1, vec![1.0, 0.0])].into(),
            ..VectorStore::empty()
        };
        // query vector aligned with the OCR chunk; query text matches no name
        let hits = search_files(
            &conn,
            &store,
            "退款截图",
            Some(&[1.0, 0.0]),
            None,
            LocalScope::Images,
            10,
        )
        .unwrap();
        assert_eq!(hits.len(), 1, "OCR-text semantic hit must surface in Images scope");
        assert_eq!(hits[0].name, "receipt.png");
    }

    #[test]
    fn videos_scope_fuses_name_and_shot_hits() {
        let conn = crate::db::open_in_memory().unwrap();
        conn.execute_batch(
            "INSERT INTO folders (path) VALUES ('/v');
             INSERT INTO files (folder_id, path, name, ext, size, mtime) VALUES
               (1, '/v/sunset-drone.mp4', 'sunset-drone.mp4', 'mp4', 1, 1),
               (1, '/v/longsms-tutorial.mp4', 'longsms-tutorial.mp4', 'mp4', 1, 1),
               (1, '/v/notes.md', 'notes.md', 'md', 1, 1);
             INSERT INTO video_index (file_id, mtime, duration_ms, shot_count) VALUES (1, 1, 9000, 1);",
        )
        .unwrap();
        // one embedded shot for sunset-drone.mp4: vector [1, 0]
        conn.execute(
            "INSERT INTO video_shots (file_id, start_ms, end_ms, ts_ms, thumb, embedding, model)
             VALUES (1, 3000, 6000, 4500, 'x', ?1, 'm')",
            rusqlite::params![[0u8, 0, 128, 63, 0, 0, 0, 0].as_slice()],
        )
        .unwrap();
        let store = VectorStore::load(&conn).unwrap();
        assert_eq!(store.video_shots.len(), 1);

        // filename-only match (mid-token!): whole-file hit, no time range
        let hits = search_videos_scope(&conn, &store, "sms", None, 10).unwrap();
        assert_eq!(hits.len(), 1);
        assert_eq!(hits[0].name, "longsms-tutorial.mp4");
        assert_eq!(hits[0].end_ms, 0, "file-level representation");

        // semantic-only match: shot hit carries its range
        let hits = search_videos_scope(&conn, &store, "sunset scene", Some(&[1.0, 0.0]), 10).unwrap();
        assert!(hits.iter().any(|h| h.name == "sunset-drone.mp4" && h.start_ms == 3000 && h.end_ms == 6000));

        // both ways at once: one row, shot representation preferred
        let hits = search_videos_scope(&conn, &store, "sunset", Some(&[1.0, 0.0]), 10).unwrap();
        let drone: Vec<_> = hits.iter().filter(|h| h.name == "sunset-drone.mp4").collect();
        assert_eq!(drone.len(), 1, "no duplicate for name+shot double match");
        assert_eq!(drone[0].start_ms, 3000, "shot representation wins");

        // non-video files never leak into the scope
        assert!(search_videos_scope(&conn, &store, "notes", None, 10).unwrap().is_empty());
    }

    #[test]
    fn videos_scope_matches_shot_ocr_text_and_pins_the_shot() {
        let conn = crate::db::open_in_memory().unwrap();
        conn.execute_batch(
            "INSERT INTO folders (path) VALUES ('/v');
             INSERT INTO files (folder_id, path, name, ext, size, mtime) VALUES
               (1, '/v/meeting.mp4', 'meeting.mp4', 'mp4', 1, 1);
             INSERT INTO video_index (file_id, mtime, duration_ms, shot_count) VALUES (1, 1, 60000, 3);
             INSERT INTO video_shots (file_id, start_ms, end_ms, ts_ms, thumb, ocr_text) VALUES
               (1, 0, 10000, 5000, 'x', ''),
               (1, 10000, 20000, 15000, 'x', '第三季度退款政策说明'),
               (1, 20000, 30000, 25000, 'x', '退款政策附录');",
        )
        .unwrap();
        let store = VectorStore::empty();
        // CJK substring of the OCR text, no name match, no vectors: the hit
        // must land on the EARLIEST matching shot's time range
        let hits = search_videos_scope(&conn, &store, "退款政策", None, 10).unwrap();
        assert_eq!(hits.len(), 1, "one row per video");
        assert_eq!(hits[0].start_ms, 10000, "earliest matching shot pinned");
        assert_eq!(hits[0].end_ms, 20000);
        // no OCR match, nothing else to go on: empty
        assert!(search_videos_scope(&conn, &store, "预算", None, 10).unwrap().is_empty());
    }

    #[test]
    fn rrf_empty() {
        assert!(rrf_fuse(&[]).is_empty());
        assert!(rrf_fuse(&[vec![], vec![]]).is_empty());
    }

    #[test]
    fn vector_search_orders_by_similarity() {
        let conn = crate::db::open_in_memory().unwrap();
        for (id, name) in [(1, "a/a"), (2, "b/b"), (3, "c/c")] {
            crate::db::upsert_repo(
                &conn,
                &crate::db::Repo {
                    id,
                    full_name: name.into(),
                    description: None,
                    language: None,
                    topics: vec![],
                    stars: 0,
                    html_url: String::new(),
                    homepage: None,
                    archived: false,
                    fork: false,
                    starred_at: None,
                    pushed_at: None,
                },
            )
            .unwrap();
        }
        crate::db::put_repo_chunks(&conn, 1, "h", &[vec![1.0, 0.0]]).unwrap();
        crate::db::put_repo_chunks(&conn, 2, "h", &[vec![0.0, 1.0]]).unwrap();
        crate::db::put_repo_chunks(&conn, 3, "h", &[vec![0.7, 0.7]]).unwrap();
        let store = VectorStore::load(&conn).unwrap();
        let hits: Vec<i64> = top_similar(&store.repos, &[1.0, 0.0], 3)
            .into_iter()
            .map(|(id, _)| id)
            .collect();
        assert_eq!(hits, vec![1, 3, 2]);
        // dimension-mismatched query vectors match nothing rather than panicking
        assert!(top_similar(&store.repos, &[1.0, 0.0, 0.0], 3).is_empty());

        // grouped: a file scores as its best chunk
        let chunks = vec![
            (10i64, vec![0.2, 0.0]),
            (10i64, vec![0.9, 0.0]),
            (11i64, vec![0.5, 0.0]),
        ];
        let grouped = top_similar_grouped(&chunks, &[1.0, 0.0], 5);
        assert_eq!(grouped[0], (10, 0.9));
        assert_eq!(grouped[1], (11, 0.5));
    }

    /// The owner-grouped scan returns exactly what the old per-vector scan
    /// did: same ids, same similarities, same order, ties by id, for every
    /// cut. Includes repeated vectors (ties), several sizes of owner, and
    /// owners of another dimension.
    #[test]
    fn chunk_index_ranks_exactly_like_the_flat_scan() {
        let mut seed = 0x2545_F491_4F6C_DD1Du64;
        let mut next = || {
            seed ^= seed << 13;
            seed ^= seed >> 7;
            seed ^= seed << 17;
            seed
        };
        let dim = 8;
        let mut pairs: Vec<(i64, Vec<f32>)> = Vec::new();
        for owner in 0..400i64 {
            for _ in 0..(1 + next() % 5) {
                // values from a small set, so many vectors and scores tie
                let v: Vec<f32> = (0..dim).map(|_| (next() % 5) as f32 - 2.0).collect();
                pairs.push((owner, v));
            }
        }
        pairs.push((900, vec![1.0; dim + 1])); // another dimension
        let idx = ChunkIndex::from(pairs.clone());
        assert_eq!(idx.len(), pairs.len(), "the other dimension is held, only never scored");
        for _ in 0..20 {
            let q: Vec<f32> = (0..dim).map(|_| (next() % 5) as f32 - 2.0).collect();
            for limit in [0, 1, 7, 50, 399, 400, 401, 1000] {
                assert_eq!(idx.top(&q, limit), top_similar_grouped(&pairs, &q, limit), "limit {limit}");
            }
        }
        // one vector per owner (images) against the plain scan
        let singles: Vec<(i64, Vec<f32>)> = (0..300).map(|i| (i, vec![(next() % 3) as f32, 1.0])).collect();
        let idx = ChunkIndex::from(singles.clone());
        assert_eq!(idx.top(&[1.0, 0.5], 40), top_similar(&singles, &[1.0, 0.5], 40));
        // replacing and dropping owners
        let mut idx = ChunkIndex::from(vec![(1, vec![1.0, 0.0]), (2, vec![0.0, 1.0]), (3, vec![0.5, 0.5])]);
        idx.put(1, None);
        idx.put(2, Some((2, vec![0.9, 0.0, 0.1, 0.0])));
        assert_eq!(idx.len(), 3);
        assert_eq!(idx.top(&[1.0, 0.0], 5), vec![(2, 0.9), (3, 0.5)]);
        idx.put(3, None);
        idx.put(2, None);
        assert!(idx.is_empty() && idx.top(&[1.0, 0.0], 5).is_empty());
    }

    #[test]
    fn vector_input_changes_hybrid_ranking() {
        let conn = crate::db::open_in_memory().unwrap();
        for (id, name, desc) in [(1, "a/cli", "terminal tool"), (2, "b/gui", "desktop tool")] {
            crate::db::upsert_repo(
                &conn,
                &crate::db::Repo {
                    id,
                    full_name: name.into(),
                    description: Some(desc.into()),
                    language: None,
                    topics: vec![],
                    stars: 0,
                    html_url: String::new(),
                    homepage: None,
                    archived: false,
                    fork: false,
                    starred_at: Some(format!("2026-01-0{id}T00:00:00Z")),
                    pushed_at: None,
                },
            )
            .unwrap();
        }
        crate::db::put_repo_chunks(&conn, 1, "h", &[vec![1.0, 0.0]]).unwrap();
        crate::db::put_repo_chunks(&conn, 2, "h", &[vec![0.0, 1.0]]).unwrap();

        let store = VectorStore::load(&conn).unwrap();
        // both match FTS equally on "tool"; the query vector must break the tie
        let towards_1 =
            search(&conn, &store, "tool", Some(&[1.0, 0.0]), RepoSort::Relevance, 10).unwrap();
        let towards_2 =
            search(&conn, &store, "tool", Some(&[0.0, 1.0]), RepoSort::Relevance, 10).unwrap();
        assert_eq!(towards_1.len(), 2);
        assert_eq!(towards_1[0].repo.id, 1, "qvec [1,0] must rank repo 1 first");
        assert_eq!(towards_2[0].repo.id, 2, "qvec [0,1] must rank repo 2 first");
        // scores align with the repo they belong to (regression: zip misalignment)
        assert!(towards_1[0].score > towards_1[1].score);

        // FTS-only fallback still returns both
        let fts_only = search(&conn, &store, "tool", None, RepoSort::Relevance, 10).unwrap();
        assert_eq!(fts_only.len(), 2);

        // alternate sorts reorder matches: repo 2 starred later, repo 1 has more stars
        conn.execute("UPDATE repos SET stars = 500 WHERE id = 1", []).unwrap();
        let by_starred = search(&conn, &store, "tool", None, RepoSort::Starred, 10).unwrap();
        assert_eq!(by_starred[0].repo.id, 2, "starred_at 2026-01-02 wins");
        let by_stars = search(&conn, &store, "tool", None, RepoSort::Stars, 10).unwrap();
        assert_eq!(by_stars[0].repo.id, 1, "500 stars wins");
    }

    #[test]
    fn empty_query_returns_recent() {
        let conn = crate::db::open_in_memory().unwrap();
        let store = VectorStore::empty();
        let results = search(&conn, &store, "   ", None, RepoSort::Relevance, 10).unwrap();
        assert!(results.is_empty());
    }
}
