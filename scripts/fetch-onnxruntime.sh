#!/usr/bin/env bash
# Linux only: put Microsoft's ONNX Runtime build at src-tauri/lib/libonnxruntime.so,
# which the Linux bundles ship and magpie loads at run time (core/src/onnx.rs).
# Microsoft's build needs glibc 2.27, so the app runs on Ubuntu 22.04; the
# build `ort` links statically elsewhere needs glibc 2.38.
# Keep ORT_VERSION at or above the API level `ort` is built for (api-27 today)
# and in step with the version `ort` links on Windows and macOS (1.28.0 for
# ort-sys 2.0.0-rc.13).
#
# The library comes out of Microsoft's onnxruntime wheel on PyPI: the GitHub
# release assets went away when microsoft/onnxruntime was made private
# (2026-11-17). The wheel ships the same standalone libonnxruntime.so.<version>
# (SONAME libonnxruntime.so.1, exports OrtGetApiBase) beside its Python
# bindings; any CPython tag of the wheel carries it, cp312 is pinned here.
set -euo pipefail

ORT_VERSION=1.28.0
WHEEL_URL=https://files.pythonhosted.org/packages/95/df/5486ab03e9be288d5268867054c8b04bebcf95bfd12e801c05cc67703dab/onnxruntime-1.28.0-cp312-cp312-manylinux_2_27_x86_64.manylinux_2_28_x86_64.whl
WHEEL_SHA256=0a83bdb70d143cede762b677789bf2a7acca54b3fb82565601d5c30695aa933c

root="$(cd "$(dirname "$0")/.." && pwd)"
dest="$root/src-tauri/lib/libonnxruntime.so"
if [ -f "$dest" ] && [ "$(cat "$dest.version" 2>/dev/null)" = "$ORT_VERSION" ]; then
  echo "onnxruntime $ORT_VERSION already at $dest"
  exit 0
fi

work="$(mktemp -d)"
trap 'rm -rf "$work"' EXIT
curl -fsSL --retry 3 -o "$work/ort.whl" "$WHEEL_URL"
echo "$WHEEL_SHA256  $work/ort.whl" | sha256sum -c -
# a wheel is a zip; python3 reads it where unzip is not installed
python3 -I -c 'import shutil, sys, zipfile
with zipfile.ZipFile(sys.argv[1]) as whl, whl.open(sys.argv[2]) as src, open(sys.argv[3], "wb") as out:
    shutil.copyfileobj(src, out)' \
  "$work/ort.whl" "onnxruntime/capi/libonnxruntime.so.$ORT_VERSION" "$work/libonnxruntime.so"
mkdir -p "$(dirname "$dest")"
cp "$work/libonnxruntime.so" "$dest"
chmod 755 "$dest"
echo "$ORT_VERSION" > "$dest.version"
echo "onnxruntime $ORT_VERSION -> $dest"
