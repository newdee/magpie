//! Rank synthetic Hebrew/English documents and drawn images with every
//! catalog model; reports top-1 accuracy, MRR, latency and working set.
//!
//! verify_model_catalog <model cache> [text|image|all] [--download]
//! verify_model_catalog --write-fixtures <directory>

use anyhow::{Context, Result};
use image::{Rgb, RgbImage};
use magpie_core::{embed::{dot, Embedder}, models, siglip::Siglip};
use std::{path::PathBuf, time::Instant};
use sysinfo::{ProcessesToUpdate, System};

const DOCS: &[&str] = &[
    "חשבונית חשמל לחודש מרץ: סכום לתשלום 412 ש\"ח, מועד אחרון לתשלום 15 באפריל.",
    "מתכון לעוגת גבינה אפויה עם בסיס פירורי ביסקוויטים ושמנת חמוצה.",
    "הוראות התקנה של מדפסת אלחוטית: חברו את המדפסת לרשת ה-Wi-Fi והתקינו את מנהל ההתקן.",
    "סיכום פגישה עם צוות הפיתוח: הוחלט לדחות את שחרור הגרסה בשבוע בגלל באגים בממשק.",
    "טופס בקשה לחידוש דרכון: יש לצרף תמונת פספורט ותעודת זהות בתוקף.",
    "תחזית מזג אוויר: גשם כבד צפוי בצפון הארץ, ירידה בטמפרטורות ורוחות חזקות.",
    "Quarterly sales report: revenue grew 12 percent, driven by strong demand in Europe.",
    "Hiking trail guide: the northern loop is 14 km with a steep climb to the summit.",
    "Car insurance renewal notice: your policy expires on June 30 and the premium increased slightly.",
    "Guide to repotting succulents: use well-draining soil and water sparingly.",
    "חשבונית מים לחודש מרץ: צריכה של 18 קוב בתקופת החיוב.",
    "מתכון למרק עדשים כתומות עם כמון ולימון.",
    "Printer ink cartridge order confirmation, delivery expected on Tuesday.",
    "פרוטוקול ישיבת ועד הבית: הוחלט לצבוע את חדר המדרגות.",
    "Passport photo size requirements: 35 by 45 millimetres on a white background.",
    "מסלול טיול רגלי קצר ומישורי בעמק, מתאים למשפחות עם ילדים קטנים.",
];

const TEXT_QUERIES: &[(&str, usize)] = &[
    ("כמה צריך לשלם על החשמל", 0),
    ("עוגה עם גבינה", 1),
    ("איך מחברים מדפסת לרשת האלחוטית", 2),
    ("מה הוחלט על מועד שחרור הגרסה", 3),
    ("אילו מסמכים צריך לחידוש דרכון", 4),
    ("האם ירד גשם בצפון", 5),
    ("דוח הכנסות רבעוני", 6),
    ("מסלול הליכה ארוך עם טיפוס תלול לפסגה", 7),
    ("חידוש ביטוח רכב", 8),
    ("איך לשתול מחדש צמחים בעציץ", 9),
    ("electricity bill amount due", 0),
    ("cheesecake recipe", 1),
    ("set up a wireless printer", 2),
    ("weather forecast heavy rain in the north", 5),
];

const SHAPES: &[(&str, &str, &str)] = &[
    ("red-circle", "עיגול אדום", "a red circle"),
    ("blue-square", "ריבוע כחול", "a blue square"),
    ("green-triangle", "משולש ירוק", "a green triangle"),
    ("checkerboard", "לוח שחמט בשחור ולבן", "a black and white checkerboard"),
    ("stripes", "פסים צהובים ושחורים", "yellow and black stripes"),
    ("target", "מטרה של עיגולים אדומים ולבנים", "a red and white bullseye target"),
    ("star", "כוכב צהוב", "a yellow star"),
    ("heart", "לב סגול", "a purple heart"),
    ("arrow", "חץ שחור שמצביע ימינה", "a black arrow pointing right"),
    ("smiley", "פרצוף מחייך צהוב", "a yellow smiley face"),
    ("sunset", "שמיים כתומים וסגולים בשקיעה", "an orange and purple sunset sky"),
    ("waves", "גלים כחולים", "blue wavy lines"),
];

fn draw(name: &str) -> RgbImage {
    const N: u32 = 256;
    let white = Rgb([250, 250, 250]);
    RgbImage::from_fn(N, N, |x, y| {
        let (fx, fy) = (x as f32 - 128.0, y as f32 - 128.0);
        let r = (fx * fx + fy * fy).sqrt();
        match name {
            "red-circle" if r < 80.0 => Rgb([220, 20, 20]),
            "blue-square" if (48..208).contains(&x) && (48..208).contains(&y) => Rgb([20, 40, 220]),
            "green-triangle" if (40..216).contains(&y) && (fx.abs() as u32) < (y - 40) / 2 => Rgb([20, 170, 40]),
            "checkerboard" => if (x / 32 + y / 32).is_multiple_of(2) { Rgb([10, 10, 10]) } else { white },
            "stripes" => if (y / 32).is_multiple_of(2) { Rgb([240, 210, 20]) } else { Rgb([10, 10, 10]) },
            "target" if r < 112.0 => if ((r / 16.0) as u32).is_multiple_of(2) { Rgb([210, 20, 20]) } else { white },
            "star" if r < 100.0 && r < 40.0 + 60.0 * ((fy.atan2(fx) * 2.5).cos().abs()).powi(3) => Rgb([245, 200, 20]),
            "heart" if {
                let (hx, hy) = (fx / 90.0, -fy / 90.0 + 0.1);
                (hx * hx + hy * hy - 1.0).powi(3) - hx * hx * hy.powi(3) < 0.0
            } => Rgb([130, 30, 170]),
            "arrow" if ((-90.0..30.0).contains(&fx) && fy.abs() < 18.0) || ((30.0..100.0).contains(&fx) && fy.abs() < 100.0 - fx) => Rgb([10, 10, 10]),
            "smiley" if r < 100.0 => {
                let eye = |cx: f32| ((fx - cx).powi(2) + (fy + 30.0).powi(2)).sqrt() < 12.0;
                let mouth = fy > 15.0 && (r - 55.0).abs() < 7.0;
                if eye(-35.0) || eye(35.0) || mouth { Rgb([10, 10, 10]) } else { Rgb([250, 210, 30]) }
            }
            "sunset" => {
                let t = y as f32 / N as f32;
                Rgb([(250.0 - 120.0 * t) as u8, (140.0 - 110.0 * t) as u8, (40.0 + 140.0 * t) as u8])
            }
            "waves" => if ((fy + 18.0 * (fx / 20.0).sin()) / 12.0).floor() as i32 % 3 == 0 { Rgb([20, 80, 210]) } else { white },
            _ => white,
        }
    })
}

struct Meter(System, sysinfo::Pid);

impl Meter {
    fn mib(&mut self) -> u64 {
        self.0.refresh_processes(ProcessesToUpdate::Some(&[self.1]), false);
        self.0.process(self.1).map_or(0, |p| p.memory() / 1_048_576)
    }
}

fn rank(query: &[f32], items: &[Vec<f32>], expected: usize) -> usize {
    let target = dot(query, &items[expected]);
    1 + items.iter().enumerate().filter(|(i, v)| *i != expected && dot(query, v) > target).count()
}

fn report(label: &str, ranks: &[usize]) -> f32 {
    let top1 = ranks.iter().filter(|&&r| r == 1).count();
    let mrr = ranks.iter().map(|&r| 1.0 / r as f32).sum::<f32>() / ranks.len() as f32;
    println!("  {label}: top1 {top1}/{} mrr {mrr:.3} ranks {ranks:?}", ranks.len());
    mrr
}

fn main() -> Result<()> {
    if std::env::args().nth(1).as_deref() == Some("--write-fixtures") {
        let dir = PathBuf::from(std::env::args_os().nth(2).context("provide a fixture directory")?);
        std::fs::create_dir_all(&dir)?;
        for (i, doc) in DOCS.iter().enumerate() {
            std::fs::write(dir.join(format!("doc{:02}.txt", i + 1)), doc)?;
        }
        for (name, _, _) in SHAPES {
            draw(name).save(dir.join(format!("{name}.png")))?;
        }
        println!("{} documents and {} images in {}", DOCS.len(), SHAPES.len(), dir.display());
        return Ok(());
    }
    let cache = PathBuf::from(std::env::args_os().nth(1).context("provide the model cache")?);
    let which = std::env::args().nth(2).unwrap_or_else(|| "all".into());
    let download = std::env::args().any(|a| a == "--download");
    let threads = magpie_core::threads::cores().min(4);
    let mut meter = Meter(System::new(), sysinfo::get_current_pid().map_err(anyhow::Error::msg)?);
    let baseline = meter.mib();
    println!("baseline working set {baseline} MiB, {threads} threads");
    let mut last = String::new();
    let mut progress = |p: String| {
        if p.ends_with("0%") && p != last {
            println!("    {p}");
            last = p;
        }
    };

    if which != "image" {
        for spec in models::TEXT_MODELS {
            println!("{} ({}, {} d)", spec.label, spec.namespace, spec.dim);
            if download {
                models::fetch_snapshot(spec.repo, spec.revision, &spec.snapshot(&cache), &spec.files(), &mut progress, &|| false)?;
            }
            let started = Instant::now();
            let mut model = Embedder::load(&cache, spec, threads, false, &mut |_| {}, &|| false)?;
            let load_ms = started.elapsed().as_millis();
            let loaded = meter.mib();
            let started = Instant::now();
            let docs: Vec<String> = DOCS.iter().map(|d| d.to_string()).collect();
            let vectors = model.embed_passages(&docs)?;
            let passage_ms = started.elapsed().as_millis();
            anyhow::ensure!(vectors.iter().all(|v| v.len() == spec.dim && (dot(v, v) - 1.0).abs() < 1e-3));
            let started = Instant::now();
            let ranks: Vec<usize> = TEXT_QUERIES.iter()
                .map(|(q, want)| model.embed_query(q).map(|v| rank(&v, &vectors, *want)))
                .collect::<Result<_>>()?;
            let query_ms = started.elapsed().as_millis() as f32 / TEXT_QUERIES.len() as f32;
            let peak = meter.mib();
            report("hebrew+english", &ranks);
            drop(model);
            println!("  load {load_ms} ms, 16 passages {passage_ms} ms, query {query_ms:.0} ms; working set loaded {loaded} peak {peak} after drop {} MiB", meter.mib());
        }
    }
    if which != "text" {
        let mut images: Vec<_> = SHAPES.iter().map(|(name, _, _)| image::DynamicImage::ImageRgb8(draw(name))).collect();
        if let Some(dir) = std::env::args().skip_while(|a| a != "--distractors").nth(1) {
            for entry in std::fs::read_dir(dir)? {
                let path = entry?.path();
                if path.extension().is_some_and(|e| e == "png") {
                    images.push(image::open(path)?);
                }
            }
            println!("  with {} distractor images", images.len() - SHAPES.len());
        }
        for spec in models::IMAGE_MODELS {
            println!("{} ({}, {} d)", spec.label, spec.namespace, spec.dim);
            if download {
                models::fetch_snapshot(spec.repo, spec.revision, &spec.snapshot(&cache), &spec.files(), &mut progress, &|| false)?;
            }
            let started = Instant::now();
            let mut model = Siglip::load(&cache, spec, threads, false, &mut |_| {}, &|| false)?;
            let load_ms = started.elapsed().as_millis();
            let loaded = meter.mib();
            let started = Instant::now();
            let mut vectors = Vec::new();
            for img in &images {
                let mut v = model.embed_dynamic(img.clone())?;
                magpie_core::embed::normalize(&mut v);
                anyhow::ensure!(v.len() == spec.dim);
                vectors.push(v);
            }
            let image_ms = started.elapsed().as_millis() as f32 / images.len() as f32;
            let mut he = Vec::new();
            let mut en = Vec::new();
            for (i, (_, hebrew, english)) in SHAPES.iter().enumerate() {
                he.push(rank(&model.embed_query(hebrew)?, &vectors, i));
                en.push(rank(&model.embed_query(english)?, &vectors, i));
            }
            let peak = meter.mib();
            report("hebrew", &he);
            report("english", &en);
            drop(model);
            println!("  load {load_ms} ms, image {image_ms:.0} ms; working set loaded {loaded} peak {peak} after drop {} MiB", meter.mib());
        }
    }
    Ok(())
}
