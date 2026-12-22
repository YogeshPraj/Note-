# Parked GPUI migration: fixes and remaining work

Recorded: 2026-12-17.

## Scope and branch status

This is the backlog of known unfinished GPUI migration work and review findings from this session.
It is **not an audit of bugs in the shipping application on main**. Features listed as missing below are
missing from the parked GPUI application; many already exist in the main application's native shell.

- Parked development branch: `gpui-interface`.
- Local checkpoint: `5e26c6f0cb603c44e3cd87f3d917c17dce3467c6`.
- Main baseline when parked: `044fd0c832070d230dc7107fb7740ff8e1481edf`.
- No push, merge or release was performed for the checkpoint.
- The GPUI branch intentionally removes the old shell and editor engines. Do not restore them as a fallback.
- Preserve the shipping architecture on main. This document does not authorize applying the GPUI cleanup to main.
- A verified source backup was retained outside the repository before legacy work was removed.

The GPUI checkpoint is a **single-document plain-text editor foundation**, not a complete application migration.
Retained portable logic, browser assets and passing engine tests do not mean their application UI is connected.

## 1. Confirmed shell gaps from review

The user reviewed the running GPUI editor and supplied a screenshot. These are confirmed omissions,
not inferred rendering bugs:

- [ ] Implement the application menu bar. It is currently absent.
- [ ] Replace the temporary row of basic buttons with a complete toolbar.
- [ ] Replace the bottom-left diagnostic text with a proper status bar.
- [ ] Show live line/column, selection length, encoding, line endings, language and zoom in the status bar,
      with appropriate registered actions for editable fields.
- [ ] Generate menu items, toolbar labels/tooltips, shortcuts and enabled state from the core registry and
      effective key map; do not duplicate command definitions.
- [ ] Provide keyboard access to menus and bars, predictable focus return to the editor, visible focus
      indicators and accessible names/state.
- [ ] Apply consistent theme tokens, readable typography, spacing, light/dark styling and DPI-aware layout.
      The screenshot alone does not establish a specific DPI or accessibility defect.

## 2. Document and editor parity ports

These features are not connected in the cleaned GPUI application:

- [ ] Multiple documents, tabs, document switching, recent-file workflows and Save All.
- [ ] Session persistence, unsaved-buffer/crash recovery and restore behavior.
- [ ] Docked/floating documents, split panes and safe document ownership when switching or closing views.
- [ ] Syntax highlighting and language selection using the new editor architecture.
- [ ] Find/replace UI, Find in Files, result navigation and Quick Open/workspace integration.
- [ ] Line wrapping, multi-cursor editing and grapheme-aware navigation/deletion. Current navigation uses
      Unicode scalar boundaries, not complete user-perceived characters.
- [ ] Editor configuration, context menus and the remaining registry commands.
- [ ] Port and test editing aids and transforms as required: indentation, completion, bookmarks, column
      editing, highlighting, minimap, monitoring, comparison and encoding/EOL commands.
- [ ] Decide explicitly which former commands are supported, deferred or intentionally removed.
      Do not expose inactive controls or silently route commands to a removed host.

## 3. Preview, export and non-text documents

- [ ] Connect Markdown and JSON previews to the authoritative Rust document model.
- [ ] Restore Markdown preview Export choices: **PDF, DOCX and PNG**.
- [ ] Restore preview Copy/As Image and Markdown Save As export routes.
- [ ] Preserve full-document export, encoding/unsaved state, progress/cancel and explicit capture errors;
      exporting must not rename or mark the source saved.
- [ ] Verify rendered diagrams, images, fonts, pagination and editable DOCX content in actual output files.
- [ ] Connect whiteboard and image tabs, scene/image persistence, clipboard operations and undo/redo.
- [ ] Reconnect retained page bridges with document identity, bounded data and safe asynchronous callbacks.
- [ ] Port protected/encrypted and rich-document workflows before allowing those inputs. They are currently
      refused explicitly rather than handled by another editor.

The retained web engines build and have automated tests, but previews, exports and drawing/image tabs
are not working GPUI application features at this checkpoint.

## 4. Tools, settings and service integration

- [ ] Reconnect tools, panels, file/workspace navigation and command palette.
- [ ] Port preferences, theme/shortcut editing and editor-context-menu configuration.
- [ ] Evaluate and port service UI such as Quick Notes, vault/encryption, HTTP/log tools and AI/MCP integration.
- [ ] Review remaining native utilities, including printing, capture, file/window actions and clipboard formats.
- [ ] Treat tray/startup, updates and distribution as separate design/acceptance work, not assumed parity.

Earlier implementations and native-engine test results predate the clean-branch pivot. They are historical
evidence only and must not be reported as current GPUI functionality.

## 5. Safety and performance acceptance still required

Existing tests cover important model and file-operation behavior. The following end-to-end acceptance
remains unverified; these items are not all confirmed bugs:

- [ ] Verify Save/Discard/Cancel for New, Open, Exit and future tab/window close workflows.
- [ ] Exercise read-only protection, undo/redo savepoints, external file changes and encoding failures.
- [ ] Inject clipboard publication failures: failed Cut must leave the document and undo history intact.
- [ ] Exercise open/save cancellation and IO failures, including cancellation after an atomic write commits;
      never imply an already committed write was undone.
- [ ] Test dirty-buffer recovery, crash/restart and orderly native destruction after those workflows are ported.
- [ ] Measure input, scrolling, shaping, memory and IO responsiveness at the approved **8 MiB file** and
      **64 KiB UTF-8 per-line** limits, including Unicode, tabs and mixed line endings.
- [ ] Keep long operations off the UI thread, bounded and cancellable; validate aggregate resource use.
- [ ] Reassess limits only with an explicit decision and measurements, not by silently removing checks.

## 6. Native UI acceptance still required

- [ ] Inspect visible glyphs, caret, selections, mouse hit testing and horizontal/vertical scrolling.
- [ ] Validate IME composition, candidate positioning and UTF-16 boundaries with real input methods.
- [ ] Test keyboard navigation, dialogs, clipboard interoperability and application switching without focus theft.
- [ ] Test 100%-200% scaling and moving between mixed-DPI monitors.
- [ ] Validate accessibility and keyboard-only operation; accessibility nodes alone do not prove visible rendering.
- [ ] Use an isolated development profile and a separate review desktop unless the owner explicitly approves
      another setup. Close test windows when finished without discarding user edits.

The app was launched for the user's review on the current desktop with permission, using its built-in isolated
profile. That launch and screenshot do **not** constitute full native acceptance.

## 7. Build, licensing and release gates

- [ ] Keep the GPUI branch free of the removed editor/shell runtime and build dependencies.
- [ ] Retain the extracted editor's Apache-2.0 license, upstream MIT attribution, modification notices and
      pinned provenance (`623e146de5002d5ba16e8b206a4f43382ddbd668`).
- [ ] Run strict core/GPUI formatting, Clippy, tests, executable build, web/browser tests and architecture
      checks after subsequent ports. Do not substitute historical counts for a fresh result.
- [ ] Exercise the development CI workflow remotely; local success does not prove CI was run.
- [ ] Complete feature-port regressions, native acceptance, data-loss testing and performance evidence.
- [ ] Review licensing and an explicit packaging/update/distribution plan before enabling release jobs.
- [ ] Obtain explicit approval before merging the parked application into main or releasing it.

## Last verified automated checkpoint

Before parking, the GPUI development branch passed its full local `STRICT=1` development gate with the
checked-in Windows GNU Rust 1.100.0 toolchain:

- Core: 602 tests; GPUI: 22 tests.
- Web: 46 whiteboard, 13 image, 3 preview and 5 page-bridge tests.
- Formatting, zero-warning Clippy, executable build and architecture checks passed.
- Active dependency graph and freshly built executable imports did not include the removed engine/shell stack.

These are foundation checks, not feature parity, a fresh validation of main, or authorization to merge/release.
