use anyhow::{ensure, Result};
use magpie_core::{
    db, embed::Embedder, files, models,
    search::{search_files, LocalScope, VectorStore},
    siglip::Siglip,
};
use std::{fs, path::PathBuf};

#[test]
#[ignore = "requires MAGPIE_TEST_MODEL_CACHE with cached default text and image models"]
fn rebuild_missing_vectors_without_rescanning() -> Result<()> {
    let cache = PathBuf::from(std::env::var_os("MAGPIE_TEST_MODEL_CACHE").expect("model cache"));
    let dir = std::env::temp_dir().join(format!("magpie-vectors-{}", std::process::id()));
    fs::create_dir(&dir)?;
    let png = dir.join("fixture.png");
    image::RgbImage::from_pixel(224, 224, image::Rgb([255u8, 0, 0])).save(&png)?;
    let conn = db::open_in_memory()?;
    files::add_folder(&conn, &dir.to_string_lossy())?;
    files::index_folders(&conn, |_| {})?;
    // Simulate OCR already present when the semantic pass failed.
    conn.execute("UPDATE files SET content = 'בדיקה', text_embed_dirty = 0", [])?;
    let text = models::selected_text(&conn)?;
    let mut encoder = Embedder::load(&cache, text, 2, false, &mut |_| {}, &|| false)?;
    ensure!(files::embed_pending_files(&conn, &mut encoder, |_, _| {})? == 1);
    ensure!(files::embed_pending_files(&conn, &mut encoder, |_, _| {})? == 0);
    drop(encoder);

    let spec = models::selected_image(&conn)?;
    let mut vision = Siglip::load(&cache, spec, 2, false, &mut |_| {}, &|| false)?;
    ensure!(files::embed_pending_images(&conn, &mut vision, |_, _| {})? == 1);
    ensure!(files::embed_pending_images(&conn, &mut vision, |_, _| {})? == 0);
    fs::remove_file(png)?;
    fs::remove_dir(dir)?;

    let store = VectorStore::load(&conn)?;
    ensure!(files::all_file_chunk_embeddings(&conn, text.namespace)?.len() == 1);
    let query = "solid red square";
    let search = |vec: Option<&[f32]>| {
        search_files(&conn, &store, query, None, vec, LocalScope::Images, 1)
    };
    ensure!(search(None)?.is_empty());
    let vector = vision.embed_query(query)?;
    ensure!(search(Some(&vector))?.first().is_some_and(|hit| hit.name == "fixture.png"));
    Ok(())
}
