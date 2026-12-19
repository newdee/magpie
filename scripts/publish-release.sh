#!/usr/bin/env bash
set -euo pipefail
export LC_ALL=C

fail() {
  printf '%s\n' "$*" >&2
  exit 1
}

[[ $# == 4 ]] || fail 'usage: publish-release.sh <artifact-dir> <version> <build-sha> <tag>'
assets=$1 version=$2 build_sha=$3 tag=$4
[[ "$version" =~ ^[0-9]+\.[0-9]+\.[0-9]+(-[0-9A-Za-z.-]+)?(\+[0-9A-Za-z.-]+)?$ ]] ||
  fail 'invalid build version'
[[ "$build_sha" =~ ^[0-9a-f]{40}$ && "$tag" == "v$version" ]] ||
  fail 'invalid build SHA or tag'

setup="magpie-plus_${version}_x64-setup.exe"
zip="magpie-plus_${version}_x64-portable.zip"
manifest=SHA256SUMS.txt
shopt -s dotglob nullglob
entries=("$assets"/*)
[[ ${#entries[@]} == 3 ]] || fail 'expected exactly three assets'
for name in "$setup" "$zip" "$manifest"; do
  [[ -f "$assets/$name" && ! -L "$assets/$name" ]] || fail "invalid asset: $name"
done

# Validate the complete manifest before allowing sha256sum to open any named file.
declare -A seen=()
while IFS= read -r line || [[ -n "$line" ]]; do
  [[ "$line" =~ ^[0-9a-fA-F]{64}\ \ (.+)$ ]] || fail 'invalid manifest entry'
  name=${BASH_REMATCH[1]}
  [[ "$name" == "$setup" || "$name" == "$zip" ]] || fail 'unexpected manifest path'
  [[ ! ${seen[$name]+present} ]] || fail 'duplicate manifest entry'
  seen[$name]=1
done < "$assets/$manifest"
[[ ${#seen[@]} == 2 ]] || fail 'expected two manifest entries'
(cd -- "$assets" && sha256sum --check --strict -- "$manifest") ||
  fail 'checksum verification failed'

uploads=("$assets/$setup" "$assets/$zip" "$assets/$manifest")
platforms="Windows x64"
if [[ ${ALL_PLATFORMS:-false} == true ]]; then
  platforms="Windows x64, macOS Apple Silicon and Linux x64"
  for file in macos/magpie-plus-macos-arm64.dmg linux/magpie-plus-linux-x64.{deb,rpm,AppImage}; do
    [[ -f "$file" && -s "$file" && ! -L "$file" ]] || fail "invalid asset: $file"
    uploads+=("$file")
    (cd "${file%/*}" && sha256sum --text -- "${file##*/}") >> "$assets/$manifest"
  done
fi

repo=${GITHUB_REPOSITORY:?}
releases=$(gh api --paginate "repos/$repo/releases?per_page=100" --jq '.[].tag_name') ||
  fail 'could not list releases'
if grep -Fxq -- "$tag" <<< "$releases"; then
  fail 'release already exists for tag'
fi

# Only create missing tags. Never move an existing tag, even on a retry.
refs=$(gh api "repos/$repo/git/matching-refs/tags/$tag" --jq '.[].ref') ||
  fail 'could not list tags'
if ! grep -Fxq -- "refs/tags/$tag" <<< "$refs"; then
  gh api --method POST "repos/$repo/git/refs" -f "ref=refs/tags/$tag" -f "sha=$build_sha" >/dev/null ||
    fail 'could not create release tag'
fi

# Peel annotated tags and verify the exact commit before publication.
object=$(gh api "repos/$repo/git/ref/tags/$tag" --jq '.object | "\(.type) \(.sha)"') ||
  fail 'could not resolve tag'
for ((depth=0; depth<16; depth++)); do
  [[ "$object" =~ ^(tag|commit)\ ([0-9a-f]{40})$ ]] || fail 'invalid tag target'
  kind=${BASH_REMATCH[1]} sha=${BASH_REMATCH[2]}
  if [[ "$kind" == commit ]]; then
    break
  fi
  object=$(gh api "repos/$repo/git/tags/$sha" --jq '.object | "\(.type) \(.sha)"') ||
    fail 'could not resolve annotated tag'
done
[[ "$kind" == commit && "$sha" == "$build_sha" ]] || fail 'tag does not point to build'

run_url="${GITHUB_SERVER_URL:?}/$repo/actions/runs/${GITHUB_RUN_ID:?}"
gh release create "$tag" --repo "$repo" --verify-tag \
  --title "magpie-plus $tag" \
  --notes "$platforms build of $tag at $build_sha. Build: $run_url. Verify downloads against SHA256SUMS.txt. The application is unsigned and Windows SmartScreen may warn." \
  "${uploads[@]}"
