#!/usr/bin/env bash
# Assemble the build-only GPUI package (dist/NotePP-GPUI) for Linux or macOS. It ships, signs, installs and uploads nothing.
#
#   scripts/package-gpui.sh --dry-run        verify every input, print the plan, write nothing
#   scripts/package-gpui.sh [--skip-build]   build notepp-gpui (release, --locked) unless skipped, then lay out the folder
#
# Layout: notepp-gpui, assets/ (web resources, distribution.json inventory, whiteboard/). Run `node scripts/setup-assets.js` first.
# Needs the GTK 3 / WebKitGTK development libraries on Linux; the package does not install them.
set -euo pipefail

dry=0 skip=0
for arg in "$@"; do
  case "$arg" in
    --dry-run) dry=1 ;;
    --skip-build) skip=1 ;;
    *) echo "unknown option: $arg" >&2; exit 2 ;;
  esac
done

root="$(cd "$(dirname "$0")/.." && pwd)"
assets="$root/assets"
out="${OUT_DIR:-$root/dist/NotePP-GPUI}"
exe="$root/ui-gpui/target/release/notepp-gpui"

# Keep in step with REQUIRED in ui-gpui/app/src/platform/distribution.rs.
required="preview.html preview-export.js mermaid.min.js jsoneditor.min.js jsoneditor.min.css json5.min.js highlight.min.js katex.min.js html2canvas.min.js jsoneditor-icons.svg imageeditor.html imageagent.js app.ico whiteboard/whiteboard.html whiteboard/whiteboard.bundle.js whiteboard/whiteboard.bundle.css"
locks="assets/preview-export/package-lock.json old-src/package-lock.json whiteboard/package.json"

fail() { echo "$1" >&2; exit 1; }

hash_of() {
  if command -v sha256sum >/dev/null 2>&1; then sha256sum "$1" | cut -d' ' -f1; else shasum -a 256 "$1" | cut -d' ' -f1; fi
}

verify_inputs() {
  for name in $required; do
    [ -s "$assets/$name" ] || fail "missing or empty input assets/$name - run: node scripts/setup-assets.js"
  done
  for lock in $locks; do
    [ -s "$root/$lock" ] || fail "missing or empty input $lock"
  done
  [ -n "$(find "$assets/whiteboard/excalidraw-fonts" -type f 2>/dev/null | head -n1)" ] || fail "missing whiteboard fonts - run: node scripts/setup-assets.js"
}

runtime_files() {
  (cd "$assets" && find . -maxdepth 1 -type f ! -name '*.test.js' ! -name '*.test.cjs' | sed 's|^\./||'
   cd "$assets" && find whiteboard -type f) | sort
}

write_marker() {
  local version="$1" first=1 rel
  {
    printf '{\n  "name": "notepp-gpui",\n  "version": "%s",\n  "executable": "notepp-gpui",\n  "executableSha256": "%s",\n  "inputs": {\n' "$version" "$(hash_of "$exe")"
    for lock in $locks; do
      [ $first -eq 1 ] || printf ',\n'; first=0
      printf '    "%s": "%s"' "$lock" "$(hash_of "$root/$lock")"
    done
    printf '\n  },\n  "files": {\n'
    first=1
    while IFS= read -r rel; do
      [ $first -eq 1 ] || printf ',\n'; first=0
      printf '    "%s": "%s"' "$rel" "$(hash_of "$out/assets/$rel")"
    done < <(runtime_files)
    printf '\n  }\n}\n'
  } > "$out/assets/distribution.json"
}

verify_inputs
[ ! -e "$out" ] || fail "output $out already exists; this script never deletes or replaces it. Remove it yourself or set OUT_DIR elsewhere."
version="$(sed -n 's/^version = "\(.*\)"/\1/p' "$root/ui-gpui/app/Cargo.toml" | head -n1)"
[ -n "$version" ] || fail "no version in ui-gpui/app/Cargo.toml"
count="$(runtime_files | wc -l | tr -d ' ')"
if [ $dry -eq 1 ]; then
  echo "Dry run passed: $count runtime assets verified for notepp-gpui $version; output would be $out"
  exit 0
fi

if [ $skip -eq 0 ]; then
  (cd "$root/ui-gpui" && cargo build -p notepp-gpui --bin notepp-gpui --release --locked)
fi
[ -x "$exe" ] || fail "missing $exe"

mkdir -p "$out/assets"
cp "$exe" "$out/notepp-gpui"
while IFS= read -r rel; do
  mkdir -p "$out/assets/$(dirname "$rel")"
  cp "$assets/$rel" "$out/assets/$rel"
done < <(runtime_files)
write_marker "$version"
echo "Package ready: $out ($count assets). Not installed, signed or published."
