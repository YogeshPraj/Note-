#!/usr/bin/env bash
# Development gate: portable core, GPUI application and retained web engines. Never packages or publishes.
set -uo pipefail
cd "$(dirname "$0")/.."
if [ -d /d/toolchains/mingw64/bin ]; then export PATH="/d/toolchains/mingw64/bin:$PATH"; fi
export CARGO_TARGET_X86_64_PC_WINDOWS_GNU_LINKER="${CARGO_TARGET_X86_64_PC_WINDOWS_GNU_LINKER:-D:/toolchains/mingw64/bin/gcc.exe}"
deny=()
if [ "${STRICT:-0}" = "1" ]; then deny=(-- -D warnings); fi
fail=0
if [ "${CI:-}" = "true" ] && [ -z "${NOTEPP_TEST_BROWSER:-}" ]; then
  echo "CI must set NOTEPP_TEST_BROWSER; browser regressions may not be skipped."
  exit 1
fi
for ws in . gpui; do
  echo "== fmt ($ws)"; (cd "$ws" && cargo fmt --all -- --check) || fail=1
  echo "== clippy ($ws)"; (cd "$ws" && cargo clippy --all-targets "${deny[@]}") || fail=1
  echo "== test ($ws)"; (cd "$ws" && cargo test) || fail=1
done
echo "== GPUI executable"; (cd gpui && cargo build --locked) || fail=1
echo "== whiteboard"; (cd whiteboard && npm test) || fail=1
echo "== picture"; node --test assets/imageagent.test.js assets/imageeditor.test.cjs || fail=1
echo "== preview"; node --test assets/preview-export.test.cjs assets/preview-keys.test.cjs || fail=1
echo "== page bridges"; node --test gpui/src/image-bridge.test.cjs gpui/src/whiteboard-bridge.test.cjs || fail=1
echo "== architecture"; bash scripts/check-architecture.sh || fail=1
[ "$fail" -eq 0 ] && echo "ALL CHECKS PASSED" || echo "SOME CHECKS FAILED"
exit $fail
