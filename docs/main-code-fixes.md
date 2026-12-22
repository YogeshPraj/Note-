# Fixes required in the original main application

Reviewed: 2026-12-17. Baseline: `044fd0c832070d230dc7107fb7740ff8e1481edf` (2.4.5).

## Scope

This list concerns the **original Rust core, wxWidgets shell and Scintilla-based application on main**.
It does not ask for GPUI, removal of the shipping shell, or features missing only from the parked GPUI prototype.
Main already has a menu bar, toolbar and status bar; their absence in that prototype is not a main-branch bug.

Findings below are based on direct source inspection and existing project documentation. Failure paths are
identified in code, not claimed as reproduced native failures. No application code was changed, no native UI
was launched and no fresh build/test suite was run for this report. This is a bounded fix list, not a guarantee
that every defect in the repository has been found.

Priority: **P1** data preservation/reliability; **P2** responsiveness and error handling; **P3** UX improvements.

## Summary

| ID | Priority | Required fix | Evidence |
|---|---|---|---|
| MAIN-01 | P1 | Propagate protected-buffer snapshot encryption failures | Confirmed unchecked failure path |
| MAIN-02 | P1 | Preserve and recover unreadable/corrupt session files | Confirmed silent load failure |
| MAIN-03 | P1 | Resolve native teardown crashes instead of terminating inside Close | Explicit workaround and known crash in source |
| MAIN-04 | P1 | Make second-instance file hand-off failure visible and retryable | Confirmed ignored IO failures |
| MAIN-05 | P2 | Move expensive save/conversion/encryption work off the UI thread | Confirmed synchronous call chain |
| MAIN-06 | P2 | Bound session snapshot work and background-save concurrency | Confirmed unbounded work path |
| MAIN-07 | P2 | Report autosave errors rather than silently retry forever | Confirmed discarded error details |
| MAIN-08 | P2 | Make legacy profile migration transactional/retryable | Confirmed marker written after ignored failures |
| MAIN-09 | P3 | Keep toasts anchored when the owner moves or resizes | Documented limitation, supported by source |
| MAIN-10 | P3 | Announce error toasts accessibly | Documented accessibility gap |
| MAIN-11 | P3 | Support per-monitor DPI relayout | Documented current design limitation |

## MAIN-01: Protect unsaved buffers when snapshot encryption fails

**Where:** [snapshot_tab](../crates/core/src/workspace/session_ops.rs),
[unrecoverable](../crates/core/src/workspace/session_ops.rs),
[save_session](../wx/crates/app/src/app.rs), [wire_close](../wx/crates/app/src/app/timers.rs).

Snapshot encryption uses `encrypt_text(...).ok()`, turning an encryption error into missing recovery text.
The session can then be successfully written without that buffer. The exit-loss check only considers whether
the whole session write succeeded and whether the vault is locked; it does not track a failed snapshot of an
unlocked protected tab. This creates a data-loss path if encryption fails.

- [ ] Return explicit per-tab capture errors instead of discarding them.
- [ ] Never replace a good recovery copy with a snapshot that silently omits unsaved text.
- [ ] Include failed captures in the exit warning and allow cancellation.
- [ ] Keep protected text encrypted; do not solve the error by writing plaintext recovery data.

**Acceptance:** inject encryption failure with an unlocked vault; exit must not silently lose the buffer and
the previous recovery copy must remain usable.

## MAIN-02: Preserve corrupt sessions and provide recovery

**Where:** [Session::load and Session::save](../crates/core/src/session.rs),
[load_workspace](../wx/crates/app/src/app/start.rs).

Session loading collapses read, JSON and structural failures into `None`. Startup treats that like no session,
without distinguishing a first run from damaged recovery data. Subsequent saves target the same session file.
Write-then-rename avoids a partially written destination, but is not a backup or recovery strategy.

- [ ] Distinguish missing files from unreadable, malformed and unsupported session data.
- [ ] Preserve the failed file before any replacement and report the problem.
- [ ] Maintain a last-known-good recovery generation and offer an explicit recovery path.
- [ ] Avoid silently discarding individual entries whose recovery content cannot be restored.

**Acceptance:** malformed/truncated JSON and access failures must not silently become an empty session that
overwrites the only recovery copy; valid older recovery data must be recoverable.

## MAIN-03: Fix orderly native shutdown

**Where:** [wire_close](../wx/crates/app/src/app/timers.rs).

The close handler calls `std::process::exit(0)` after saving. Its comment records intermittent crashes when
destroying windows and WebViews normally, with the cause unresolved. Process termination bypasses normal
destructors and is a workaround, not a native lifecycle fix.

- [ ] Reproduce and identify the teardown ordering/reentrancy problem.
- [ ] Stop timers and pending work, detach callbacks and release editor/page ownership in a defined order.
- [ ] Exit through the normal application event loop only after the close decision and required writes finish.
- [ ] Keep the existing unsaved-data warnings and close-to-tray semantics intact.

**Acceptance:** repeated open/close runs with text, preview, image, whiteboard, docked and floating windows
must finish normally without crashes, stale callbacks or forced process termination.

## MAIN-04: Do not lose second-instance open requests

**Where:** [hand_off_to_running_instance](../wx/crates/app/src/app/start.rs),
[check_inbox](../wx/crates/app/src/app.rs).

The sender ignores directory creation/rename failures and exits successfully even if the request was not
published. The receiver removes each request file even when reading it failed. Either side can silently
drop the user's request to open files.

- [ ] Report publication failures and return a failure or an explicit retry choice instead of success.
- [ ] Delete/acknowledge a request only after a successful read and appropriate processing.
- [ ] Retain retryable failures, handle malformed requests explicitly and avoid duplicate delivery on retry.

**Acceptance:** simulate create/write/rename/read failures; the request must remain recoverable or produce
a visible error, never disappear with a success exit.

## MAIN-05: Make saves and conversions responsive and cancellable

**Where:** [bytes_for, write_to and export_to](../crates/core/src/workspace/file_io.rs),
[WxUi::read_file](../wx/crates/app/src/ui.rs).

Normal save/export paths synchronously gather text, encode/convert it, encrypt protected text or encode images,
then call atomic file writing. These operations are reached from UI command dispatch. Reads below 16 MiB also
run synchronously; byte size does not bound latency on slow storage.

- [ ] Keep only necessary editor snapshot/adoption work on the UI thread.
- [ ] Move conversion, encryption and file IO to bounded workers with progress and cancellation.
- [ ] Adopt results only for the intended document/revision, especially after tab changes or later edits.
- [ ] Define cancellation around the atomic commit point honestly; a committed write cannot be undone by Cancel.

**Acceptance:** large documents, image conversions, protected saves and slow-storage operations must keep the
UI responsive; cancel/failure must preserve document identity, dirty state and existing destination contents.

## MAIN-06: Budget snapshots and serialize autosave work

**Where:** [autosave_session](../wx/crates/app/src/app.rs),
[Workspace::snapshot](../crates/core/src/workspace/session_ops.rs),
[Session::save_in_order](../crates/core/src/session.rs).

The timer captures dirty documents and encrypts protected buffers on the UI thread before spawning a writer.
There is no aggregate snapshot budget. Each changed autosave tick can spawn another writer; the session mutex
orders writes but does not prevent waiting workers from retaining full snapshots.

- [ ] Measure and bound UI-thread capture work and aggregate recovery memory.
- [ ] Use a single-flight writer with a bounded/coalesced next snapshot rather than accumulating workers.
- [ ] Preserve ordering and retry semantics, without allowing continuous editing to starve recovery.
- [ ] Warn explicitly if a recovery budget prevents a buffer from being preserved.

**Acceptance:** many dirty tabs, slow writes and sustained edits must have bounded memory/workers, responsive
interaction and an eventual recent recovery snapshot.

## MAIN-07: Surface autosave failure details

**Where:** [autosave_session and SESSION_FAILED](../wx/crates/app/src/app.rs).

A failed background write sets a Boolean for retry but discards the error. The user is not told that crash
recovery is unavailable, and the original cause is unavailable for diagnosis.

- [ ] Return worker errors to the UI through owned result state.
- [ ] Show a non-disruptive, accessible recovery warning and retain diagnostic details.
- [ ] Throttle repeated notifications, keep retrying and clear the warning after a successful save.

**Acceptance:** a read-only/full/unavailable recovery directory must show the real failure without repeated
modal prompts; recovery availability must update when writes succeed again.

## MAIN-08: Do not mark failed profile migration as complete

**Where:** [migrate_legacy_native](../crates/core/src/session.rs).

Directory creation, context-menu copying and settings saving errors are ignored. The completion marker is
then attempted regardless of those outcomes. If the marker succeeds after a copy/save failure, future starts
will skip the migration and leave preferences incompletely imported.

- [ ] Track required migration steps and report failures.
- [ ] Write the completion marker only after successful required operations.
- [ ] Keep existing preferences intact and allow a safe, idempotent retry.

**Acceptance:** inject copy/settings-write failure while the marker directory is writable; migration must
remain retryable and must not overwrite independently configured preferences.

## MAIN-09: Anchor toasts to the owner window

**Where:** [Toaster::arrange](../wx/crates/ui-kit/src/components/toast.rs),
[owner move/size handlers](../wx/crates/app/src/app/wiring.rs).
Also documented in [decisions](decisions.md).

Toast positions are recalculated on show/dismiss, not when the owner moves/resizes. Existing documentation
explicitly notes that toasts do not follow the frame.

- [ ] Reposition visible toasts on owner movement, resize and relevant display changes.
- [ ] Handle minimize/hide/close without leaving detached notices or taking focus.

**Acceptance:** visible notices remain aligned with the status-bar inset and client corner while moving and
resizing the owner.

## MAIN-10: Announce error notices to assistive technology

**Where:** [toast component](../wx/crates/ui-kit/src/components/toast.rs),
[documented accessibility gaps](ux.md).

The UX documentation says screen readers are not told when a toast appears. Save/open errors use these notices.

- [ ] Publish an appropriate accessible alert/live notification with the error text, without stealing focus.
- [ ] Provide keyboard-accessible dismissal or an equivalent accessible notification history.

**Acceptance:** verify with a real screen reader that a failed save is announced once and the editor keeps
keyboard focus; accessibility-tree presence alone is insufficient.

## MAIN-11: Support mixed-DPI monitor changes

**Where:** [DPI design decision](decisions.md), [scaling status](ux.md).

The original application is deliberately system-DPI aware: its layout scale is set at startup, and Windows
stretches it when moved to a monitor at another scale. This is an acknowledged limitation, not a newly reproduced
regression. Changing only a manifest would not provide correct per-monitor behavior.

- [ ] Implement monitor-change scale updates and relayout for chrome, dialogs, editor margins and WebViews.
- [ ] Update DPI-awareness configuration only together with the required runtime handling.

**Acceptance:** move between 100%, 150% and 200% monitors and verify crisp text, hit testing, popup placement,
caret/IME placement and dialog layout.

## Validation and documentation follow-through

- Add focused regressions for the changed failure paths, then run `STRICT=1 bash scripts/check-all.sh`
  in the original core/wx architecture.
- Perform native acceptance using an isolated profile and a separate review desktop unless explicitly approved
  otherwise; do not overwrite real recovery files while testing failures.
- Update [audit.md](audit.md): it contains dated historical tables and broad claims such as long-running UI work
  being fixed. Clearly distinguish historical restructuring results from the remaining synchronous paths above.
- Do not import GPUI-only failures or its test counts into main's validation results.
- Mark an item fixed only after its stated behavior is tested; this document itself does not fix these issues.
