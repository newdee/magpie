//! Hybrid retrieval: FTS5 BM25 + vector cosine, fused with Reciprocal Rank Fusion.

use anyhow::Result;
use rusqlite::Connection;
use serde::Serialize;
use std::collections::HashSet;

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

/// All embedding vectors held resident in memory. Reload after any embed or
/// sync pass; per-query loading from SQLite does not survive chunk-scale
/// corpora (tens of MB per keystroke).
pub struct VectorStore {
    /// (repo_id, chunk vector); repo_id repeats across a repo's README chunks.
    pub repos: Vec<(i64, Vec<f32>)>,
    /// (file_id, chunk vector); file_id repeats across a file's chunks.
    pub file_chunks: Vec<(i64, Vec<f32>)>,
    pub images: Vec<(i64, Vec<f32>)>,
    pub bookmarks: Vec<(i64, Vec<f32>)>,
    pub history: Vec<(i64, Vec<f32>)>,
    pub clips: Vec<(i64, Vec<f32>)>,
    /// (shot_id, SigLIP vector) — one entry per representative video frame.
    pub video_shots: Vec<(i64, Vec<f32>)>,
    /// (clip_id, SigLIP vector) — image clips, searchable by description.
    pub clip_images: Vec<(i64, Vec<f32>)>,
}

impl VectorStore {
    /// Loads the spaces of the selected models. Sources that exist only in
    /// the E5 Small and SigLIP Base spaces stay empty while another model
    /// is selected.
    pub fn load(conn: &Connection) -> Result<Self> {
        let text = crate::models::selected_text(conn)?;
        let image = crate::models::selected_image(conn)?;
        let legacy_text = text.is_legacy_space();
        let default_image = image.is_default();
        let when = |on: bool, load: &dyn Fn() -> Result<Vec<(i64, Vec<f32>)>>| {
            if on { load() } else { Ok(Vec::new()) }
        };
        Ok(Self {
            repos: when(legacy_text, &|| db::all_repo_chunk_embeddings(conn))?,
            file_chunks: crate::files::all_file_chunk_embeddings(conn, text.namespace)?,
            images: crate::files::all_image_embeddings(conn, image.namespace)?,
            bookmarks: when(legacy_text, &|| crate::bookmarks::all_bookmark_embeddings(conn))?,
            history: when(legacy_text, &|| crate::history::all_history_embeddings(conn))?,
            clips: when(legacy_text, &|| crate::clips::all_clip_embeddings(conn))?,
            video_shots: crate::videos::all_shot_embeddings(conn, image.namespace)?,
            clip_images: when(default_image, &|| crate::clips::all_clip_image_embeddings(conn))?,
        })
    }

    pub fn empty() -> Self {
        Self {
            repos: Vec::new(),
            file_chunks: Vec::new(),
            images: Vec::new(),
            bookmarks: Vec::new(),
            history: Vec::new(),
            clips: Vec::new(),
            video_shots: Vec::new(),
            clip_images: Vec::new(),
        }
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

/// One list of vector evidence from lists in different embedding spaces:
/// they interleave by rank (earlier lists first within a rank), a file keeps
/// only its best position, and each similarity is relative to its own
/// list's best, since cosines from different models are not comparable.
fn merge_vector_lists(lists: Vec<Vec<(i64, f32)>>) -> Vec<(i64, f32)> {
    let longest = lists.iter().map(Vec::len).max().unwrap_or(0);
    let tops: Vec<f32> = lists.iter().map(|l| l.first().map_or(1.0, |(_, s)| s.max(f32::EPSILON))).collect();
    let mut seen = HashSet::new();
    let mut out = Vec::new();
    for rank in 0..longest {
        for (list, top) in lists.iter().zip(&tops) {
            if let Some(&(id, sim)) = list.get(rank) {
                if seen.insert(id) {
                    out.push((id, sim / top));
                }
            }
        }
    }
    out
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
/// SigLIP image vectors, all fused by rank. Images with OCR text appear in
/// both vector spaces, so the two lists merge into one (see
/// [`merge_vector_lists`]) instead of adding up. `scope` restricts which
/// kinds of files come back.
pub fn search_files(
    conn: &Connection,
    store: &VectorStore,
    query: &str,
    qvec: Option<&[f32]>,
    image_qvec: Option<&[f32]>,
    scope: LocalScope,
    limit: usize,
) -> Result<Vec<crate::files::FileHit>> {
    Ok(search_files_ranked(conn, store, query, qvec, image_qvec, scope, limit)?.0)
}

/// Return exact Hebrew match IDs as well, so callers can keep those matches
/// first when applying further in-tier ranking.
pub fn search_files_ranked(
    conn: &Connection,
    store: &VectorStore,
    query: &str,
    qvec: Option<&[f32]>,
    image_qvec: Option<&[f32]>,
    scope: LocalScope,
    limit: usize,
) -> Result<(Vec<crate::files::FileHit>, HashSet<i64>)> {
    use crate::files;
    // `ext:pdf`, `>10mb`, `7d`, `in:docs` come out of the text first; the
    // caller has already embedded the cleaned text (see search_local)
    let (filters, text) = crate::filters::parse(query);
    let now = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_secs() as i64)
        .unwrap_or(0);
    if text.trim().is_empty() {
        // Restrict before LIMIT so newer documents cannot hide older images.
        if scope == LocalScope::Images {
            let mut filters = filters;
            if filters.exts.is_empty() {
                filters.exts.extend(files::IMAGE_EXTS.iter().map(|ext| ext.to_string()));
            } else {
                filters.exts.retain(|ext| files::is_image_ext(Some(ext)));
                if filters.exts.is_empty() {
                    return Ok((Vec::new(), HashSet::new()));
                }
            }
            return Ok((files::files_matching(conn, &filters, now, limit)?, HashSet::new()));
        }
        let hits = if filters.is_empty() {
            files::recent_files(conn, limit)?
        } else {
            files::files_matching(conn, &filters, now, limit)?
        };
        return Ok((hits, HashSet::new()));
    }
    let query = text.as_str();
    // filters sieve the candidates after ranking, so widen the net when any
    // are set or a narrow filter could empty a full page of good matches
    let per_list = if filters.is_empty() { CANDIDATES_PER_LIST } else { CANDIDATES_PER_LIST * 8 };
    let fts_hits = files::ranked_files_fts_search(conn, query, per_list)?;
    let exact_may_extend_past_limit =
        fts_hits.len() == per_list && fts_hits.last().is_some_and(|hit| hit.hebrew_exact);
    let mut hebrew_exact: HashSet<i64> = fts_hits
        .iter()
        .filter(|h| h.hebrew_exact)
        .map(|h| h.id)
        .collect();
    let fts: Vec<i64> = fts_hits.iter().map(|h| h.id).collect();
    let snippets: std::collections::HashMap<i64, String> = fts_hits
        .into_iter()
        .map(|h| (h.id, h.snippet))
        .collect();
    // a file ranks by its best chunk; images with OCR text sit in this
    // space as well as in the image space
    let text_vecs = qvec.map(|q| top_similar_grouped(&store.file_chunks, q, per_list));
    let image_vecs = image_qvec
        .filter(|_| scope != LocalScope::Text)
        .map(|q| top_similar(&store.images, q, per_list));
    let vecs = match (text_vecs, image_vecs) {
        (Some(text), Some(images)) if scope == LocalScope::Images => vec![merge_vector_lists(vec![images, text])],
        (Some(text), Some(images)) => vec![merge_vector_lists(vec![text, images])],
        (text, images) => text.into_iter().chain(images).collect(),
    };
    let mut fused = rank_hybrid(fts, vecs);
    // If the keyword shortlist filled with exact matches, an additional
    // vector candidate may be exact too. Classify only those candidates.
    if exact_may_extend_past_limit {
        let additional: Vec<i64> = fused
            .iter()
            .map(|(id, _)| *id)
            .filter(|id| !hebrew_exact.contains(id))
            .collect();
        if !additional.is_empty() {
            hebrew_exact.extend(files::exact_hebrew_file_ids(conn, query, &additional)?);
        }
    }
    if !hebrew_exact.is_empty() {
        fused.sort_by_key(|(id, _)| !hebrew_exact.contains(id));
    }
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
    let hebrew_query = query.chars().any(|c| ('א'..='ת').contains(&c));
    for h in &mut hits {
        if let Some(snippet) = snippets.get(&h.id) {
            if hebrew_query && !snippet.is_empty() {
                // Only inspect returned keyword matches. A vector-only hit
                // does not claim a highlighted keyword match.
                let content: Option<String> = conn.query_row(
                    "SELECT content FROM files WHERE id = ?1",
                    [h.id],
                    |r| r.get(0),
                )?;
                h.snippet = content.as_deref()
                    .and_then(|text| crate::hebrew::expanded_snippet(text, query));
            }
            if h.snippet.is_none() && snippet.contains('\u{1}') {
                h.snippet = Some(snippet.clone());
            }
        }
    }
    Ok((hits, hebrew_exact))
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
    let scored = top_similar(&store.images, image_qvec, limit);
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
    fn image_filters_apply_before_limit() {
        let conn = crate::db::open_in_memory().unwrap();
        conn.execute_batch(
            "INSERT INTO folders(path) VALUES ('/fixture');
             INSERT INTO files(folder_id, path, name, ext, size, mtime) VALUES
               (1, '/fixture/a.png', 'a.png', 'png', 1, 1),
               (1, '/fixture/b.txt', 'b.txt', 'txt', 1, 2);",
        ).unwrap();
        let store = VectorStore::empty();
        let images = |q| search_files(&conn, &store, q, None, None, LocalScope::Images, 1).unwrap();
        for query in ["", "in:fixture", "ext:txt ext:png"] {
            assert_eq!(images(query)[0].name, "a.png");
        }
        assert!(images("ext:txt").is_empty());
    }

    #[test]
    fn image_ocr_keyword_hits_have_real_highlights_without_models() {
        let conn = crate::db::open_in_memory().unwrap();
        conn.execute_batch(
            "INSERT INTO folders(path) VALUES ('/synthetic');
             INSERT INTO files(folder_id, path, name, ext, size, mtime, content)
             VALUES (1, '/synthetic/card.png', 'card.png', 'png', 1, 1, 'הבית החדש REF42');",
        )
        .unwrap();
        let store = VectorStore::empty();
        for query in ["הבית החדש REF42", "בית חדש REF42"] {
            let hits = search_files(&conn, &store, query, None, None, LocalScope::Images, 3).unwrap();
            assert_eq!(hits.len(), 1, "{query}");
            let snippet = hits[0].snippet.as_ref().unwrap();
            assert!(snippet.contains("\u{1}הבית\u{2}"), "{snippet:?}");
            assert!(snippet.contains("\u{1}REF42\u{2}"), "{snippet:?}");
        }
        let no_match = "כוכב REF99";
        assert!(search_files(&conn, &store, no_match, None, None, LocalScope::Images, 3).unwrap().is_empty());
        let store = VectorStore {
            file_chunks: vec![(1, vec![1.0])],
            ..store
        };
        let vector_hits = search_files(&conn, &store, no_match, Some(&[1.0]), None, LocalScope::Images, 3).unwrap();
        assert_eq!(vector_hits.len(), 1);
        assert!(vector_hits[0].snippet.is_none());
    }

    #[test]
    fn ocr_text_vectors_do_not_outrank_the_visual_match_for_images() {
        let conn = crate::db::open_in_memory().unwrap();
        conn.execute_batch(
            "INSERT INTO folders(path) VALUES ('/synthetic');
             INSERT INTO files(folder_id, path, name, ext, size, mtime, content) VALUES
               (1, '/synthetic/screen.png', 'screen.png', 'png', 1, 1, 'הבית הסגול'),
               (1, '/synthetic/red.png', 'red.png', 'png', 1, 1, NULL),
               (1, '/synthetic/note.txt', 'note.txt', 'txt', 1, 1, 'רשימת קניות');",
        )
        .unwrap();
        // raw cosines as the two models produce them: E5 high for anything,
        // SigLIP low even for the right image
        let store = VectorStore {
            file_chunks: vec![(1, vec![0.82, 0.57]), (3, vec![0.80, 0.60])],
            images: vec![(2, vec![0.12, 0.0]), (1, vec![0.02, 0.0])],
            ..VectorStore::empty()
        };
        let ids = |scope| {
            search_files(&conn, &store, "עיגול אדום", Some(&[1.0, 0.0]), Some(&[1.0, 0.0]), scope, 3)
                .unwrap().iter().map(|h| h.id).collect::<Vec<_>>()
        };
        assert_eq!(ids(LocalScope::Images), [2, 1]);
        assert_eq!(ids(LocalScope::Text), [3]);
        assert_eq!(ids(LocalScope::All)[0], 1, "text evidence leads the mixed scope");
    }

    #[test]
    fn exact_hebrew_match_survives_semantic_ranking_and_limit() {
        let conn = crate::db::open_in_memory().unwrap();
        conn.execute_batch(
            "INSERT INTO folders(path) VALUES ('/p');
             INSERT INTO files(folder_id, path, name, size, mtime, content) VALUES
               (1, '/p/a', 'a', 1, 1, 'הבית'),
               (1, '/p/b', 'b', 1, 1, 'בַּיִת');",
        )
        .unwrap();
        let store = VectorStore {
            file_chunks: vec![(1, vec![1.0])],
            ..VectorStore::empty()
        };
        let hits = search_files(&conn, &store, "בית", Some(&[1.0]), None, LocalScope::All, 1)
            .unwrap();
        assert_eq!(hits.iter().map(|h| h.id).collect::<Vec<_>>(), [2]);
    }

    #[test]
    fn hebrew_vector_candidates_outside_the_keyword_shortlist_are_checked_for_exact_matches() {
        let conn = crate::db::open_in_memory().unwrap();
        conn.execute_batch(
            "INSERT INTO folders(path) VALUES ('/p');
             WITH RECURSIVE seq(id) AS (SELECT 1 UNION ALL SELECT id + 1 FROM seq WHERE id < 60)
             INSERT INTO files(id, folder_id, path, name, size, mtime, content)
             SELECT id, 1, '/p/' || id, 'x', 1, 1, 'בית' FROM seq;
             INSERT INTO files(id, folder_id, path, name, size, mtime, content)
             VALUES (61, 1, '/p/prefix', 'prefix', 1, 1, 'הבית');",
        )
        .unwrap();
        let shortlisted: HashSet<_> = crate::files::files_fts_search(&conn, "בית", CANDIDATES_PER_LIST)
            .unwrap()
            .into_iter()
            .map(|(id, _)| id)
            .collect();
        let extra_exact = (1..=60).find(|id| !shortlisted.contains(id)).unwrap();
        let store = VectorStore {
            file_chunks: vec![(61, vec![1.0]), (extra_exact, vec![0.0])],
            ..VectorStore::empty()
        };
        let (hits, exact) =
            search_files_ranked(&conn, &store, "בית", Some(&[1.0]), None, LocalScope::All, 100)
                .unwrap();
        assert!(exact.contains(&extra_exact));
        assert!(!exact.contains(&61));
        assert_eq!(hits.last().unwrap().id, 61);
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
            file_chunks: vec![(1, vec![1.0, 0.0])],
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
             VALUES (1, 3000, 6000, 4500, 'x', ?1, ?2)",
            rusqlite::params![
                [0u8, 0, 128, 63, 0, 0, 0, 0].as_slice(),
                crate::siglip::IMAGE_EMBED_MODEL_ID
            ],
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
        assert!(VectorStore::load(&conn).unwrap().repos.is_empty(), "the Base default leaves E5 Small vectors out");
        crate::db::meta_set(&conn, crate::models::TEXT_MODEL_META, crate::models::LEGACY_TEXT_KEY).unwrap();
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
        crate::db::meta_set(&conn, crate::models::TEXT_MODEL_META, crate::models::LEGACY_TEXT_KEY).unwrap();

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
