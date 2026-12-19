//! Verify the app's text model loader and cross-language search on synthetic
//! files, with the text model a new profile selects.

use anyhow::{Context, Result, ensure};
use magpie_core::{db, embed::Embedder, files, models, search::{self, LocalScope, VectorStore}};
use std::path::PathBuf;

fn main() -> Result<()> {
    let root = PathBuf::from(std::env::args_os().nth(1).context("provide a validation directory")?);
    std::fs::create_dir_all(&root)?;
    let nonce = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH)?.as_nanos();
    let fixtures = root.join(format!("fixtures-{}-{nonce}", std::process::id()));
    std::fs::create_dir(&fixtures)?;
    std::fs::write(fixtures.join("garden.txt"), "Tomatoes grow well in sunny soil with regular watering.")?;
    std::fs::write(fixtures.join("travel.txt"), "רכבת מהירה מקשרת בין ערים ומקצרת את זמן הנסיעה.")?;
    std::fs::write(fixtures.join("music.txt"), "An orchestra plays a classical symphony in a concert hall.")?;
    let conn = db::open_in_memory()?;
    files::add_folder(&conn, fixtures.to_str().context("validation path must be UTF-8")?)?;
    files::index_folders(&conn, |_| {})?;
    let spec = models::selected_text(&conn)?;
    println!("{} ({})", spec.label, spec.namespace);
    let mut model = Embedder::load(&root.join("models"), spec, 4, true, &mut |status| {
        if !status.starts_with("downloading") {
            println!("{status}");
        }
    }, &|| false)?;
    ensure!(files::embed_pending_files(&conn, &mut model, |_, _| {})? == 3);
    let store = VectorStore::load(&conn)?;
    for (query, expected) in [
        ("איך לטפל בצמחי עגבנייה בגינה?", "garden.txt"),
        ("fast intercity rail service", "travel.txt"),
    ] {
        let query_files = |vector: Option<&[f32]>| {
            search::search_files(&conn, &store, query, vector, None, LocalScope::All, 3)
        };
        ensure!(query_files(None)?.is_empty(), "keyword-only search returned a hit");
        let vector = model.embed_query(query)?;
        ensure!(vector.len() == spec.dim && vector.iter().all(|x| x.is_finite()));
        let hits = query_files(Some(&vector))?;
        ensure!(hits.first().is_some_and(|hit| hit.name == expected), "expected top hit {expected}");
        println!("{}-dimensional semantic query ranked {expected} first; keyword-only returned no hits", spec.dim);
    }
    Ok(())
}
