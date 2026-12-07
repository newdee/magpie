//! macOS only: link clang's runtime library for `___isPlatformVersionAtLeast`.
//!
//! The CoreML code in `ort`'s prebuilt ONNX Runtime calls it for its
//! `@available` checks. Rust's std defines it, but LTO (our release profile)
//! drops that definition when only native code refers to it
//! (rust-lang/rust#164915), and since 2.0.0-rc.14 `ort` no longer links
//! clang's runtime itself (pykeio/ort#681), so release builds failed to link.
//! This is what ort-sys rc.13 did. Remove it once either issue is fixed.

use std::process::Command;

fn main() {
    println!("cargo:rerun-if-changed=build.rs");
    println!("cargo:rerun-if-env-changed=CC");
    println!("cargo:rerun-if-env-changed=DEVELOPER_DIR");
    if std::env::var("CARGO_CFG_TARGET_OS").as_deref() != Ok("macos") {
        return;
    }
    match clang_runtime_dir() {
        Ok(dir) => {
            println!("cargo:rustc-link-search=native={dir}");
            println!("cargo:rustc-link-lib=static=clang_rt.osx");
        }
        // only LTO builds need it, so a debug build still goes on
        Err(e) => println!("cargo:warning=clang runtime not linked, LTO builds will not link: {e}"),
    }
}

/// `<clang resource dir>/lib/darwin`, where `libclang_rt.osx.a` lives.
fn clang_runtime_dir() -> Result<String, String> {
    let cc = std::env::var("CC").unwrap_or_else(|_| "clang".to_string());
    let out = Command::new(&cc)
        .arg("--print-search-dirs")
        .output()
        .map_err(|e| format!("run `{cc} --print-search-dirs`: {e}"))?;
    if !out.status.success() {
        return Err(format!("`{cc} --print-search-dirs` exited with {}", out.status));
    }
    let stdout = String::from_utf8_lossy(&out.stdout);
    let bases = stdout
        .lines()
        .find_map(|l| l.strip_prefix("libraries: ="))
        .ok_or_else(|| format!("no `libraries: =` line in `{cc} --print-search-dirs`"))?;
    // usually one path, but the line is a search list
    bases
        .split(':')
        .map(|base| format!("{base}/lib/darwin"))
        .find(|dir| std::path::Path::new(dir).join("libclang_rt.osx.a").is_file())
        .ok_or_else(|| format!("libclang_rt.osx.a not under lib/darwin of {bases}"))
}
