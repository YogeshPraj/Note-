# Architecture — GPUI development

This branch is a clean Rust/GPUI development line. It does not contain a native legacy editor engine, wx shell,
vendor build, integration fallback or release installer. `main` remains unchanged until the new application is properly tested.

## Workspaces and direction

```
Cargo.toml              portable workspace: crates/core (notepp-core)
gpui/Cargo.toml          application workspace: notepp-gpui
whiteboard/             independently locked, retained web engine
assets/preview-export/  independently locked, retained preview capture dependency
```

Direction: **core <- GPUI app**. Core imports no UI toolkit. GPUI uses the existing GPUI Kit `gpui-fast` backend
and its theme tokens; no backend replacement or new external dependency was introduced for cleanup.
Core's portable legacy message/command abstractions remain as reusable compatibility logic during feature ports;
they are not an engine implementation, native runtime dependency or fallback.

## Authoritative editor model

`gpui/src/rust_editor/model` is the only live text model. It is extracted and modified from RSCode revision
`623e146de5002d5ba16e8b206a4f43382ddbd668`. Its Apache-2.0 license and upstream MIT attribution are retained in
`gpui/src/rust_editor/{LICENSE,NOTICE}.txt`; modified files identify their origin.
No upstream workbench, branding, extension host, grammar bundle or vendored GPUI backend is imported.

The model preserves mixed line endings, directional UTF-8 selections, versioned delta history, read-only state
and savepoints. Navigation is Unicode-scalar based; full grapheme navigation is not yet implemented.
Every live mutation passes through this model. There is no mirror buffer in an alternate engine.

## View and input

The custom GPUI canvas shapes viewport rows and maps expanded tabs back to source bytes.
Caret, selections, marked composition and hit testing use the same model. UTF-16 OS ranges are converted strictly:
invalid byte, surrogate or CRLF interior boundaries are errors. IME updates/commit form one undo transaction.
Core registry entries provide command labels and effective `KeyMap` shortcuts.
The supported checkpoint exposes only implemented commands; unimplemented operations report errors.

Native services are confined to `platform`: checked clipboard publication and isolated development-profile setup.
Common Controls v6 resources are linked into Windows executables and tests because GPUI imports native task dialogs.
No editor DLL/static-library loader or child editor window remains.

## Files and threading

Open/save run on workers with progress and cancellation. Open rejects protected/rich documents that are not yet
connected, lossy decoding, files over 8 MiB and lines over 64 KiB of UTF-8. Input checks line growth before mutation.
Save checks encoding representability, destination/source bytes and the same limits before atomic write.
Cancellation prevents adoption/closing but cannot undo a write already committed; the user is told explicitly.
New/Open/Exit use Save/Discard/Cancel for unsaved text. This checkpoint has no crash/session recovery.

The development profile is `gpui/target/shell-profile`, never the real `%APPDATA%/notepp` profile.
Native acceptance must use a separate virtual desktop and must not steal the user's focus or pointer.

## Retained services, not yet connected

Portable core retains encoding, registry/key maps, search/transforms, history/session and document services.
Shared preview/image assets and whiteboard sources remain independently buildable and tested.
They do not imply that previews, exports, drawing tabs, service UI or the old shell's feature set already work here.
Port these capabilities incrementally against the new authoritative model rather than resurrecting a removed host.

## Development gates

`STRICT=1 bash scripts/check-all.sh` validates both current workspaces, the GPUI executable, retained web regressions
and `scripts/check-architecture.sh`. Architecture checks reject removed legacy paths, runtime/build dependencies
and GPUI source wiring, keep core UI-free and enforce the 400-line Rust file limit.
CI is check-only: no packaging, tag-triggered publication, installer or update-install path.

Before merging to `main`, require feature-port regressions, native visual/focus/IME/DPI acceptance, data-loss tests,
performance evidence at approved limits and a deliberate release plan. Unit tests alone are not native acceptance.
