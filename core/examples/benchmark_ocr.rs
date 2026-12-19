//! Measure the same image and scanned-PDF OCR paths used by the local index.

use anyhow::{anyhow, ensure, Result};
use magpie_core::{
    files::{pdf_ocr_plan, pdf_page_images},
    ocr::{tesseract::Tesseract, Ocr},
};
use std::{path::Path, time::Instant};

type ExtractText = Box<dyn FnMut(&image::DynamicImage) -> Result<String>>;

fn main() -> Result<()> {
    let mut args = std::env::args_os().skip(1).peekable();
    let engine = args.next().ok_or_else(|| anyhow!("missing OCR engine ID"))?;
    let cache = args.next().ok_or_else(|| anyhow!("missing model cache path"))?;
    let engine = engine.to_str().ok_or_else(|| anyhow!("invalid engine ID"))?;
    ensure!(args.peek().is_some(), "provide at least one OCR input");
    let mut extract: ExtractText = if engine == "tesseract" {
        let ocr = Tesseract::new("")?;
        Box::new(move |image| ocr.extract_text(image))
    } else {
        magpie_core::ocr::require_local_model(Path::new(&cache), engine)?;
        let mut ocr = Ocr::new_with_model(Path::new(&cache), engine, 4, &mut |_| {})?;
        Box::new(move |image| ocr.extract_text(image))
    };
    for path in args {
        let path = Path::new(&path);
        let start = Instant::now();
        let text = if path.extension().is_some_and(|ext| ext.eq_ignore_ascii_case("pdf")) {
            let (pages, native) = pdf_ocr_plan(path).ok_or_else(|| anyhow!("could not parse scan"))?;
            ensure!(pages.len() == 1 && native.trim().is_empty(), "expected an image-only page");
            let images = pdf_page_images(path, &pages, 50);
            ensure!(images.len() == 1, "expected one embedded image");
            extract(&images[0])?
        } else {
            extract(&image::open(path)?)?
        };
        println!(
            "{}",
            serde_json::json!({
                "case": path.file_stem().unwrap_or_default().to_string_lossy(),
                "text": text,
                "ms": start.elapsed().as_millis(),
            }),
        );
    }
    Ok(())
}
