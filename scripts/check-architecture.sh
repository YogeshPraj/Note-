#!/usr/bin/env bash
# Core <- GPUI. The development branch has no legacy native editor or shell.
set -euo pipefail
cd "$(dirname "$0")/.."
fail=0
core_deps=$(cargo tree -p notepp-core -e normal --prefix none | awk '{print $1}' | sort -u)
if grep -Eq '^(gpui(-[[:alnum:]_-]+)?|wxdragon(-sys)?|ui-kit|notepp-gpui|egui|iced|slint|gtk|winit|wgpu|tauri|dioxus)$' <<<"$core_deps"; then
  echo "ARCH VIOLATION: portable core depends on a UI framework" >&2; fail=1
fi
app_deps=$(cd gpui && cargo tree -e normal --prefix none | awk '{print $1}' | sort -u)
if grep -Eiq '^(wxdragon(-sys)?|notepp-wx|ui-kit|scintilla|lexilla)$' <<<"$app_deps"; then
  echo "ARCH VIOLATION: legacy native stack in GPUI dependencies" >&2; fail=1
fi
for path in wx scintilla lexilla vendor/wxdragon-sys old-src rust-port rust-port-iced wx-spike features spike gpui/patches gpui/build_scintilla.rs; do
  if [ -e "$path" ]; then echo "ARCH VIOLATION: removed legacy path $path exists" >&2; fail=1; fi
done
if grep -rEin 'scintilla|lexilla|wxdragon|wxwidgets|NOTEPP_SCINTILLA_DLL' gpui/src gpui/build.rs gpui/Cargo.toml --include='*.rs' --include='*.toml'; then
  echo "ARCH VIOLATION: legacy editor/runtime wiring in GPUI source" >&2; fail=1
fi
long=$(find crates gpui/src -name '*.rs' -not -path '*/target/*' -exec wc -l {} + | awk '$2 != "total" && $1 > 400 {print "  " $2 " (" $1 ")"}')
if [ -n "$long" ]; then echo "ARCH VIOLATION: files over 400 lines:" >&2; echo "$long" >&2; fail=1; fi
[ "$fail" -eq 0 ] && echo "architecture OK"
exit $fail
