# Development audit and acceptance

This is the GPUI-only development branch, not a release. Old architecture/audit history is preserved in Git and the
pre-cleanup backup; it is not evidence that the new editor has full parity.

## Automated gates

Run `STRICT=1 bash scripts/check-all.sh` before declaring a change complete.
It covers core and GPUI fmt/Clippy/tests, executable build, retained web regressions and architecture invariants.
Architecture rejects legacy engine/shell paths and GPUI runtime/build wiring. Core must remain UI-free.

Focused editor regressions cover UTF-8/UTF-16/CRLF boundaries, delta undo/savepoints, composition transactions,
read-only, encoding/mixed-EOL round-trip, external-change save rejection, cancellation and exact size limits.
Launch tests ensure the default editor needs no flag and obsolete host modes cannot be selected.
Retained web tests validate reusable engines only; they do not prove the corresponding app UI is ported.

## Pending — required before merging to main

- Native visual, focus, drag selection, scrolling, IME and mixed-DPI acceptance on a separate virtual desktop.
- Feature parity ports and regressions for tabs/recovery, highlighting/search, previews/exports, drawing tabs,
  tools/panels and service UI.
- Data-loss/clipboard-failure/IO-cancellation tests, performance evidence at approved limits and realistic documents.
- Review of the release/distribution plan and all retained license notices.

Do not mark the migration or release complete from a green automated gate alone.
