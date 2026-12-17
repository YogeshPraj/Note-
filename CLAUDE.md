# Project: Note++ (Rust, GPUI development)

This branch is a clean GPUI/Rust development line. There is no legacy editor engine, shell or fallback.
`main` remains unchanged until feature parity and native acceptance pass. Do not merge or release without approval.

Read `docs/architecture.md` and `docs/ux.md` before non-trivial changes.
Decisions are in `docs/decisions.md`; acceptance status is in `docs/audit.md`.

## Layout and architecture

- `crates/core`: portable commands/settings/encoding/search/transforms/services, root workspace.
- `gpui`: the only application, a separate workspace using GPUI Kit and the extracted Rust text model.
- `assets`, `whiteboard`: retained web engines, independently buildable for subsequent ports.
- Direction: core <- GPUI app. Core imports no UI toolkit.
- Every action is a core registry command; use its label and effective `KeyMap` shortcuts.
- All live text mutations use the extracted authoritative model and must be undoable.
- Extend kit components rather than duplicating them. Use GPUI Kit theme tokens, not hard-coded styles.
- Native services belong in `gpui/src/platform`; never recreate a removed editor host or fallback.

## Code rules

- One responsibility per module. Functions at most 60 lines; Rust files at most 400.
- No production `unwrap`, `expect`, `panic`, numeric casts outside adapters or broad silent error catches.
- Use typed core/app/IO errors, never new `Result<_, String>` APIs.
- Unsafe only in explicitly allowed FFI modules; core forbids it.
- Derive/implement Debug for public types; Result APIs document errors.
- Long IO runs off the UI thread with progress/cancel; cancellation cannot undo a committed write.
- Add focused tests for new portable/model behavior and data-loss edge cases.
- Keep the owner's approved 8 MiB file / 64 KiB UTF-8 line checkpoint limits until explicitly changed.

## Workflow

- More than two files: short plan and approval first. No new dependencies without asking.
- Preserve uncommitted work; do not revert or discard unrelated changes.
- Log small delegated decisions in `docs/decisions.md`.
- Before done, run `STRICT=1 bash scripts/check-all.sh` using Git Bash, not the WSL stub.
- The gate checks core and GPUI fmt/Clippy/tests/build, retained web regressions and architecture.
- Format both workspaces (`cargo fmt --all`); rustfmt max_width is 160.
- UI acceptance uses a separate virtual desktop and the isolated profile; never steal focus/mouse or use the real profile.
- Close what you open. A running app can lock its executable; ask before terminating any process and target a specific PID.
- Automated checks are not native visual/IME/DPI acceptance, feature parity or merge approval.

## Windows environment

Use the GNU Rust toolchain and MinGW GCC/binutils. On this machine:
`PATH=D:\toolchains\mingw64\bin;...`,
`CARGO_TARGET_X86_64_PC_WINDOWS_GNU_LINKER=D:\toolchains\mingw64\bin\gcc.exe`.
The editor engine needs no vendor C++ build or wx-specific toolchain setup.
