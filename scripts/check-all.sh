#!/usr/bin/env bash
# Everything a change must pass. STRICT=1 also denies first-party warnings in every workspace.
set -uo pipefail
cd "$(dirname "$0")/.."

# The wx workspace needs the GNU toolchain; fall back to this machine's locations when they are not already set.
if [ -d /d/toolchains/mingw64/bin ]; then export PATH="/d/toolchains/mingw64/bin:$PATH"; fi
export CARGO_TARGET_X86_64_PC_WINDOWS_GNU_LINKER="${CARGO_TARGET_X86_64_PC_WINDOWS_GNU_LINKER:-D:/toolchains/mingw64/bin/gcc.exe}"
export LIBCLANG_PATH="${LIBCLANG_PATH:-C:/Program Files/LLVM/bin}"

deny=""
if [ "${STRICT:-0}" = "1" ]; then deny="-- -D warnings"; fi
fail=0
step() { echo "== $*"; }

for ws in . wx ui-gpui; do
  step "fmt ($ws)";    (cd "$ws" && cargo fmt --all -- --check) || fail=1
  step "clippy ($ws)"; (cd "$ws" && cargo clippy --all-targets $deny) || fail=1
  step "test ($ws)";   (cd "$ws" && cargo test) || fail=1
done
step "GPUI catalog"; (cd ui-gpui && cargo test --locked --example gallery) || fail=1
step "GPUI application"; (cd ui-gpui && cargo build --locked -p notepp-gpui) || fail=1
step "whiteboard"; (cd whiteboard && node --test tree/model.test.js agent/shapes.test.js) || fail=1
step "picture"; node --test assets/imageagent.test.js assets/imageeditor.test.cjs || fail=1
step "preview export"; node --test assets/preview-export.test.cjs || fail=1
step "architecture"; bash scripts/check-architecture.sh || fail=1

[ "$fail" -eq 0 ] && echo "ALL CHECKS PASSED" || echo "SOME CHECKS FAILED"
exit $fail
