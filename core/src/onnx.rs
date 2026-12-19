//! Where the ONNX Runtime library comes from, and the one environment every
//! session is built in.
//!
//! Standard Windows and macOS builds link it into the binary (`ort`'s prebuilt).
//! Dynamic Windows builds ship the CPU DLL beside the executable. On Linux the
//! prebuilt needs glibc 2.38, which leaves out Ubuntu 22.04 and Debian 12, so
//! there `ort` is built with `load-dynamic` and the bundles ship Microsoft's
//! own `libonnxruntime.so` (glibc 2.28), fetched by
//! `scripts/fetch-onnxruntime.sh`. Every model constructor starts from
//! [`environment`], so a missing library is a plain error in the model status
//! instead of a panic inside `ort`.

use ort::environment::Environment;
use std::sync::OnceLock;

/// The process's ONNX Runtime environment, built on first use (on Linux after
/// loading the library) and handed to every session: fastembed's and our own.
///
/// ONNX Runtime allows one environment per process, and `ort` refuses to
/// build a second one even after the first is dropped, so it is kept here for
/// the life of the process. A failure is kept too: it means the library is
/// missing or broken, which a retry within the same run does not change.
pub fn environment() -> anyhow::Result<Environment> {
    static ENV: OnceLock<Result<Environment, String>> = OnceLock::new();
    ENV.get_or_init(build).clone().map_err(anyhow::Error::msg)
}

fn build() -> Result<Environment, String> {
    #[cfg(any(target_os = "linux", all(windows, feature = "dynamic-ort")))]
    let builder = {
        let tried = candidates();
        let path = tried.iter().find(|p| p.is_file()).ok_or_else(|| {
            let list = tried.iter().map(|p| p.display().to_string()).collect::<Vec<_>>().join(", ");
            format!("ONNX Runtime library not found (looked in {list})")
        })?;
        let builder = ort::init_from(path).map_err(|e| format!("load {}: {e}", path.display()))?;
        log::info!("onnx runtime loaded from {}", path.display());
        builder
    };
    #[cfg(not(any(target_os = "linux", all(windows, feature = "dynamic-ort"))))]
    let builder = ort::init();
    builder.build().map_err(|e| format!("ONNX Runtime environment: {e}"))
}

/// Check an explicit development override before the packaged locations.
#[cfg(any(target_os = "linux", all(windows, feature = "dynamic-ort"), test))]
fn candidates() -> Vec<std::path::PathBuf> {
    let mut out = Vec::new();
    if let Some(p) = std::env::var_os("ORT_DYLIB_PATH").filter(|p| !p.is_empty()) {
        out.push(std::path::PathBuf::from(p));
    }
    if let Ok(exe) = std::env::current_exe() {
        #[cfg(any(target_os = "linux", all(test, not(windows))))]
        {
            out.push(exe.with_file_name("../lib/magpie/libonnxruntime.so"));
            out.push(exe.with_file_name("libonnxruntime.so"));
        }
        #[cfg(windows)]
        out.push(exe.with_file_name("onnxruntime.dll"));
    }
    out
}

#[cfg(test)]
mod tests {
    #[test]
    #[cfg(any(windows, target_os = "macos"))]
    fn repeated_model_loads_share_the_environment() {
        let _first = super::environment().unwrap();
        let _second = super::environment().unwrap();
    }

    #[test]
    #[cfg(not(windows))]
    fn the_bundle_folder_is_looked_in_after_the_override() {
        let c = super::candidates();
        let names: Vec<String> = c.iter().map(|p| p.to_string_lossy().replace('\\', "/")).collect();
        let over = std::env::var_os("ORT_DYLIB_PATH").filter(|p| !p.is_empty());
        if let Some(p) = &over {
            assert_eq!(c[0], std::path::PathBuf::from(p), "the override comes first");
        }
        // the override can be any path, even one that looks like the other
        // two (src-tauri/lib/libonnxruntime.so), so they are looked for after it
        let rest = &names[usize::from(over.is_some())..];
        let bundle = rest.iter().position(|p| p.ends_with("/../lib/magpie/libonnxruntime.so")).expect("bundle folder");
        let beside = rest.iter().position(|p| p.ends_with("/libonnxruntime.so") && !p.contains("/lib/magpie/")).expect("beside the binary");
        assert_eq!((bundle, beside), (0, 1), "the bundle folder, then the binary's own: {rest:?}");
    }

    #[test]
    #[cfg(windows)]
    fn windows_runtime_is_resolved_beside_the_executable() {
        let candidates = super::candidates();
        assert_eq!(
            candidates.last(),
            Some(&std::env::current_exe().unwrap().with_file_name("onnxruntime.dll"))
        );
    }
}
