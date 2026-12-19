//! Check filename indexing, FFmpeg decoding and poster generation on synthetic media.

use anyhow::{Context, Result, ensure};
use magpie_core::{db, files, videos::{self, DecodeOpts}};
use std::{path::PathBuf, process::Command};

fn main() -> Result<()> {
    let root = PathBuf::from(std::env::args_os().nth(1).context("provide a validation directory")?);
    if std::env::args_os().nth(2).as_deref() == Some(std::ffi::OsStr::new("--cached-image")) {
        return verify_hebrew_image_search(&root);
    }
    std::fs::create_dir_all(&root)?;
    let nonce = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH)?.as_nanos();
    let fixtures = root.join(format!("video-fixtures-{}-{nonce}", std::process::id()));
    std::fs::create_dir(&fixtures)?;
    let (ffmpeg, source) = videos::ensure_ffmpeg_with(&root, &mut |_| {})?;
    let video = fixtures.join("test-scene.mp4");
    let status = Command::new(ffmpeg).args([
        "-v", "error", "-f", "lavfi", "-i", "color=blue:s=320x240:r=10:d=3",
        "-c:v", "mpeg4", "-pix_fmt", "yuv420p",
    ]).arg(&video).status()?;
    ensure!(status.success(), "synthetic video creation failed");
    let conn = db::open_in_memory()?;
    files::add_folder(&conn, fixtures.to_str().context("validation path must be UTF-8")?)?;
    files::index_folders(&conn, |_| {})?;
    ensure!(videos::video_name_search(&conn, "test-scene", 5)?.len() == 1);
    ensure!(videos::pending_videos(&conn)?.len() == 1);
    let path = video.to_str().context("video path must be UTF-8")?;
    let opts = DecodeOpts::default();
    let (shots, duration) = videos::detect_shots(path, opts)?;
    ensure!(!shots.is_empty() && duration >= 2000);
    ensure!(!videos::poster_b64(path, duration, opts, 320)?.is_empty());
    println!("FFmpeg ({source}): filename hit, queued video, {} detected shot(s), and poster", shots.len());
    Ok(())
}

fn verify_hebrew_image_search(root: &std::path::Path) -> Result<()> {
    use image::{Rgb, RgbImage};
    use magpie_core::{
        embed::dot,
        search::{self, LocalScope, VectorStore},
        siglip::Siglip,
    };
    use sysinfo::{ProcessesToUpdate, System};

    let nonce = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH)?.as_nanos();
    let fixtures = root.join(format!("image-fixtures-{}-{nonce}", std::process::id()));
    std::fs::create_dir(&fixtures)?;
    for (name, color) in [
        ("red.png", [224, 16, 16]),
        ("blue.png", [16, 16, 224]),
        ("green.png", [16, 224, 16]),
    ] {
        RgbImage::from_pixel(224, 224, Rgb(color)).save(fixtures.join(name))?;
    }
    let conn = db::open_in_memory()?;
    files::add_folder(&conn, fixtures.to_str().context("validation path must be UTF-8")?)?;
    files::index_folders(&conn, |_| {})?;
    let pid = sysinfo::get_current_pid().map_err(anyhow::Error::msg)?;
    let mut system = System::new();
    let mut rss_mib = || {
        system.refresh_processes(ProcessesToUpdate::Some(&[pid]), false);
        system.process(pid).map_or(0, |process| process.memory() / 1_048_576)
    };
    let baseline = rss_mib();
    let mut model = Siglip::new_cached(&root.join("models"), magpie_core::models::default_image(), 4)?;
    let loaded = rss_mib();
    ensure!(files::embed_pending_images(&conn, &mut model, |_, _| {})? == 3);
    ensure!(files::embed_pending_images(&conn, &mut model, |_, _| {})? == 0);
    let store = VectorStore::load(&conn)?;
    let text = "תמונה בצבע אדום";
    let query = model.embed_query(text)?;
    let after_inference = rss_mib();
    drop(model);
    println!(
        "Working set MiB: baseline={baseline} loaded={loaded} after_inference={after_inference} after_drop={}",
        rss_mib(),
    );
    ensure!(store.images.len() == 3);
    for vector in store.images.iter().map(|(_, vec)| vec).chain(std::iter::once(&query)) {
        ensure!(vector.len() == 768 && vector.iter().all(|x| x.is_finite()));
        ensure!(dot(vector, vector) > 0.99);
    }
    ensure!(search::search_files(&conn, &store, text, None, None, LocalScope::Images, 3)?.is_empty());
    let hits = search::search_files(&conn, &store, text, None, Some(&query), LocalScope::Images, 3)?;
    println!("Hebrew image query order: {:?}", hits.iter().map(|hit| &hit.name).collect::<Vec<_>>());
    ensure!(hits.first().is_some_and(|hit| hit.name == "red.png"));
    println!("Three vectors written, zero on the second pass, zero keyword-only hits.");
    Ok(())
}
