# Note++ — GPUI development branch

This branch is a **clean, non-shipping development line** for a Rust editor drawn directly with GPUI.
It has no Scintilla/Lexilla engine, wxWidgets shell, legacy fallback or release installer.
The existing `main` branch is unchanged. Do not merge or release this branch until feature parity and native acceptance pass.

## Current checkpoint

- One authoritative RSCode-derived Rust text model with directional selections, delta undo/redo and savepoints.
- Custom GPUI viewport, mouse selection, wheel scrolling and a UTF-16 OS input/IME bridge.
- New/Open/Save/Save As, checked clipboard copy/cut, paste, read-only mode and registered shortcuts.
- Worker-based, cancellable file IO; exact encoding/mixed-EOL round-trip and external-change protection.
- Unsaved New/Open/Exit confirmation: Save/Discard/Cancel.
- Owner-approved limits: **8 MiB per file**, **64 KiB of UTF-8 per line**.

This is **not yet full editor parity**. Tabs/session recovery, highlighting, search, wrapping, multi-cursor,
grapheme navigation, previews/exports, whiteboard/image tabs, tools and service UI need porting and acceptance.
Their reusable portable logic and web assets are retained, not presented as connected features.
Unsupported operations fail explicitly; no alternate editor opens behind the scenes.

## Build and run (Windows)

Use the pinned Windows GNU Rust 1.100.0 toolchain and MinGW GCC/binutils.
Local checks and CI use the same compiler, meeting the application's minimum Rust version.
The application does not build a C++ editor engine.

```powershell
$env:PATH = 'D:\toolchains\mingw64\bin;' + $env:PATH
$env:CARGO_TARGET_X86_64_PC_WINDOWS_GNU_LINKER = 'D:\toolchains\mingw64\bin\gcc.exe'
cargo build --manifest-path .\gpui\Cargo.toml --locked
.\gpui\target\debug\notepp-gpui.exe
# Optional single file:
.\gpui\target\debug\notepp-gpui.exe .\README.md
```

The Rust editor is the default and only editor; **no `--rust-editor` flag is needed**.
The development profile is isolated under `gpui\target\shell-profile`; the real `%APPDATA%\notepp` profile is not used.
Linux/macOS native acceptance is not claimed.

## Validate

```powershell
$env:STRICT = '1'
$env:NOTEPP_TEST_BROWSER = 'C:\Program Files\Google\Chrome\Application\chrome.exe'
& 'C:\Program Files\Git\bin\bash.exe' .\scripts\check-all.sh
```

This checks core and GPUI formatting, strict Clippy, tests, executable build, retained web regressions and architecture.
CI runs the same development gate and has **no release/publish job**.
Native visual, focus, drag selection, scrolling, IME, DPI and data-loss acceptance must be recorded separately before merging.

To rebuild the retained web assets: `node scripts/setup-assets.js`. Their locked dependencies now live in
`whiteboard` and `assets/preview-export`, independently of any old desktop implementation.

## Layout

| Path | Responsibility |
|---|---|
| `crates/core` | Portable commands, settings, encoding, search/transforms and document services |
| `gpui` | GPUI application, extracted Rust model, viewport, input and native services |
| `assets`, `whiteboard` | Retained preview/image pages and whiteboard engine for subsequent ports |
| `scripts` | Asset setup and development-only validation |
| `docs` | Current architecture, UX, decisions and acceptance status |

Read [architecture](docs/architecture.md), [UX](docs/ux.md) and [acceptance status](docs/audit.md) before extending the branch.

## License

Project code is MIT unless otherwise noted. The extracted RSCode component retains its
[Apache-2.0 license](gpui/src/rust_editor/LICENSE.txt) and
[upstream MIT attribution/NOTICE](gpui/src/rust_editor/NOTICE.txt).
Keep these notices with any future distribution. No upstream branding or application workbench was imported.
Retained web assets have their own notices: Tabler Icons (MIT), highlight.js (BSD-3-Clause), KaTeX/Mermaid (MIT),
JSON Editor (Apache-2.0) and the whiteboard engine's upstream licenses.
