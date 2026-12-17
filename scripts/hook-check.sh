#!/usr/bin/env bash
set -euo pipefail
cd "$(dirname "$0")/.."
if [ -d /d/toolchains/mingw64/bin ]; then export PATH="/d/toolchains/mingw64/bin:$PATH"; fi
export CARGO_TARGET_X86_64_PC_WINDOWS_GNU_LINKER="${CARGO_TARGET_X86_64_PC_WINDOWS_GNU_LINKER:-D:/toolchains/mingw64/bin/gcc.exe}"
for ws in . gpui; do
  out=$(cd "$ws" && cargo check --workspace --quiet --message-format=short 2>&1) || { echo "$out" >&2; exit 2; }
done
