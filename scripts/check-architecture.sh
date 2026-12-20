#!/usr/bin/env bash
# Fails if a layer depends on something it must not.
#   notepp-ui-contract            : std-only; no editor, backend or GUI dependencies
#   notepp-core (root workspace)  : no UI toolkit, no ui-kit, no app
#   ui-kit      (wx workspace)    : no notepp-core, no app
#   notepp-ui-gpui                : contracts, GPUI Kit and native window APIs; no core, wx kit or shipping app
#   notepp-gpui                   : core and GPUI adapter; no wx toolkit or shipping app
# Run from anywhere; needs the Rust toolchain on PATH (see wx/README.md for the wx build environment).
set -euo pipefail
cd "$(dirname "$0")/.."

UI_PATTERN='wxdragon|wxdragon-sys|gpui|gpui-kit|gpui-fast|gpui-component|gpui-base|egui|eframe|iced|slint|gtk|winit|wgpu|tauri|dioxus'
fail=0

deps() { cargo tree "$@" -e "${EDGES:-normal}" --prefix none 2>/dev/null | awk '{print $1}' | sort -u; }

contract_deps=$(EDGES=normal,build,dev deps -p notepp-ui-contract)
if [ "$contract_deps" != "notepp-ui-contract" ]; then
  echo "ARCH VIOLATION: ui-contract must remain std-only (no GUI, editor or backend dependencies)" >&2; fail=1
fi

if grep -rEn '(wxdragon|wxdragon_sys|gpui|notepp_core|notepp_wx|ui_kit)::|include!\s*\(' crates/ui-contract/src --include='*.rs' >/dev/null; then
  echo "ARCH VIOLATION: ui-contract source refers to a toolkit, editor, backend or external source include" >&2; fail=1
fi

core_deps=$(deps -p notepp-core)
if grep -Eq "^($UI_PATTERN)$" <<<"$core_deps"; then
  echo "ARCH VIOLATION: notepp-core depends on a UI framework" >&2; fail=1
fi
for forbidden in ui-kit notepp-wx notepp-ui-gpui; do
  if grep -Eq "^$forbidden$" <<<"$core_deps"; then
    echo "ARCH VIOLATION: notepp-core depends on $forbidden" >&2; fail=1
  fi
done
app_deps=$(cd ui-gpui && EDGES=normal,build,dev deps -p notepp-gpui)
for forbidden in ui-kit notepp-wx wxdragon wxdragon-sys; do
  if grep -Eq "^$forbidden$" <<<"$app_deps"; then
    echo "ARCH VIOLATION: notepp-gpui depends on $forbidden" >&2; fail=1
  fi
done

gpui_deps=$(cd ui-gpui && EDGES=normal,build,dev deps -p notepp-ui-gpui)
for forbidden in notepp-core ui-kit notepp-wx wxdragon wxdragon-sys; do
  if grep -Eq "^$forbidden$" <<<"$gpui_deps"; then
    echo "ARCH VIOLATION: notepp-ui-gpui depends on $forbidden" >&2; fail=1
  fi
done
if grep -rEn '(^|[^[:alnum:]_])(notepp_core|notepp_wx|ui_kit|wxdragon)::' ui-gpui/src --include='*.rs' >/dev/null; then
  echo "ARCH VIOLATION: GPUI adapter source refers to the core, wx kit or shipping app" >&2; fail=1
fi

kit_deps=$(cd wx && deps -p ui-kit)
for forbidden in notepp-core notepp-wx notepp-ui-gpui; do
  if grep -Eq "^$forbidden$" <<<"$kit_deps"; then
    echo "ARCH VIOLATION: ui-kit depends on $forbidden" >&2; fail=1
  fi
done

# Source-level guard: the kit must not name the application or the core even if a manifest is edited later.
if grep -rEn 'notepp_core|crate::(app|dispatch|handlers)' wx/crates/ui-kit/src >/dev/null 2>&1; then
  echo "ARCH VIOLATION: ui-kit source refers to notepp_core or the app" >&2; fail=1
fi

# Native message boxes and pickers are built only by ui_kit::ask, so how the program asks is decided in one place.
if grep -rEn '(Message|File|Dir|SingleChoice|MultiChoice|Colour|Font|TextEntry)Dialog::builder' wx/crates --include='*.rs' | grep -Ev 'components/ask(\.rs|/)' >/dev/null; then
  echo "ARCH VIOLATION: a native dialog is built outside ui_kit::ask" >&2; fail=1
fi

# Files stay at most 400 lines (CLAUDE.md, Code rules): split by responsibility instead.
long=$(find crates wx/crates ui-gpui/src ui-gpui/tests ui-gpui/examples ui-gpui/app/src -name '*.rs' -not -path '*/target/*' -exec wc -l {} + | awk '$2 != "total" && $1 > 400 {print "  " $2 " (" $1 ")"}')
if [ -n "$long" ]; then
  echo "ARCH VIOLATION: files over 400 lines:" >&2; echo "$long" >&2; fail=1
fi

[ "$fail" -eq 0 ] && echo "architecture OK"
exit $fail
