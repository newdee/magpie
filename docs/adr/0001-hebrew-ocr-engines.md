# Magpie Plus OCR and Windows builds

Magpie Plus targets Windows 11 x64 with Tauri/WebView2, system Tesseract and ONNX Runtime. Windows ARM64 is optional when justified. The fork CI builds a Windows portable artifact. Running Release manually from main publishes the installer and ZIP, optionally alongside macOS and Linux bundles. The fork has no updater plugin, feed or artifact generation. Upstream downloads and build assets retain their original locations.

System Tesseract uses an executable selected locally or discovered in PATH or Program Files. Both `heb` and `eng` must be available. Magpie sends PNG over stdin and preserves the logical text order. The executable path is intentionally excluded from settings import.

Rivok loads the pinned word detector, INT8 recognizer and dictionary from `models/manual-ocr-rivok`. The expected SHA-256 hashes and upstream revision are in `core/src/ocr.rs`. The app validates local files before loading. Rivok orders recognized words by line, column and direction. Stock engine model folders remain distinct.

OCR work uses bounded database batches and persists attempts after each row. An unsuccessful or empty extraction leaves existing OCR content intact. Selecting another engine schedules eligible files and shots again. Hebrew keyword migration rebuilds the FTS index transactionally, retaining original text. Restore an isolated pre-migration database snapshot to downgrade the schema.

## Windows build

Run from the fork root with pnpm 11 and the MSVC Rust toolchain. Prepare the signed runtime with the staging script described below. Set `ORT_DYLIB_PATH` for development binaries that have no adjacent runtime DLL.

```powershell
./scripts/stage-windows-runtime.ps1
$env:ORT_DYLIB_PATH = (Resolve-Path src-tauri/lib/windows-x64/onnxruntime.dll).Path
pnpm install --frozen-lockfile
pnpm build
cargo test --locked --workspace --features dynamic-ort
pnpm tauri build --debug --no-bundle --config src-tauri/tauri.hebrew-local.conf.json --features dynamic-ort -- --locked
```

The override names the validation build Magpie Plus (Local) and keeps its existing identifier `com.dfine.magpie.hebrew-local` and dev-server origin. A standard fork build uses `io.github.daniel-os01.magpie-plus` to stay separate from installed upstream Magpie. Tauri uses identifier-specific data, log and WebView paths. Browser import, autostart registration, and semantic model initialization are disabled in the local profile. Clipboard history is off on first launch. Choose a synthetic-only folder and keep clipboard capture off during validation.

Before launching the built binary, set `MAGPIE_REQUIRE_HEBREW_LOCAL=1` in the same process environment. The executable will exit before plugin registration if the build identifier differs. Verify that the startup log reports the isolated data directory before indexing fixtures. Copy the three verified Rivok assets into its `models/manual-ocr-rivok` directory, preserving the upstream relative paths. Tesseract requires no model copy. Select the OCR engine and enable scanned PDFs in Settings.

Run workspace tests before the final Tauri build. Cargo can replace `target/debug/magpie.exe` with a binary built from the default Tauri configuration. The local validation artifact has a separate filename and uses the same local ONNX Runtime DLL.

```powershell
$env:MAGPIE_REQUIRE_HEBREW_LOCAL = '1'
& './target/debug/magpie.exe' --source local --query בית
```

## Windows x64 distribution with dynamic ONNX Runtime

Use [Microsoft.ML.OnnxRuntime 1.31.0](https://www.nuget.org/packages/Microsoft.ML.OnnxRuntime/1.31.0). The CPU build uses the Windows x64 `runtimes/win-x64/native/onnxruntime.dll`. With the lockfile and `dynamic-ort`, `ort 2.0.0-rc.15` selects API 31. The CPU validation uses the main DLL and the Windows and Visual C++ libraries listed in its PE imports. The package also supplies a provider helper DLL for shared execution providers.

Before extracting anything, run `dotnet nuget verify --all --verbosity detailed <package.nupkg>` and verify the Microsoft Corporation author signature and NuGet.org repository countersignature. The NuGet package SHA-512 is `27b6ab4e7fbb9eb59d67e3c5d9297d68d5b5fc16b90c2b75cb0677af99772caab38f7c3ca02ec297fb9a806dd7a758afb98258400312b9ec3479fffbe1fed70b`. The author certificate SHA-256 is `9a1b131bee0605433056a4ea3815478a8e177961a968c6c0027c1093d1feb630`. The x64 main DLL SHA-256 is `0c42dc4e278f0968fdf9ebf1b1e54a74c657a9942e70803e453c91993451cf4c`. Preserve the package's MIT license and third-party notices. Stop if signature verification or hash comparison fails.

The staging script downloads or accepts a cached NuGet package, checks the pinned package hash and Microsoft signature, and extracts the Windows x64 CPU DLL and notices into the ignored resource directory.

```powershell
./scripts/stage-windows-runtime.ps1
$stage = 'src-tauri/lib/windows-x64'
Remove-Item Env:ORT_DYLIB_PATH -ErrorAction SilentlyContinue
pnpm tauri build --bundles nsis --no-binary-patching --config src-tauri/tauri.windows-package.conf.json --features dynamic-ort -- --locked
```

For a portable ZIP, stage the release EXE and the same mapped files. Keep the DLL beside the EXE. The Windows dynamic loader uses that location when the optional developer override `ORT_DYLIB_PATH` is absent. Both distribution forms use the standard identifier `io.github.daniel-os01.magpie-plus`. The ZIP is portable as an executable layout. The app still stores its data in the identifier-specific Windows user profile. If you enable autostart, Windows keeps the executable path it registered before relocation.

```powershell
$targetDir = if ($env:CARGO_TARGET_DIR) { $env:CARGO_TARGET_DIR } else { 'target' }
$portable = Join-Path $targetDir 'portable'
New-Item -ItemType Directory -Path "$portable/licenses" | Out-Null
Copy-Item -LiteralPath "$targetDir/release/magpie.exe" -Destination $portable
Copy-Item -LiteralPath "$stage/onnxruntime.dll" -Destination $portable
Copy-Item -LiteralPath "$stage/Magpie-LICENSE.txt" -Destination "$portable/licenses/"
Copy-Item -LiteralPath "$stage/LICENSE" -Destination "$portable/licenses/ONNX-Runtime-LICENSE.txt"
Copy-Item -LiteralPath "$stage/ThirdPartyNotices.txt" -Destination "$portable/licenses/ONNX-Runtime-ThirdPartyNotices.txt"
Compress-Archive -Path "$portable/*" -DestinationPath (Join-Path $targetDir 'magpie-plus_0.6.12_x64-portable.zip')
```

Include a portable README with the same prerequisites and profile behavior. Inspect both payloads with `7z l -slt <artifact>`. The Windows CI and manual Release workflow both use the same staging script and overlay.

Use Windows 11 x64, the Microsoft Visual C++ v14 x64 Redistributable, and Evergreen Microsoft Edge WebView2. The installer overlay uses the Evergreen bootstrapper when WebView2 is absent, which can require internet access. For Tesseract OCR, install system Tesseract with `heb` and `eng`. Rivok OCR needs the three verified model files in the chosen profile. No model weights are part of the distribution.

### Guarded desktop validation

Set `$validationExe` to the relocated Hebrew Local executable and run without a debug endpoint for manual checks. The directory must contain the verified `onnxruntime.dll` extracted from the portable ZIP.

```powershell
$env:MAGPIE_REQUIRE_HEBREW_LOCAL = '1'
Remove-Item Env:ORT_DYLIB_PATH,Env:WEBVIEW2_ADDITIONAL_BROWSER_ARGUMENTS -ErrorAction SilentlyContinue
& $validationExe --source local --query magpie-package-acceptance-mixed
```

Check the title and the log's `Hebrew Local data directory` line before interacting. Confirm the indexed directory holds only synthetic files. In Local → Images, preview the mixed fixture with Right Arrow. Under Settings → General, exercise 32, 48, 64 and 96 px and both fit modes. In a Windows session already using the desired scale, verify the result at the window's actual DPI. In Settings → About, export to a synthetic scratch directory, reset result preferences, import that file, and restart to verify the three values. On a harmless synthetic PNG, confirm Click and Enter open it with the default viewer, then repeat with Show in folder and confirm Explorer selects it. Under each preference, open Ctrl+K and exercise the two explicit actions. Use a disposable Windows system for install and uninstall testing of standard setup.

### Synthetic semantic and video validation

The standard fork enables local multilingual E5 text search through Settings. The guarded Hebrew Local build leaves model initialization off by default. For a synthetic-only test profile with MCP disabled, set `MAGPIE_HEBREW_LOCAL_TEXT_SEMANTIC=1` in the launch environment and enable semantic search in Settings. This opt-in leaves SigLIP disabled. The text model is `intfloat/multilingual-e5-small` with 384-dimensional embeddings. The configured loader uses its existing cache or fetches the model and tokenizer files. It embeds queries locally.

```powershell
cargo run --locked -p magpie-core --features dynamic-ort --example verify_local_semantic -- <validation-directory>
cargo run --locked -p magpie-core --features dynamic-ort --example verify_video_index_input -- <validation-directory>
```

The semantic check requires the top cross-language result in each direction and an empty keyword-only result. The video check confirms filename search, the pending queue, FFmpeg shot detection, and poster generation. Video shot embedding additionally requires the image model and video indexing in the standard fork. A `.trickplay` sidecar is an ordinary directory. Its JPEGs are images and any supported MP4s are separate video files. Index the intended media folder, or place a copy of the intended video in a dedicated indexed folder to keep adjacent files out of the index.
