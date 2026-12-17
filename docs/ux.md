# UX — GPUI development

## Principles

- Keyboard first; command labels and shortcuts come from the portable registry and effective key map.
- Use GPUI Kit controls and theme tokens; native services do not own editor text.
- Keep one authoritative Rust model with undoable edits and explicit read-only protection.
- Long IO runs off the UI thread with progress/cancel. Report errors, never success-shaped fallbacks.
- Confirm unsaved New/Open/Exit. Do not claim recovery until it is implemented and tested.
- Test native UI on a separate virtual desktop, using the isolated profile, without stealing focus or mouse.

## Current checkpoint

Run `notepp-gpui [text-file]`: the Rust editor is the default and only editor.
The toolbar and configured core shortcuts support New/Open/Save/Save As, Undo/Redo, Select All, clipboard text,
read-only, Cancel transfer and Exit. Navigation currently uses Unicode scalar boundaries, not full grapheme clusters.
Mouse selection, scrolling and OS composition are implemented; IME composition is one undo step.

Open/save supports one round-trippable plain-text file up to 8 MiB, with at most 64 KiB of UTF-8 per line.
Detected encoding and mixed line endings are preserved. Over-limit edits are refused before line mutation.
Changed on-disk destinations, unrepresentable characters and unimplemented rich/protected operations report errors.
Save As refuses another existing destination; choose an unused path.
Cancel cannot undo an already committed write. Unsaved destructive actions offer Save/Discard/Cancel.

## Not connected yet

Tabs, session/crash recovery, highlighting, search/replace UI, wrapping, multi-cursor and grapheme navigation.
Previews and PDF/DOCX/PNG exports, whiteboard/image tabs, tools, panels, docking and service/preferences UI.
Reusable portable logic and web engines are retained for these ports, not advertised as working app controls.
No legacy editor, shell, fallback mode, startup registration, installer or release update UI is available.

## Required native acceptance before main

- Visible glyphs, selection/caret and IME candidate placement at 100%-200% DPI.
- Keyboard navigation, clipboard failures, drag selection and vertical/horizontal scrolling.
- Save/open cancellation, external changes, read-only, undo/savepoint and unsaved-close behavior.
- Focus behavior with dialogs and switching applications; no focus theft or real-profile mutation.
- Real-world Unicode, mixed encodings/EOLs, long lines and file-limit/performance tests.
- Ported feature parity and repeatable evidence, not merely accessibility nodes or unit-test counts.

Native acceptance remains pending. Development checks never authorize merging or releasing.
