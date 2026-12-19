#!/usr/bin/env bash
set -euo pipefail
repo=$(cd "$(dirname "$0")/../.." && pwd)
publisher="$repo/scripts/publish-release.sh"
# The publisher reads windows/ directly. ID downloads nest files by default.
awk '
  /artifact-ids:/ { by_id = 1; flat = 0 }
  by_id && /merge-multiple: true/ { flat = 1 }
  by_id && /path: windows[[:space:]]*$/ { found = flat; by_id = 0 }
  END { exit !found }
' "$repo/.github/workflows/release.yml" || {
  echo "Windows release assets must extract directly into windows/" >&2
  exit 1
}
sandbox=$(mktemp -d)
trap 'rm -rf -- "$sandbox"' EXIT
export GH_CALLS="$sandbox/calls"
mkdir "$sandbox/bin" "$sandbox/assets"
PATH="$sandbox/bin:$PATH"
export PATH
export GITHUB_REPOSITORY=owner/repo GITHUB_SERVER_URL=https://github.com GITHUB_RUN_ID=123
export BUILD_SHA=0123456789012345678901234567890123456789
export OTHER_SHA=abcdefabcdefabcdefabcdefabcdefabcdefabcd
export MODE ALL_PLATFORMS=false
version=0.6.19
tag=v$version
setup=magpie-plus_${version}_x64-setup.exe
zip=magpie-plus_${version}_x64-portable.zip
cd "$sandbox/assets"
printf 'installer' > "$setup"
printf 'portable' > "$zip"
sha256sum --text -- "$setup" "$zip" > SHA256SUMS.txt
cp SHA256SUMS.txt "$sandbox/good"

cat > "$sandbox/bin/gh" <<'STUB'
#!/usr/bin/env bash
set -euo pipefail
case "$*" in
  'api repos/owner/repo/git/matching-refs/tags/v0.6.19 '*)
    if [[ "$MODE" != missing-tag ]]; then echo refs/tags/v0.6.19; fi ;;
  "api --method POST repos/owner/repo/git/refs -f ref=refs/tags/v0.6.19 -f sha=$BUILD_SHA")
    [[ "$MODE" == missing-tag ]]
    touch "$GH_CALLS.tag" ;;
  'api repos/owner/repo/git/ref/tags/v0.6.19 '*)
    case "$MODE" in
      annotated) printf 'tag %s\n' "$OTHER_SHA" ;;
      moved) printf 'commit %s\n' "$OTHER_SHA" ;;
      lookup-error) exit 1 ;;
      *) printf 'commit %s\n' "$BUILD_SHA" ;;
    esac ;;
  "api repos/owner/repo/git/tags/$OTHER_SHA "*)
    printf 'commit %s\n' "$BUILD_SHA" ;;
  'api --paginate repos/owner/repo/releases?per_page=100 '*)
    if [[ "$MODE" == existing ]]; then printf 'v0.6.19\n'; fi
    if [[ "$MODE" == list-error ]]; then exit 1; fi
    ;;
  'release create '*) printf '%s\n' "$@" >> "$GH_CALLS" ;;
  *) exit 98 ;;
esac
STUB
chmod +x "$sandbox/bin/gh"

publish() {
  bash "$publisher" "$PWD" "$version" "$BUILD_SHA" "$tag"
}

reject() {
  : > "$GH_CALLS"
  if publish > "$sandbox/result" 2>&1; then
    printf 'Expected rejection: %s\n' "$1" >&2
    exit 1
  fi
  grep -F -- "$2" "$sandbox/result" > /dev/null
  [[ ! -s "$GH_CALLS" ]]
}

for MODE in lightweight annotated missing-tag; do
  : > "$GH_CALLS"
  publish
  grep -Fx -- "$tag" "$GH_CALLS"
  grep -Fx -- "magpie-plus $tag" "$GH_CALLS"
  if grep -Fx -- --draft "$GH_CALLS"; then exit 1; fi
  if grep -F -- .dmg "$GH_CALLS"; then exit 1; fi
  grep -Fx -- "$PWD/$setup" "$GH_CALLS"
  grep -Fx -- "$PWD/$zip" "$GH_CALLS"
  grep -Fx -- "$PWD/SHA256SUMS.txt" "$GH_CALLS"
  grep -F -- "$BUILD_SHA" "$GH_CALLS"
  grep -F -- '/actions/runs/123' "$GH_CALLS"
done

[[ -f "$GH_CALLS.tag" ]]
MODE=moved; reject moved 'tag does not point to build'
MODE=lookup-error; reject lookup-error 'could not resolve tag'
MODE=existing; reject existing 'release already exists'
MODE=list-error; reject list-error 'could not list releases'
MODE=lightweight
mv "$setup" "$sandbox/missing"
reject missing 'expected exactly three assets'
mv "$sandbox/missing" "$setup"
touch extra
reject extra 'expected exactly three assets'
rm -- extra
head -n1 "$sandbox/good" > SHA256SUMS.txt
cat SHA256SUMS.txt > "$sandbox/duplicate"
cat "$sandbox/duplicate" >> SHA256SUMS.txt
reject duplicate 'duplicate manifest entry'
sed '1s/^./z/' "$sandbox/good" > SHA256SUMS.txt
reject invalid 'invalid manifest entry'
sed '1s/  /  ..\//' "$sandbox/good" > SHA256SUMS.txt
reject path 'unexpected manifest path'
cp "$sandbox/good" SHA256SUMS.txt
printf 'changed' >> "$setup"
reject checksum 'checksum verification failed'
cp "$sandbox/good" SHA256SUMS.txt
printf 'installer' > "$setup"
cd "$sandbox"
mkdir linux macos
export ALL_PLATFORMS=true
assets="$sandbox/assets"
: > "$GH_CALLS"
if bash "$publisher" "$assets" "$version" "$BUILD_SHA" "$tag"; then exit 1; fi
[[ ! -s "$GH_CALLS" ]]
for f in macos/magpie-plus-macos-arm64.dmg linux/magpie-plus-linux-x64.{deb,rpm,AppImage}; do
  printf 'bundle' > "$f"
done
bash "$publisher" "$assets" "$version" "$BUILD_SHA" "$tag"
for f in macos/* linux/*; do
  grep -Fx -- "$f" "$GH_CALLS"
  grep -F -- "  ${f##*/}" "$assets/SHA256SUMS.txt"
done
printf 'release fixture tests passed\n'
