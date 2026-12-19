# Magpie Plus OCR and Windows builds

Magpie Plus targets Windows 11 x64 with Tauri/WebView2, system Tesseract and ONNX Runtime. Windows ARM64 is optional when justified. The fork CI builds a Windows portable artifact. Running Release manually from main publishes the installer and ZIP, optionally alongside macOS and Linux bundles. The fork has no updater plugin, feed or artifact generation. Upstream downloads and build assets retain their original locations.

System Tesseract uses an executable selected locally or discovered in PATH or Program Files. Both `heb` and `eng` must be available. Magpie sends PNG over stdin, preserves the logical text order and turns Windows line endings into plain newlines. The executable path is intentionally excluded from settings import.

Rivok loads the pinned word detector, INT8 recognizer and dictionary from `models/manual-ocr-rivok`. The expected SHA-256 hashes and upstream revision are in `core/src/ocr.rs`. The app validates local files before loading. Rivok orders recognized words by line, column and direction. Stock engine model folders remain distinct.

OCR work uses bounded database batches and persists attempts after each row. An unsuccessful or empty extraction leaves existing OCR content intact. Selecting another engine schedules eligible files and shots again. Changed files invalidate the previous OCR text and associated vectors. Hebrew keyword migration rebuilds the FTS index transactionally, retaining original text. Restore an isolated pre-migration database snapshot to downgrade the schema.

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

Before launching the built binary, set `MAGPIE_REQUIRE_HEBREW_LOCAL=1` in the same process environment. The executable exits with status 2 before plugin registration if the build identifier differs. Verify that the startup log reports the isolated data directory before indexing fixtures. Copy the three verified Rivok assets into its `models/manual-ocr-rivok` directory, preserving the upstream relative paths. Tesseract requires no model copy. Select the OCR engine and enable scanned PDFs in Settings.

Run workspace tests before the final Tauri build. Cargo can replace `target/debug/magpie.exe` with a binary built from the default Tauri configuration. The local validation artifact has a separate filename and uses the same local ONNX Runtime DLL.

```powershell
$targetDir = if ($env:CARGO_TARGET_DIR) { $env:CARGO_TARGET_DIR } else { 'target' }
$localExe = Join-Path $targetDir 'debug/magpie-plus-local.exe'
Copy-Item -LiteralPath (Join-Path $targetDir 'debug/magpie.exe') -Destination $localExe
$env:MAGPIE_REQUIRE_HEBREW_LOCAL = '1'
& $localExe --source local --query בית
```

## Windows x64 distribution with dynamic ONNX Runtime

Use [Microsoft.ML.OnnxRuntime 1.31.0](https://www.nuget.org/packages/Microsoft.ML.OnnxRuntime/1.31.0). The CPU build uses the Windows x64 `runtimes/win-x64/native/onnxruntime.dll`. With the lockfile and `dynamic-ort`, `ort 2.0.0-rc.15` selects API 31. The CPU validation uses the main DLL and the Windows and Visual C++ libraries listed in its PE imports. The package also supplies a provider helper DLL for shared execution providers.

Before extracting anything, run `dotnet nuget verify --all --verbosity detailed <package.nupkg>` and verify the Microsoft Corporation author signature and NuGet.org repository countersignature. The NuGet package SHA-512 is `27b6ab4e7fbb9eb59d67e3c5d9297d68d5b5fc16b90c2b75cb0677af99772caab38f7c3ca02ec297fb9a806dd7a758afb98258400312b9ec3479fffbe1fed70b`. The author certificate SHA-256 is `9a1b131bee0605433056a4ea3815478a8e177961a968c6c0027c1093d1feb630`. The x64 main DLL SHA-256 is `0c42dc4e278f0968fdf9ebf1b1e54a74c657a9942e70803e453c91993451cf4c`. Preserve the package's MIT license and third-party notices. Stop if signature verification or hash comparison fails.

Use the .NET 10 SDK for signature verification. The recipe was tested with SDK 10.0.115, as reported by `dotnet --info`. The staging script downloads or accepts a cached NuGet package, checks the pinned package hash and Microsoft signature, and extracts the Windows x64 CPU DLL and notices into the ignored resource directory.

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

The standard fork enables local multilingual E5 text search through Settings. The guarded Hebrew Local build leaves model initialization off by default. For a synthetic-only test profile with MCP disabled, set `MAGPIE_HEBREW_LOCAL_TEXT_SEMANTIC=1` or `MAGPIE_HEBREW_LOCAL_IMAGE_SEMANTIC=1` in the launch environment and enable the matching model under Models & integrations. Each opt-in covers one model. New profiles default to Multilingual E5 Base INT8 (`intfloat/multilingual-e5-base`, 768 dimensions). Profiles used before that default keep `intfloat/multilingual-e5-small` with 384 dimensions; see [Default text model](#default-text-model). The standard loader fetches a missing pinned snapshot, and E5 Small keeps its existing hf-hub cache. The guarded loader reads only the pinned cached snapshot. Queries are embedded locally.

```powershell
cargo run --locked -p magpie-core --features dynamic-ort --example verify_local_semantic -- <validation-directory>
cargo run --locked -p magpie-core --features dynamic-ort --example verify_video_index_input -- <validation-directory>
```

The semantic check uses the text model a new profile selects and requires the top cross-language result in each direction and an empty keyword-only result. The video check confirms filename search, the pending queue, FFmpeg shot detection, and poster generation. Video shot embedding additionally requires the image model and video indexing in the standard fork. A `.trickplay` sidecar is an ordinary directory. Its JPEGs are images and any supported MP4s are separate video files. Index the intended media folder, or place a copy of the intended video in a dedicated indexed folder to keep adjacent files out of the index.


## Separate text and image embedding controls

The text switch applies to E5, including OCR text that has already been extracted. The image switch applies to SigLIP, including image clips and video shots. Existing profiles inherit their previous shared setting until the first independent change. Settings snapshots now include both preferences. Older snapshots with only the shared value apply it to both models. Pause releases each model session independently and resets on restart. Keyword matching and cover thumbnails use their own index paths.

The guarded executable defaults to both models off. In an isolated synthetic profile, process-local `MAGPIE_HEBREW_LOCAL_TEXT_SEMANTIC=1` and `MAGPIE_HEBREW_LOCAL_IMAGE_SEMANTIC=1` allow their respective model sessions to initialize if enabled. By default the guarded loaders read only the pinned snapshots below. With `MAGPIE_HEBREW_LOCAL_MODEL_DOWNLOADS=1` they may also fetch a missing snapshot, but only from the catalog's repository at its pinned revision. Every weight is size- and SHA-256-checked before it is renamed into place. Scope the overrides to the validation process.

`core/src/models.rs` holds the catalog. Settings → General offers a selector only when a space has more than one choice; the selection lives in the `text_model` and `image_model` meta keys and travels with settings export. An unknown key falls back to the default, and import rejects one before applying anything. Selecting a model stops the running session, frees its memory and loads the new one. A missing snapshot reports download progress in the status line. Switching away during a download cancels it at the next read; the `.part` file stays and the next attempt resumes. A session that finishes loading after the selection changed is discarded.

Measurements below come from `core/examples/verify_model_catalog.rs` on an i7-12700K (AVX2, no AVX-512) with four threads in a debug build. It uses 16 synthetic Hebrew and English documents with distractors, 14 queries, and 12 drawn shapes queried in each language. Distractor runs add five synthetic Hebrew and English text screenshots.

| Model | Space and inputs | Evidence |
|---|---|---|
| [Multilingual E5 Small](https://huggingface.co/intfloat/multilingual-e5-small), MIT. Fast option and the choice of earlier profiles. | 384 dimensions, mean pooling, query/passage prefixes, L2 normalization. ONNX snapshot `614241f622f53c4eeff9890bdc4f31cfecc418b3`, 470,268,510 bytes. | Top-1 8/14, MRR 0.723. 792 MiB loaded, 2.7 s load, 8 ms per query. |
| [Multilingual E5 Base](https://huggingface.co/intfloat/multilingual-e5-base) INT8, MIT. Default. | 768 dimensions, same pooling and prefixes. `onnx/model_qint8_avx512_vnni.onnx` at `d128750597153bb5987e10b1c3493a34e5a4502a`, 278,686,411 bytes, tokenizer from `onnx/`. | Top-1 8/14, MRR 0.707. 632 MiB loaded, 2.5 s load, 14 ms per query. |
| [Multilingual E5 Large](https://huggingface.co/intfloat/multilingual-e5-large) INT8, MIT. Quality option. | 1,024 dimensions. `onnx/model_qint8_avx512_vnni.onnx` at `3d7cfbdacd47fdda877c5cd8a79fbcc4f2a574f3`, 561,845,741 bytes. | Top-1 11/14, MRR 0.893. 942 MiB loaded, 3.2 s load, 37 ms per query. |
| [SigLIP 2 Base patch16-224 ONNX](https://huggingface.co/onnx-community/siglip2-base-patch16-224-ONNX), INT8. Default and only image choice. | 768 dimensions, Gemma tokenizer padded to 64 tokens, 224 px preprocessing from the snapshot, pooled output, L2 normalization. Revision `ba1f3b0843f24bc5417d38e19c37b287d719b2f4`. | Hebrew 10/12, English 12/12. With distractors Hebrew 6/12 (MRR 0.614), English 12/12. 494 MiB loaded, 250–300 ms per image. |
| [SigLIP 2 Large patch16-256 ONNX](https://huggingface.co/onnx-community/siglip2-large-patch16-256-ONNX), INT8. Rejected. | 1,024 dimensions, 256 px. Revision `c03fb63ddd5fe363212cbd08110f92a35250db6a`. | Hebrew 10/12 alone but 2/12 with distractors (MRR 0.345). 977 MiB, about 1 s per image. |
| [SigLIP 2 So400m patch14-224 ONNX](https://huggingface.co/onnx-community/siglip2-so400m-patch14-224-ONNX), INT8. Rejected. | 1,152 dimensions. Revision `550df64f1b9c56b2d1d4b82447e64a5fe2d7312b`. | Hebrew 7/12 alone, 1/12 with distractors; English 10/12. 1.2 GB, 1.3 s per image. |

All three E5 tiers ranked every Hebrew-to-Hebrew query first; the misses are cross-language. The INT8 exports run on this AVX2 processor without AVX-512; older processors are untested. SigLIP's Hebrew text queries drift toward images that contain Hebrew writing, and the larger INT8 exports drift further, so only Base is offered. The rejected snapshots were deleted.

File text chunks and image vectors carry the producing model's namespace ID in their primary key. A one-time transactional rebuild labels existing rows with the model that produced them. Loaders and pending queues read only the selected namespace. Switching back to an earlier model reuses its stored vectors and queues nothing. Changed text clears every namespace for that file. A changed image or video clears its image vectors and shots. Repository, bookmark, history and clipboard text stay in the E5 Small space, and image clips and video shots in the SigLIP Base space: they are embedded and searched only while that model is selected. With E5 Base or Large, those text sources use keyword search only.

### Default text model

E5 Base INT8 is the text default because it needs the least memory at Small's accuracy: 632 MiB loaded against 792 MiB, and 1,365 MiB against 1,507–1,545 MiB on the desktop with both models on. Large INT8 is the quality option at 942 MiB and 37 ms per query; Small is the fast option at 8 ms. SigLIP 2 Base 224 INT8 stays the only image model.

Earlier builds recorded no `text_model` key and ran E5 Small. On its first open, a one-time migration writes `e5-small` into a profile with no key that was used before: it has any text or image vectors, an indexed folder or a GitHub token, or semantic search is stored as on. A profile with a stored choice keeps it. An unused profile and a new one get Base. The check is recorded on a new profile's first open, so later use never pins it. Nothing is re-embedded, and Small vectors are never loaded while Base is selected. Settings export writes the effective text and image keys, so a snapshot from a profile on its defaults still names them. Importing a snapshot without a key leaves the current choice in place. `sync::EMBED_MODEL_ID` and `embed::TEXT_EMBED_MODEL_ID` keep naming the Small space.

A new variant needs a distinct namespace ID covering graph, revision, tokenizer, preprocessing, pooling and dimension. Matching dimensions alone do not make vectors compatible. It also needs a revision-pinned snapshot with weight hashes, synthetic Hebrew positive and distractor acceptance, and measured memory.

When a query has both a text-vector list and an image-vector list, the two lists merge into one fusion input, interleaved by rank, with each similarity taken relative to its own list's top. E5 and SigLIP cosines live on different scales, so OCR text vectors would otherwise outrank visual matches. The Images scope puts the image list first.

### Synthetic validation profile

`src-tauri/tauri.hebrew-validation.conf.json` builds Magpie Plus (Validation) with identifier `com.dfine.magpie.hebrew-validation`. The binary exits with status 2 unless `MAGPIE_REQUIRE_HEBREW_VALIDATION=1` is set, and it refuses to run if the data directory name differs from the identifier. Like Hebrew Local, it never starts MCP, the clipboard watcher, GitHub sync, browser imports or autostart. Seed a new `stars.db` with only synthetic folders before the first launch.

Desktop results from that profile, indexing 35 synthetic files and then 41, follow. Memory is the process working set after six seconds of settling. Search latency includes the debugging bridge.

| State | Working set |
|---|---|
| Both off, or both paused | 155–157 MiB |
| Image on, text off | 605 MiB |
| Text on, image off | 1,078–1,080 MiB |
| Text on, image off, new profile on E5 Base, three files | 679 MiB |
| Both on, E5 Small | 1,507–1,545 MiB |
| Both on, E5 Base | 1,365 MiB |
| Both on, E5 Large | 1,634 MiB |
| Both on after restart | 1,327 MiB |

Selecting E5 Large embedded 21 chunks in about 4 s without touching file content, OCR state or thumbnails. Switching back to Small loaded in 2 s with nothing pending. Restart kept every count, and searches took 75–145 ms. The in-app E5 Base download was cancelled at 29 % by switching away, resumed at 34 % and passed its hash check. Keyword search with both models off still matched Hebrew prefixed forms and returned Rivok snippets with highlights. Tesseract read the Hebrew, mixed and two-column screenshots and the scanned PDF.

### PR #1 review disposition

The identifiers below are the suffixes of the discussion IDs under review 6105130550. They describe the local patch and leave the hosted review threads open.

| Discussion | Local disposition |
|---|---|
| 4733478087 | Reject a benchmark invocation with zero inputs before model initialization. |
| 4733478093 | Create verifier fixtures atomically under a unique directory, separate from the persistent model cache. |
| 4733478099 | Drop stale OCR on file replacement. Keep the thumbnail-only backfill case and failed re-OCR of unchanged files intact. |
| 4733478108 | When no single line has a gutter, find a band that no word crosses across consecutive lines, with at least two lines on each side. A line that crosses the band ends the block. The staggered three-row test fails without this fallback. The spanning-heading, centered-gap and ragged single-column controls pass. |
| 4733478112 | Hash the resolved Hebrew and English traineddata at initialization. Use the data directory named in the Tesseract 5 header, or else `TESSDATA_PREFIX`. Tesseract 4 prints no directory, so it falls back to fingerprinting the language list. Unit tests cover Windows and Linux 5.x headers, the 4.x header and asset replacement. |
| 4733478114 | Keep the existing layout rule. Aligned label/value rows and aligned prose columns share the same geometry. On a synthetic five-row Hebrew form, Tesseract's own page segmentation, the app's Tesseract split and Rivok all read every label, then every value. Every word stays searchable; only label-to-value adjacency in snippets is lost. A Rivok control test pins this order so any change is deliberate. |
| 4733478120 | Drain stderr concurrently and attach a one-line summary of its first 512 bytes, with control characters removed and path-like tokens replaced by `<path>`. OCR text arrives on stdout, so the summary carries no document content. |
| 4733478122 | Document the .NET SDK prerequisite and add a missing-dotnet diagnostic. |
| 4733478125 | Correct the Chinese README's model-versus-FFmpeg fallback descriptions. |
| 4733478131 | Verify a temporary sibling download before atomically replacing the default cache. A default cache that fails verification is kept until a verified download replaces it. An explicitly supplied package that fails verification is fatal. Offline checks covered the explicit corrupt package, a truncated cache with no network (exit 1, cache kept, no partial files) and a valid cache. |
| 4733478133 | Generation-check OCR publication after settings, executable-path and engine changes. Clear the displaced session when a replacement is requested. |
| 4733478139 | Decode scheduled PDF images one page at a time and stop at the UTF-8-safe character cap. Skip and log an undecodable page or a failed page OCR. The document fails, keeping its previous OCR, only when no scheduled page succeeded. A unit test covers mixed, all-failed, empty and capped pages. |
| 4733478143 | Check the live PDF switch before starting each queued document. An in-flight PDF may finish. |
| 4733478148 | Retry sharing and transient I/O errors with bounded delays. Exhausted transient attempts remain pending for a later pass. There is no durable retry budget across passes. |
| 4733478150 | Invalidate shots and image vectors on a changed file revision. Publish replacement shots in one transaction after checking the current indexed file. |
| 4733478155 | Validate known OCR IDs and boolean settings before transactional import. Runtime availability of a valid, newly selected OCR engine is checked when loading it. |
| 4733478160 | Exit with status 2 on a guarded launch of the wrong binary before profile access. |
| 4733478165 | Stop Enter from reaching global search handling while the Tesseract form submits. In the validation profile, a trusted Enter key event from the WebView debugger saved the path, restarted the engine and never reached the window handler. |
