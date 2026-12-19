//! Selectable embedding models. Each entry pins an official repository
//! revision, verifies its weight files, and names the vector namespace its
//! output belongs to; vectors from different namespaces are never compared.

use anyhow::{bail, Context, Result};
use rusqlite::Connection;
use sha2::{Digest, Sha256};
use std::path::{Path, PathBuf};

use crate::db;

/// A file inside a pinned snapshot. Weights carry their LFS SHA-256.
pub struct Asset {
    pub path: &'static str,
    pub bytes: u64,
    pub sha256: Option<&'static str>,
}

pub struct TextModel {
    pub key: &'static str,
    pub label: &'static str,
    pub namespace: &'static str,
    pub repo: &'static str,
    pub revision: &'static str,
    pub weights: Asset,
    /// Directory holding the tokenizer files next to this export.
    pub tokenizer_dir: &'static str,
    pub dim: usize,
}

pub struct ImageModel {
    pub key: &'static str,
    pub label: &'static str,
    pub namespace: &'static str,
    pub repo: &'static str,
    pub revision: &'static str,
    pub text: Asset,
    pub vision: Asset,
    pub dim: usize,
}

pub const TEXT_TOKENIZER_FILES: [&str; 4] =
    ["tokenizer.json", "config.json", "special_tokens_map.json", "tokenizer_config.json"];
pub const IMAGE_SUPPORT_FILES: [&str; 3] =
    ["tokenizer.json", "preprocessor_config.json", "tokenizer_config.json"];

pub const TEXT_MODELS: &[TextModel] = &[
    TextModel {
        key: "e5-small",
        label: "Multilingual E5 Small",
        namespace: crate::embed::TEXT_EMBED_MODEL_ID,
        repo: "intfloat/multilingual-e5-small",
        revision: "614241f622f53c4eeff9890bdc4f31cfecc418b3",
        weights: Asset {
            path: "onnx/model.onnx",
            bytes: 470_268_510,
            sha256: Some("ca456c06b3a9505ddfd9131408916dd79290368331e7d76bb621f1cba6bc8665"),
        },
        tokenizer_dir: "",
        dim: 384,
    },
    TextModel {
        key: "e5-base-int8",
        label: "Multilingual E5 Base INT8",
        namespace: "multilingual-e5-base-d1287505-qint8-mean-768",
        repo: "intfloat/multilingual-e5-base",
        revision: "d128750597153bb5987e10b1c3493a34e5a4502a",
        weights: Asset {
            path: "onnx/model_qint8_avx512_vnni.onnx",
            bytes: 278_686_411,
            sha256: Some("2523551878658b305550d8759443822dbfda9ed9c8012ef2c354ba2c5b9de503"),
        },
        tokenizer_dir: "onnx/",
        dim: 768,
    },
    TextModel {
        key: "e5-large-int8",
        label: "Multilingual E5 Large INT8",
        namespace: "multilingual-e5-large-3d7cfbda-qint8-mean-1024",
        repo: "intfloat/multilingual-e5-large",
        revision: "3d7cfbdacd47fdda877c5cd8a79fbcc4f2a574f3",
        weights: Asset {
            path: "onnx/model_qint8_avx512_vnni.onnx",
            bytes: 561_845_741,
            sha256: Some("46f5d13dba7ade0160c67d346087d870162950882be17ff9319f873cf6fedff1"),
        },
        tokenizer_dir: "onnx/",
        dim: 1024,
    },
];

pub const IMAGE_MODELS: &[ImageModel] = &[
    ImageModel {
        key: "siglip2-base-224-int8",
        label: "SigLIP 2 Base 224 INT8",
        namespace: crate::siglip::IMAGE_EMBED_MODEL_ID,
        repo: "onnx-community/siglip2-base-patch16-224-ONNX",
        revision: "ba1f3b0843f24bc5417d38e19c37b287d719b2f4",
        text: Asset {
            path: "onnx/text_model_quantized.onnx",
            bytes: 283_438_275,
            sha256: Some("3a0603d3a00c05a80a6ded4743c16aaac7b1e62cdcc7e362e7ce418659b96400"),
        },
        vision: Asset {
            path: "onnx/vision_model_quantized.onnx",
            bytes: 94_553_333,
            sha256: Some("5f2b401c1a4fc095702a5d45348e17ad46c4f87064085365b43c6e8eaa5c0070"),
        },
        dim: 768,
    },
];

pub const TEXT_MODEL_META: &str = "text_model";
pub const IMAGE_MODEL_META: &str = "image_model";
/// E5 Small: the text model of profiles from before the selector existed.
pub const LEGACY_TEXT_KEY: &str = "e5-small";
/// The least memory of the measured tiers, at Small's accuracy.
pub const DEFAULT_TEXT_KEY: &str = "e5-base-int8";

pub fn default_text() -> &'static TextModel {
    text_model(DEFAULT_TEXT_KEY).expect("the default text model is in the catalog")
}

pub fn default_image() -> &'static ImageModel {
    &IMAGE_MODELS[0]
}

pub fn text_model(key: &str) -> Option<&'static TextModel> {
    TEXT_MODELS.iter().find(|m| m.key == key)
}

pub fn image_model(key: &str) -> Option<&'static ImageModel> {
    IMAGE_MODELS.iter().find(|m| m.key == key)
}

/// The persisted text choice; an unknown key falls back to the default.
pub fn selected_text(conn: &Connection) -> Result<&'static TextModel> {
    Ok(db::meta_get(conn, TEXT_MODEL_META)?
        .as_deref()
        .and_then(text_model)
        .unwrap_or_else(default_text))
}

pub fn selected_image(conn: &Connection) -> Result<&'static ImageModel> {
    Ok(db::meta_get(conn, IMAGE_MODEL_META)?
        .as_deref()
        .and_then(image_model)
        .unwrap_or_else(default_image))
}

/// The effective choices, so a snapshot of a profile on its defaults
/// still names them.
pub fn resolved_selection(conn: &Connection) -> Result<[(&'static str, &'static str); 2]> {
    Ok([
        (TEXT_MODEL_META, selected_text(conn)?.key),
        (IMAGE_MODEL_META, selected_image(conn)?.key),
    ])
}

impl TextModel {
    /// The E5 Small space, the only one repositories, bookmarks, history
    /// and clipboard text are embedded in.
    pub fn is_legacy_space(&self) -> bool {
        self.namespace == crate::embed::TEXT_EMBED_MODEL_ID
    }

    pub fn download_bytes(&self) -> u64 {
        self.weights.bytes
    }

    pub fn snapshot(&self, cache_dir: &Path) -> PathBuf {
        snapshot_dir(cache_dir, self.repo, self.revision)
    }

    pub fn files(&self) -> Vec<(String, Option<&Asset>)> {
        let mut files = vec![(self.weights.path.to_string(), Some(&self.weights))];
        files.extend(TEXT_TOKENIZER_FILES.iter().map(|f| (format!("{}{f}", self.tokenizer_dir), None)));
        files
    }
}

impl ImageModel {
    pub fn is_default(&self) -> bool {
        self.namespace == default_image().namespace
    }

    pub fn download_bytes(&self) -> u64 {
        self.text.bytes + self.vision.bytes
    }

    pub fn snapshot(&self, cache_dir: &Path) -> PathBuf {
        snapshot_dir(cache_dir, self.repo, self.revision)
    }

    pub fn files(&self) -> Vec<(String, Option<&Asset>)> {
        let mut files = vec![
            (self.text.path.to_string(), Some(&self.text)),
            (self.vision.path.to_string(), Some(&self.vision)),
        ];
        files.extend(IMAGE_SUPPORT_FILES.iter().map(|f| (f.to_string(), None)));
        files
    }
}

/// `models--org--name/snapshots/<revision>` — the layout hf-hub writes, so
/// earlier verified caches are reused.
pub fn snapshot_dir(cache_dir: &Path, repo: &str, revision: &str) -> PathBuf {
    cache_dir
        .join(format!("models--{}", repo.replace('/', "--")))
        .join("snapshots")
        .join(revision)
}

/// True when every snapshot file is present at its pinned size.
pub fn snapshot_ready(snapshot: &Path, files: &[(String, Option<&Asset>)]) -> bool {
    files.iter().all(|(path, asset)| {
        std::fs::metadata(snapshot.join(path))
            .is_ok_and(|m| m.is_file() && asset.is_none_or(|a| m.len() == a.bytes))
    })
}

/// Fetches missing files of a pinned snapshot from the immutable revision
/// URL. Weights are hashed before they become visible under their final
/// name; a mismatch deletes the download.
pub fn fetch_snapshot(
    repo: &str,
    revision: &str,
    snapshot: &Path,
    files: &[(String, Option<&Asset>)],
    progress: &mut dyn FnMut(String),
    cancelled: &dyn Fn() -> bool,
) -> Result<()> {
    let endpoint = crate::download::hf_endpoint();
    let total: u64 = files.iter().filter_map(|(_, a)| a.map(|a| a.bytes)).sum();
    let mut finished = 0u64;
    for (path, asset) in files {
        let dest = snapshot.join(path);
        if dest.is_file() && asset.is_none_or(|a| dest.metadata().is_ok_and(|m| m.len() == a.bytes)) {
            finished += asset.map_or(0, |a| a.bytes);
            continue;
        }
        let url = format!("{}/{repo}/resolve/{revision}/{path}", endpoint.trim_end_matches('/'));
        let staged = PathBuf::from(format!("{}.download", dest.display()));
        let name = path.rsplit('/').next().unwrap_or(path);
        crate::download::fetch_file_cancellable(&url, &staged, &mut |done, _| {
            if asset.is_some() && total > 0 {
                progress(format!("downloading {name} {}%", (finished + done) * 100 / total));
            } else {
                progress(format!("downloading {name}"));
            }
        }, cancelled)?;
        if let Some(asset) = asset {
            if let Err(e) = verify(&staged, asset) {
                let _ = std::fs::remove_file(&staged);
                return Err(e);
            }
            finished += asset.bytes;
        }
        std::fs::rename(&staged, &dest).with_context(|| format!("publish {path}"))?;
    }
    Ok(())
}

fn verify(file: &Path, asset: &Asset) -> Result<()> {
    let len = std::fs::metadata(file)?.len();
    if len != asset.bytes {
        bail!("{} has {len} bytes, expected {}", asset.path, asset.bytes);
    }
    let Some(expected) = asset.sha256 else { return Ok(()) };
    let mut hasher = Sha256::new();
    let mut reader = std::fs::File::open(file)?;
    let mut buf = vec![0u8; 1 << 20];
    loop {
        let n = std::io::Read::read(&mut reader, &mut buf)?;
        if n == 0 {
            break;
        }
        hasher.update(&buf[..n]);
    }
    let actual: String = hasher.finalize().iter().map(|b| format!("{b:02x}")).collect();
    if actual != expected {
        bail!("{} SHA-256 mismatch", asset.path);
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn namespaces_are_unique_and_legacy_spaces_keep_their_existing_ids() {
        let mut ids: Vec<_> = TEXT_MODELS.iter().map(|m| m.namespace)
            .chain(IMAGE_MODELS.iter().map(|m| m.namespace)).collect();
        let n = ids.len();
        ids.sort_unstable();
        ids.dedup();
        assert_eq!(ids.len(), n);
        let small = text_model(LEGACY_TEXT_KEY).unwrap();
        assert_eq!(small.namespace, crate::embed::TEXT_EMBED_MODEL_ID);
        assert!(small.is_legacy_space());
        assert_eq!(TEXT_MODELS.iter().filter(|m| m.is_legacy_space()).count(), 1);
        assert_eq!(default_image().namespace, crate::siglip::IMAGE_EMBED_MODEL_ID);
        for m in TEXT_MODELS {
            assert!(m.namespace.ends_with(&m.dim.to_string()), "{}", m.key);
            assert_eq!(m.revision.len(), 40);
        }
        for m in IMAGE_MODELS {
            assert!(m.namespace.ends_with(&m.dim.to_string()) || m.is_default(), "{}", m.key);
            assert_eq!(m.revision.len(), 40);
        }
    }

    #[test]
    fn base_int8_is_the_text_default_and_siglip_base_the_image_default() {
        assert_eq!(default_text().key, "e5-base-int8");
        assert_eq!(default_text().dim, 768);
        assert!(!default_text().is_legacy_space());
        assert_eq!(default_image().key, "siglip2-base-224-int8");
        let conn = crate::db::open_in_memory().unwrap();
        assert_eq!(selected_text(&conn).unwrap().key, "e5-base-int8");
        assert_eq!(selected_image(&conn).unwrap().key, "siglip2-base-224-int8");
    }

    #[test]
    fn selection_round_trips_and_unknown_keys_fall_back() {
        let conn = crate::db::open_in_memory().unwrap();
        for key in ["e5-small", "e5-large-int8", "e5-base-int8"] {
            db::meta_set(&conn, TEXT_MODEL_META, key).unwrap();
            assert_eq!(selected_text(&conn).unwrap().key, key);
        }
        db::meta_set(&conn, TEXT_MODEL_META, "e5-large-int8").unwrap();
        db::meta_set(&conn, IMAGE_MODEL_META, "siglip2-large-256-int8").unwrap();
        assert_eq!(selected_text(&conn).unwrap().dim, 1024);
        assert!(selected_image(&conn).unwrap().is_default());
        db::meta_set(&conn, TEXT_MODEL_META, "gone").unwrap();
        assert_eq!(selected_text(&conn).unwrap().key, default_text().key);
    }

    #[test]
    fn settings_snapshots_carry_the_resolved_selection() {
        let conn = crate::db::open_in_memory().unwrap();
        assert_eq!(
            resolved_selection(&conn).unwrap(),
            [(TEXT_MODEL_META, "e5-base-int8"), (IMAGE_MODEL_META, "siglip2-base-224-int8")],
            "a fresh profile exports its default explicitly"
        );
        db::meta_set(&conn, TEXT_MODEL_META, LEGACY_TEXT_KEY).unwrap();
        assert_eq!(resolved_selection(&conn).unwrap()[0], (TEXT_MODEL_META, "e5-small"));
    }

    #[test]
    fn weights_are_verified_before_publication() {
        let dir = std::env::temp_dir().join(format!("magpie-models-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let file = dir.join("w.onnx");
        std::fs::write(&file, b"abc").unwrap();
        let good = Asset {
            path: "w.onnx",
            bytes: 3,
            sha256: Some("ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad"),
        };
        verify(&file, &good).unwrap();
        let wrong = Asset { sha256: Some("00"), ..good };
        assert!(verify(&file, &wrong).is_err());
        let short = Asset { bytes: 4, sha256: None, path: "w.onnx" };
        assert!(verify(&file, &short).is_err());
        let files = vec![("w.onnx".to_string(), Some(&short))];
        assert!(!snapshot_ready(&dir, &files));
        let _ = std::fs::remove_dir_all(&dir);
    }
}
