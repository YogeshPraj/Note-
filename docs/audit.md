# Architecture audit (Phase 0)

## Common presentation abstraction on main

The shared contract and wx adapter layer is implemented, not just a progress-dialog checkpoint. See
[Replaceable presentation adapters](architecture.md#replaceable-presentation-adapters) for the contract/consumer map.
The std-only crate owns shared presentation models, tokens, events, layout and capability contracts; the wx kit owns
native resources, rendering and lifecycle. Real Library, workspace picker, window-title and exit flows use that boundary.

Contract tests run without wx. Regression coverage includes explicit owner metrics, deferred dialog completion,
invalid file filters, detached native owners and native failure versus cancellation. Architecture checks reject
toolkit imports/dependencies in the contract, including build/dev dependencies; design-token checks scan it too.
Windows/GNU validation passes: `STRICT=1 bash scripts/check-all.sh` and `cargo build --locked -p notepp-wx`
from `wx`. The negative source-boundary probe also fails as intended and is removed after checking.

The optional `ui-gpui` workspace supplies the shared presentation adapter: controls, forms/settings, chrome,
menus, quick pick, progress, owner-modal pickers and window capability services, plus a runnable gallery.
Focused regressions cover real Kit events, selection versus activation, disabled controls and keyboard focus,
model validation, callback re-entry, guarded close, progress cancellation, picker filters/overwrite confirmation,
and exactly-once completion after owner destruction. File-picker tests verify that choosing a save destination
does not modify the existing file. Platform limits are listed in [the adapter guide](../ui-gpui/README.md).

Windows/GNU validation passes `STRICT=1 bash scripts/check-all.sh`, all 43 adapter regressions plus the catalog
rendering smoke test, and `cargo build --locked --example gallery`. The gate now runs that catalog test.
Isolated native API signatures/features also type-check against genuine Apple ARM64 and Linux x86-64 targets;
those checks are not complete GPUI builds or native linking/runtime acceptance.

This is not an application cutover or native acceptance claim. The earlier component gallery was launched for
review, but it is not the application. macOS/Linux builds, native IME/DPI/accessibility acceptance and shipping
backend selection remain separate work. The shipping wx application is unchanged by the adapter.
No GPUI development-worktree merge or release.

## Additive GPUI application on main

`ui-gpui/app` now builds the actual `notepp-gpui` executable, separate from `gallery`. It composes the shared
adapter with real document tabs, the licensed extracted Rust model/input/canvas, undo/redo, registry menus and
shortcuts, safe file operations, close guards, inline find/replace, text tools, preferences and Personal Library.
Its isolated review profile never loads or writes the shipping wx profile.

Focused regressions exercise actual native test input and command routing, save completion after tab switching,
dirty recovery savepoints, cancellation of unsaved exit, mixed-EOL find/replace and undo, CRLF-boundary history,
encoding/conflict/cancellation-safe storage and Library controls. The strict gate includes application
format/Clippy/tests, a real executable build, and the application dependency/file-size architecture checks.

Before the approved webview slice, Windows/GNU validation passed `STRICT=1 bash scripts/check-all.sh`, including all 53 application tests
and `cargo build --locked -p notepp-gpui`. The actual executable was launched in the background for review with
foreground unchanged; its document tab, command chrome and isolated recovery/preferences are live. This is
runtime startup evidence, not completed native editing, visual, IME, DPI or accessibility acceptance.

The resumed dependency-free slice implements persistent toolbar/tab/status visibility and active-document
window titles through the existing adapter. Hidden bars retain state, cannot be keyboard targets and request
editor focus when hidden while focused. Recovery warnings override hidden status. Regressions check rendered
controls, retained shortcuts, preference persistence, hidden-bar focus handoff, path/dirty/save/undo titles and
auxiliary-page titles. The full strict gate and native executable build pass after this slice; native visual
acceptance is not claimed, and no new webview dependency was added without owner approval.

The owner subsequently approved Wry 0.58.2. The application now hosts retained Markdown/HTML/Mermaid/JSON live
preview beside the real editor. Named resource reads are asynchronous, bounded to 16 MiB and eight concurrent
requests; trusted-page IPC validates current document/revision and activity. JSON changes respect read-only
state, composition boundaries and undo. Background JSON node navigation rejects late results.
Native children hide for overlays/dialogs/busy or inactive documents; browser data stays isolated, raw HTML
cannot execute scripts, and remote image requests require a preference. Failed libraries can retry on Refresh.
Focused regressions cover origin/path/write rejection, resource admission/size, stale/inactive envelopes,
switched-document messages, undo, read-only/non-JSON refusal and late node-navigation completion.
The inactive-desktop Windows probe passes actual Markdown, Mermaid SVG, highlighting and JSON-editor DOM checks,
exits normally and removes disposable browser data. This is native runtime evidence, not visual acceptance.
After this slice, `STRICT=1 bash scripts/check-all.sh` passes, including all 63 GPUI application tests,
adapter/catalog tests, the native application build, retained web regressions and architecture checks.

This is an incomplete application migration, not full parity. Original-feature restoration is under integration
across advanced editing, document protection/lifecycle, search, preview export/copy, image/whiteboard hosting,
dock/float/workspace, preferences, services and native startup/capture. The original menu tree and toolbar are
being restored through the shared adapter rather than a second set of controls.
Separate GPUI packaging scripts and resource validation have standalone tests and dry-run evidence; this does
not establish a release build, installed-package acceptance or signing. The integrated restoration still needs
its strict gate and feature verification. macOS/Linux builds and clipboard publication, plus native
IME/DPI/accessibility acceptance, remain outstanding. Automated Windows tests cannot establish them.

The subsequent Windows review reproduced a retained pending-frame request after the worker consumed a wake
while the window was hidden/backgrounded. The same-version licensed Windows backend now re-arms the wake on
every request while still coalescing frames. Five portable tests run against the actual extracted backend
request module; the new regression fails with the previous code. Startup bounds now reserve native-frame
space inside the display's logical work area, with small/offset-display regression coverage.
The full strict gate passed after that startup repair, before feature restoration, including 64 application tests and the five backend-request
regressions. The rebuilt editor opens on the current desktop with live command/tab accessibility before any
foreground-key workaround; subsequent native input updates the dirty title and enables Undo. This verifies
the reported startup/input recovery, not complete visual/IME/mixed-DPI acceptance.

At the first integrated feature-restoration checkpoint, all **370 application/model/storage tests pass**.
The 150,000-line Column Insert regression now completes apply, verification, undo and redo in **0.56 seconds**
in an isolated Windows/GNU debug run: its previous stall came from rescanning document length per insertion,
not fixture construction. This is measured regression evidence, not a hardware-independent timing guarantee.
After the final palette and probe integration, **all 372 application/model/storage tests pass** and
`STRICT=1 bash scripts/check-all.sh` passes through Git Bash: every workspace's format/Clippy/tests, the
catalog, actual GPUI executable build, retained web regressions and architecture checks.
The expanded native GPUI/Wry probe also passes on an inactive Win32 desktop with disposable browser data:
Markdown/Mermaid/highlighting/JSON DOM, whole-document decoded PNG, DOCX with an embedded diagram, native
`PrintToPdf` completion and diagram PNG success/error paths. The probe exits normally and cleans its profile.

This is not full native feature acceptance. Print-dialog/clipboard interactions, protected-content confirmation,
application-level capture cancellation/revision binding, actual media float ownership and Compare rendering,
IME/DPI/accessibility and macOS/Linux builds/native services remain unverified. RTL/LTR still requires toolkit
paragraph-direction and bidi-aware caret/hit mapping. No full parity, merge, release or shipping-backend switch
is approved by the automated or isolated probe results.

### Extensive GPUI Kit component adoption

Preferences now compose native Kit Settings/SettingsState, SettingPage/Group/Item and SettingField rather
than a parallel sidebar/body layout. Live inputs and typed validation/vetoes remain; native search preserves
accepted values, and a separate state observer survives page replacements. Nested titles retain their parent
path. Sidebar navigation focuses rows and Enter activates them. Empty sections remain navigable.
StatusBar now supplies status layout/theme tokens; PopupMenu uses native scrolling. Tabs, forms, dialogs,
progress and ordinary controls already use Kit components. The owner-local menu/mnemonic/swatch bridge
remains because global AppMenuBar models do not directly preserve independent main/float menu ownership.

All 12 focused chrome and seven form/settings regressions pass, including real native-settings search without
resetting accepted values and page replacement/navigation. All-target Clippy passes with warnings denied.
The subsequent full `STRICT=1 bash scripts/check-all.sh` run passes format/Clippy/tests in every workspace,
all 372 application/model/storage tests, the catalog, retained web regressions and architecture checks.
Its only failure is replacing `ui-gpui/target/debug/notepp-gpui.exe`: Windows reports access denied while the
earlier review process (PID 26568) holds it open. Shutdown approval was unavailable, so that process remains
untouched and the default executable still contains the older build. Final executable replacement/gate
completion requires closing that process with approval and rerunning the gate.
After the previous process exited, the strict gate passed and the updated executable launched. The desktop
inventory associated its window with the installed application's path; the captured window and owner-provided
screenshot instead show the GPUI-only isolated-profile status from `application/preferences.rs`.
Inventory branding alone is therefore not reliable evidence that the review window belongs to the shipping app.
These interaction tests do not establish native settings/menu visual, IME, DPI or accessibility acceptance.
The previously reported invisible current-desktop review launch is not claimed fixed by component adoption.

The subsequent Unslop toolbar pass uses native Kit Toolbar, bounded 28-pixel controls/16-pixel icons, short
separators, theme typography and contextual Markdown formatting. Focused tests measure a single-row toolbar
below 40 pixels, retain measured dropdown dispatch, and check plain-text/Markdown/plain-text transitions.
Native comparison of this toolbar pass requires rebuilding and restarting the active review process with approval.
The first toolbar strict run passed all workspace format/Clippy/tests, including 373 application/model/storage
tests, adapter/catalog, retained web regressions and architecture, but executable replacement failed with
Windows access denied. Closing/reopening review PID 4684 was requested; approval was unavailable, so it was
left untouched. After that process exited, the full strict gate passed, including actual executable replacement.
The updated app opened on the current desktop; its native screenshot shows the compact toolbar without
Markdown formatting controls on plain text and the "Ready, GPUI application: isolated profile" status.
This verifies startup and the top-chrome comparison, not full editing/IME/mixed-DPI/accessibility acceptance.

### Application-wide UX polish

The same Unslop direction now covers shared forms, preferences (including colours, shortcut mapping and
context menus), all five search modes, palettes, shared lists, file/font pickers, progress and workbench
panes. Library inherits the shared controls/list improvements; retained media/preview hosts receive separate
padded error rows without replacing their engines. No dependency, data model or shipping-backend change.

Focused geometry checks cover slightly offset form labels/inputs and enclosing group rectangles, search
widths of 320/480/1024 logical pixels with a half-viewport panel cap, and a 320-pixel palette/side pane.
Integration exposed application Escape bindings consuming local dismissal; scoped key contexts now preserve
picker navigation and search Escape. Existing validation, undo, focus and committed-progress guards remain tested.
The first strict gate passed all tests (375 application/model/storage cases), executable build, retained web
regressions and architecture, but found one redundant-closure Clippy error in form layout; it was corrected.
The final `STRICT=1 bash scripts/check-all.sh` rerun passes in full: all workspace formatting, warning-denied
Clippy, tests (375 application/model/storage cases), catalog, actual executable build, retained web regressions
and architecture checks. The added test and preview presentation also remain within function/file size limits.

The earlier review process has exited. Current-desktop inventory exposes no Note++ window, and this pass
does not launch into or manipulate the user's desktop. Native all-surface visual, IME, mixed-DPI and
assistive-technology acceptance remains outstanding; automated geometry is not a substitute.

### DesignPilot task-layout follow-up

The installed rules are applied locally to concrete remaining layout issues, retaining the existing
paper-and-ink/editor direction, Kit controls, theme tokens and command routes. Short settings values no
longer occupy full-width vertical rows; related search fields share space and rare options use a semantic
disclosure; Library gives notes priority over folders and stacks its panes in a narrow content container.
Advanced search options remain effective when collapsed, with an active count rather than hidden state.
The trade-offs and exact responsive behaviour are recorded in `docs/ux.md`.

Focused checks cover settings at 640/1100 pixels; paired search fields at 320/480/640/1024 pixels;
advanced option disclosure, retention and active count; and Library bounds, proportions, filter wrapping
and unchanged rows at 320/480/640/1024 pixels. All 378 application/model/storage tests and eight shared
form/settings tests pass, as does warning-denied GPUI workspace/all-target Clippy.
The final `STRICT=1 bash scripts/check-all.sh` passes in full: all workspace formatting, warning-denied
Clippy and tests, catalog, actual GPUI executable build, retained web regressions and architecture checks.

No separate-desktop UI control is exposed by the available Computer Use API. This follow-up does not
launch into or manipulate the user's desktop; no new native screenshots were inspected. Native visual,
IME, mixed-DPI and assistive-technology acceptance is still required, not implied by the geometry tests.

### Whiteboard menu-layering correction

The reported blank/flickering whiteboard during menu navigation came from the owner-menu overlay flag:
it hid the entire native child surface for every menu opening. Menus now opt into the existing GPUI Fast
native popup layer and report native-content occlusion only for the in-window fallback. The underlying
whiteboard, picture editor and preview are not reloaded, snapshotted or mutated by this change.
Unsupported popup hosts and Kit's disabled-beyond-window preference retain the existing safe occlusion;
dialog and document-operation guards remain separate.

The 14 chrome/progress tests pass. New cases simulate native popup hosting, repeatedly switch menu
headings, verify menu bounds extend beyond the owner viewport without requesting child-surface hiding,
and activate a nested command once. They also cover unavailable/disabled native hosting and fallback
dismissal restoring visibility. Warning-denied GPUI all-target Clippy and architecture checks pass.
The final `STRICT=1 bash scripts/check-all.sh` passes in full, including all workspace formatting,
warning-denied Clippy and tests, catalog, rebuilt GPUI executable, retained web regressions and architecture.
Native WebView/menu visual and keyboard acceptance is not established by the simulated popup-host tests;
the corrected build still requires interactive review.

### Native media input dismisses application menus

The native popup layering fix exposed a second boundary: browser-child pointer presses never reach
GPUI's outside-click listener. The retained whiteboard/image bridge already reports each press through
its validated page binding, but the application's media-focus branch ignored it. That branch now dismisses
the menu belonging to the source host window, including floating-window menus. Native-input dismissal
does not restore the menu's old GPUI focus or consume the browser interaction; ordinary keyboard/menu
activation retains its existing focus restoration. Dismissal is idempotent and uses the existing close event.

Focused regressions pass for native popup/submenu dismissal, no command dispatch, focus retention and
the actual application media-event route preserving active media, scene content and dirty state. The final
strict run passes all tests (379 application/model/storage and 15 chrome/progress), formatting, warning-denied
Clippy, catalog, retained web regressions and architecture. Its only failure is executable replacement:
Windows denies removal of the executable held by the still-running review process. That process and its
unsaved work are left untouched; the source fix is not yet in its running image. Rebuilding after the review
app closes remained required. After that process closed, the standalone application build succeeded and the
corrected executable was launched for the owner's current-desktop review; its restored whiteboard and app
chrome were observable. Native menu-dismissal interaction and keyboard acceptance remain separate from
these simulated event tests and startup verification.

## Main reliability follow-up (2.4.5 baseline) - read this first

This follow-up concerns the original core/wx application on main, not the separate GPUI development branch.
The historical restructuring results below are not evidence that every synchronous path or native acceptance
criterion is complete. In particular, "Long work on the UI thread fixed" described the paths known in that audit.

| Finding | Implementation and evidence | Remaining acceptance (not missing implementation) |
|---|---|---|
| MAIN-01 | Capture/encryption errors propagate with the tab title; no writable partial snapshot or plaintext fallback. Portable encryption-failure injection preserves the previous session. Native unsafe-close warning, Cancel, preserved checkpoint and restored editability pass using the recovery-budget failure path. | A native cryptographic-provider fault was not injected; the native budget test is not claimed as that exact injection. |
| MAIN-02 | Missing/read/format/version errors are distinct; previous valid generation, unique damaged-primary preservation and explicit backup choice. Native malformed-primary/backup-choice and sharing-denied startup/checkpoint-preservation tests pass. Unknown, declined, missing and malformed entries have portable retention regressions. | Additional platform/ACL/full-disk integration is not claimed by the sharing-denial test. |
| MAIN-03 | Forced normal-close process exit removed. Owned producers stop/join before document release, page/callback detachment, floating/tray destruction and main-frame destruction. Close-borrow retries coalesce and preserve forced intent. Sixty final-build isolated runs across text, preview, image, whiteboard, docked and floating combinations return through actual wx cleanup with valid final recovery. | macOS/Linux native lifetime acceptance. The old null-pointer crash was intermittent; its precise historical instruction is not retrospectively identified. |
| MAIN-04 | Versioned staged requests, visible publication error/Retry, retained failed reads, malformed quarantine and in-process acknowledgment deduplication. Portable create/write/rename/read/ack failures and native two-process Unicode/spaced-path hand-off pass. | Crash-after-processing-before-ack remains an explicit at-least-once boundary, not an exactly-once guarantee. |
| MAIN-05 | Owned save/read jobs keep encoding checks, conversion, encryption, metadata and IO off the UI thread; modal progress preserves adoption identity. Tests cover pre-commit cancel, post-commit success, conversion failure, lossy refusal and failed adoption. | Instrumented slow-storage/large-image/protected-save native responsiveness and focus/adoption acceptance. Necessary editor capture/adoption remains synchronous. |
| MAIN-06 | One capture or writer, no queued full snapshots; one complete buffer per UI turn; 8 MiB per-buffer/64 MiB aggregate admission. Posted UI clocks fix reproduced timer starvation under continuous input. Final native eight-tab sustained-edit test: 7.188 ms maximum capture slice, 63 ms message response and recent persisted edits. Main-process peak commit 535.3 MiB (startup peak 306.5 MiB). | Payload caps are not a process working-set cap or universal frame-time guarantee. Slow-storage memory/latency stress beyond portable writer tests remains separate. |
| MAIN-07 | Owned errors retain their cause and persistent status. Native exclusive-file-lock failure, automatic retries, identical-notice throttling, unchanged previous checkpoint, success clearing and eventual edited recovery all pass without modal prompts or focus theft. | Actual screen-reader announcement: MAIN-10. |
| MAIN-08 | Required migration errors propagate; the marker follows successful writes. Portable copy/read/read-only-settings failures remain retryable. Native isolated legacy-profile launch imports absent preferences and context menu while preserving configured preferences. | No additional implementation pending; non-Windows profile-location integration remains platform acceptance. |
| MAIN-09 | Toast owner hooks reposition/hide/clear and preserve the status inset; owner-scaled reflow handles DPI changes. Native move/resize/minimize/restore, focus retention, notification history and close tests pass. | Active-shell tray interaction and physical monitor movement are not exercised by the inactive-desktop harness. |
| MAIN-10 | Full error label, Windows MSAA, GTK ATK and Cocoa native announcements, plus rebindable notification history (last 50). Native Windows error focus retention and registry-opened history pass. | A real screen reader must verify one audible announcement; accessibility APIs/tree presence are not a substitute. GTK/Cocoa builds and announcements need their native systems. |
| MAIN-11 | PerMonitorV2 with fallback is paired with owner-scoped metrics, wx native rescaling, per-view margin refresh and toast reflow. Model tests cover independent 100%/150%/200% views, including changes while other views retain their scale. | Physical 100%/150%/200% crispness, hit testing, popup/caret/IME placement and dialogs. This machine exposes two 100% monitors; no display configuration was changed. |

All listed code changes are implemented; the acceptance column is deliberately not represented as fully accepted.
Isolated native tests create an inactive Win32 desktop and disposable profiles, never switch the user's desktop or
touch the real profile. No monitor configuration, commit, push, release or merge is part of this verification.

Automated validation on Windows/GNU: `STRICT=1 bash scripts/check-all.sh` with an isolated Chrome test browser, and
`cargo build --locked` in `wx`. The gate covers both workspaces' format/strict Clippy/tests, 571 core tests,
59 app tests (one existing ignored), 117 kit tests, design-token checks, retained whiteboard/picture/preview
regressions and architecture guards. Native acceptance in the table above is separate from these checks.

Reproducible Windows native checks after building:

```
python scripts\native-acceptance.py --cycles 60 --capture
python scripts\native-reliability.py
```

The second command covers hand-off, damaged/denied recovery startup, unsafe-close cancellation, legacy migration,
write failure/retry/recovery, toast placement/minimize/focus and notification history. Both clean their generated
profiles on success and retain failed evidence; neither force-terminates a process. A development stress run exposed
an immediate-repost retry livelock; the corrected delayed retry passed the final sixty-cycle run. The native memory
figure includes the main application's editor/JSON/runtime overhead, excludes child processes, and is not the 64 MiB
recovery-payload budget.

Remaining acceptance needs real readers, mixed-scale hardware, native macOS/Linux runners, and instrumented IO or
provider-failure fixtures. Signing/release limitations in the historical security notes require separate owner assets
and approval; they are not silently converted into code fixes.

## Historical status (2026-11-03, `main` after v2.0.5)

The sections below are the historical audit. Measured today:

| Gate | State |
|---|---|
| `bash scripts/check-all.sh` | Passes, including with `STRICT=1` (`-D warnings`). |
| Clippy warnings | **0** in both workspaces. The "Lint debt" tables further down are history. |
| Functions over 60 lines (`too_many_lines`) | **0**, none suppressed. |
| `unwrap` / `expect` / `panic!` in production code | **0** (the five `expect`s left are in test modules). |
| Tests | Core, ui-kit and app suites all pass; `cargo test` gives the counts. |
| Files over 400 lines | **0** (finding 5). `check-architecture.sh` fails on any file over 400. |
| Global mutable state | Only the deliberate globals listed under "Deliberate global state" below (finding 16). |
| Raw native dialogs | **0** outside `ui_kit::ask` (findings 15, 17); enforced by `check-architecture.sh`. |
| Long work on the UI thread | Finding 18 fixed (see architecture.md, Threading). |

"`ARCHITECTURE_SETUP.md`" below is the restructuring brief of 2026-11-01; it was not kept in the repository.

Read-only audit of `crates/core` (the portable core) and `wx/` (the wxWidgets shell). Measured on branch `wx-port`
at `b9634dc`. Test code is excluded from the counts. No code was changed.

## Decisions taken (from the project owner)

| Topic | Decision |
|---|---|
| Scope | Adapt `ARCHITECTURE_SETUP.md` to the real layers rather than follow it literally. |
| `syntax` crate | **Skipped.** Highlighting is done by Scintilla and Lexilla; the text lives in Scintilla. There is no `ropey` buffer and no token/span stream to extract. The language registry (`lang.rs`, `lexer.rs`, `functions.rs`, `complete.rs`) stays in `core`. |
| `unsafe_code` | `forbid` in `core` and `ui-kit`; allowed (and listed) in the FFI / platform code. |

## What the project is

| Item | Reality |
|---|---|
| UI framework | wxWidgets through `wxdragon` 0.9.24 (+ a vendored patched `wxdragon-sys`), Scintilla 5.5 / Lexilla 5.5 for the editor. |
| Crates today | `crates/core` (`notepp-core`, 30 files, 12.0k lines, no UI deps) and `wx` (`notepp-wx`, a **separate workspace**, 60 files, 11.9k lines). Root `Cargo.toml` is a workspace of `core` only. |
| Build | `core` builds with plain cargo. `wx` needs MinGW GCC (UCRT), LLVM `libclang`, and the GNU Rust target; that is why it is its own workspace. |
| Already in the target shape | `wx/src/widgets/` (generic controls, theme hub, tab strip, bars, dock, quick pick, web pane, data list), `command.rs` (command bus), `services/`, `side/`, pure layout modules with tests. 143 unit tests pass. |

## Findings

| # | Problem | Where | Proposed fix | Target |
|---|---|---|---|---|
| 1 | `ui-kit`-style widgets depend on `notepp_core` | `widgets/tab_strip/mod.rs` (`TabInfo`), `widgets/theme.rs` calls `crate::platform` | Give the kit its own `Tab` description type (app converts); split `platform` into native-window styling (kit) and OS actions (app). | ui-kit / app |
| 2 | Generic pure logic sits in the shell crate | `services/schedule.rs`, `services/clipboard.rs` (`SecretGuard`, `Fingerprint`), `form/layout.rs`, `widgets/data_list.rs`, `widgets/web_pane/{queue,script}.rs`, `widgets/quick_pick/filter.rs` | Pure parts to `core` (schedule, secret guard) or `ui-kit` (UI-generic ones). Keep wx adapters in the app. | core / ui-kit |
| 3 | Command execution split across three places | `wx/src/dispatch.rs:25` (`command_core`, 341 lines), `command.rs` bus, `extra.rs:404` (`handle`, 301 lines), `app.rs` | One `Command` registry (spec: id, label, shortcut, enabled) in the app; workspace-only commands execute in `core`. Menus, toolbar, palette and shortcuts generated from it. | app + core |
| 4 | Menu content is imperative and huge | `menus.rs:189` `build_menus` (410 lines), `menus.rs` 600 lines | Generate menus from the command registry through `MenuSpec`. | app |
| 5 | Files over 400 lines | core: `workspace.rs` 2279, `edit.rs` 1134, `search.rs` 951, `bitwarden.rs` 653, `crypto.rs` 552, `http.rs` 541, `mdformat.rs` 535, `commands.rs` 513, `session.rs` 453, `lang.rs` 428, `sci.rs` 406. wx: `app.rs` 891, `extra.rs` 706, `menus.rs` 600, `pwdialogs.rs` 487, `form/mod.rs` 469, `dialogs.rs` 464, `encdialogs.rs` 417, `widgets/tab_strip/mod.rs` 412 | Split by responsibility (e.g. `workspace` into tabs / files / edit ops / sessions). | core / app / ui-kit |
| 6 | Functions over 60 lines | core: `workspace.rs:2056` `restore_tabs` 92, `:805` `line_op` 71, `:1942` `snapshot` 61, `edit.rs:81` `natural_cmp` 84, `lang.rs:13` `palette` 108, `lexer.rs:21` 66, `http.rs:316` `send` 62. wx: `menus.rs:189` 410, `dispatch.rs:25` 341, `extra.rs:404` 301, `form/mod.rs:286` `run` 183, `app.rs:82` `start` 170, `app.rs:320` `wire` 144, `settings_ui.rs:34` 139, `tab_strip/mod.rs:131` `wire` 119, `encdialogs.rs:311` 106, `findpanel/mod.rs:242` 98, `app.rs:499` 96, `quick_pick/mod.rs:33` 80, `dialogs.rs:297` 74, `extra.rs:224` 72, `extra.rs:154` 68, `findpanel/layout.rs:88` 61 | Extract steps into named functions or types. `fuzz.rs:42` is a test-style harness (125 lines) and moves under `#[cfg(test)]`. | all |
| 7 | `app.rs` is a god object | `app.rs` `App` (about 45 fields), `start`, `wire`, `command` | Continue splitting into services and handlers; `start`/`wire` into per-area setup functions. | app |
| 8 | Hard-coded colours outside a theme | core: `sci.rs` 34, `workspace.rs` 10, `bookmarks.rs` 6, `lang.rs` 5, `search.rs` 5. wx: `widgets/paint.rs` 9, `widgets/theme.rs` 7, `tab_strip/mod.rs` 4, `updates.rs` 3, `status_bar.rs`, `form/mod.rs` | Move to named tokens in the theme (UI colours) and to a palette table in `core` for the editor palette. `Look` (paint.rs) and `Theme` (theme.rs) merge into one token set. | ui-kit / core |
| 9 | Two theming mechanisms | `Look` (custom-painted controls) and `Theme`/`Role` (native controls) | One `Theme` with tokens for both. | ui-kit |
| 10 | No spacing / radius / font tokens | pixel literals throughout `widgets/*`, `chrome.rs`, `findpanel/layout.rs`, `form` | Add `Spacing`, `Radius`, `Fonts` to the theme; widgets use them. (Dialog layouts that must match Win32 pixel for pixel are exempt, and listed.) | ui-kit |
| 11 | `unwrap`/`expect`/`panic` in production code | `core/complete.rs:77` (`base.unwrap()`), `core/crypto.rs:37` (`expect`, fixed key length), `core/search.rs` 1, `lang.rs` 1; wx: `app.rs` 1 `expect`, `pwdialogs.rs` 2, `preview.rs` 2, `whiteboard.rs` 1 (about 14 sites; no `panic!`, `todo!` or `dbg!`) | Replace with `?` / `let else` and typed errors. | core / app |
| 12 | No typed errors | `core` returns `String` errors widely (e.g. `Result<_, String>`) | One `Error` enum per library crate (`thiserror`). New dependency, needs approval. | core |
| 13 | `println!` / `eprintln!` | `wx/form/mod.rs` (debug layout check) | Route through the existing trace helper. | app |
| 14 | `unsafe` in FFI / platform code | wx: `platform/windows.rs` 18, `platform/winmenu.rs` 11, `sci.rs` 6, `widgets/controls.rs` 2 (trait impl delegation), `pwdialogs.rs` 1 (`wxd_Note_SafeYield`); `core` has **none** (matches in `compare.rs`, `functions.rs`, `lang.rs`, `update.rs` are strings) | `forbid` in `core` and `ui-kit`. `controls.rs` unsafe moves out of the kit or is allowed per-module with a comment. | core / ui-kit / app |
| 15 | Duplicated native-dialog code | `MessageDialog::builder` 8 sites, `FileDialog::builder` 4, `DirDialog::builder` 2, `info()` helper in `extra.rs` | One dialog helper set in the kit (message, confirm, pick file, pick folder). | ui-kit |
| 16 | Global mutable state | 15 `thread_local!` statics in the shell (`findpanel`, `panels` ROOT, `incr`, `dialogs`, `encdialogs`, `pwdialogs`, `settings_ui`, `preview`, `menus` arena, `form` hook, theme hub) | Replace with owned state structs where practical; the theme hub and menu arena are deliberate and documented. | app / ui-kit |
| 17 | Remaining raw widget use | `dialogs.rs` (`SingleChoiceDialog`), `settings_ui.rs` (`FontDialog`, `ColourDialog`), `ui.rs` (`TextEntryDialog`), `app.rs` | Wrap in the kit's dialog helpers. | ui-kit |
| 18 | Long-running work on the UI thread | Find in Files (`app.rs` `panel_command`), file tree scan, Bitwarden calls (use a `wxYield` loop), log follow | Background worker with progress and cancel. (Behaviour change: out of scope until the structure is done; listed as UX debt.) | app |
| 19 | No lint configuration | no `[workspace.lints]`, no `clippy.toml`, no `docs/ux.md`, no `docs/architecture.md`; `CLAUDE.md` exists but describes the old Electron project | Add per Phases 2 and 5. | repo |
| 20 | Platform code mixed with UI | `platform/` contains both OS actions (reveal, terminal, recycle, local time) and window styling | Split (see 1). | app / ui-kit |

## Proposed crate mapping (adapted)

Two Cargo workspaces stay, because the wxWidgets build needs a different toolchain. This is the one structural
deviation from `ARCHITECTURE_SETUP.md` and needs your decision at the STOP below.

```
<repo>/
  Cargo.toml                       # workspace: crates/core   (builds with plain cargo)
  crates/core/                     # notepp-core: unchanged role; gains the pure services below
  wx/
    Cargo.toml                     # workspace: crates/ui-kit, crates/app   (needs the MinGW/LLVM environment)
    crates/ui-kit/                 # wx widgets + theme; depends on wxdragon only
    crates/app/                    # notepp-wx binary
  vendor/wxdragon-sys/             # unchanged
```

| Today | Goes to | Notes |
|---|---|---|
| `core/*` (30 modules) | `core` | Split the over-long files (finding 5). `commands.rs` ids become the registry's `Command` ids. |
| `widgets/theme.rs`, `paint.rs`, `geom.rs`, `pointer.rs` | `ui-kit` | One token set (findings 8-10). |
| `widgets/controls.rs`, `dock.rs`, `data_list.rs`, `menu_bar.rs`, `tool_bar.rs`, `status_bar.rs`, `tab_strip/*`, `quick_pick/*`, `web_pane/*` | `ui-kit` | `tab_strip` gets its own `Tab` type (finding 1). Native-dialog helpers added (15, 17). |
| `form/*` | `ui-kit` (generic dialog builder, `layout.rs`) | App dialog definitions stay in `app`. |
| `platform/windows.rs`, `winmenu.rs` (window styling, native menu loop) | `ui-kit` (native module) | The only `unsafe` the kit would keep; needs a per-module allowance or its own `ui-kit-native` crate. |
| `platform/*` OS actions (reveal, terminal, recycle, time) | `app` | |
| `services/schedule.rs`, `services/clipboard.rs` (pure guard) | `core` | wx adapter (`copy`, `paste`) stays in `app`. |
| `dispatch.rs`, `tables.rs`, `whiteboard.rs` (protocol parse) | `core` | Workspace-only command execution and tables. |
| `command.rs`, `handlers.rs`, `app.rs`, `extra.rs`, `menus.rs`, `menu_spec.rs`, `popups.rs`, `panels.rs`, `side/*`, `findpanel/*`, `mdbar.rs`, `incr.rs`, `streams.rs`, `updates.rs`, `settings_ui.rs`, `dialogs.rs`, `encdialogs.rs`, `pwdialogs.rs`, `palette.rs`, `preview.rs`, `whiteboard` glue, `chrome.rs`, `ui.rs`, `sci.rs` (wx Scintilla adapter), `state.rs`, `main.rs` | `app` | `menu_spec` stays app-side because it uses `notepp_core::shortcuts`. |

## Lint debt (expected once Phase 2 lints are on)

Not measured yet; to be filled in after Phase 2. Likely largest groups: `too_many_lines` (the 24 functions above),
`pedantic` casts (`as i32` / `as usize` in layout code), `unwrap_used` (finding 11), `print_stdout` (13), and
`missing_debug_implementations` on the wx wrapper types.

## Risks to settle before Phase 1

1. **Moving the widgets into a second crate** touches most of `wx/src` (imports) and the build scripts (`build.rs`,
   `app.rc`, MinGW linker settings), and must keep the tests and the 264-command sweep green.
2. **`ui-kit` without `core`** requires the tab and theme types listed in finding 1; menus and the status bar are
   already free of `core` types.
3. **Typed errors** add `thiserror` (a new dependency) and change many signatures in `core`.
4. **Packaging and CI** for the wx build do not exist yet; the crate move should land before they are written.


## Lint debt (Phase 2)

Gates now in force: `unsafe_code` is `forbid` in the root workspace (`notepp-core`) and `deny` in the `wx` workspace, where only
the FFI modules opt out with `#[allow(unsafe_code)]` (`ui-kit::native`, `ui-kit::controls`, app `platform`, `sci`, one call in
`pwdialogs`). `unwrap_used` and `dbg_macro` are `deny`: **0 errors** in both workspaces (11 production `unwrap`s fixed,
`build.rs` exempt by design). `clippy` pedantic warnings remain, to be burned down:

| Workspace | Warnings | Largest groups |
|---|---|---|
| `notepp-core` | 461 | 179 `isize`/`usize` sign casts (Scintilla's pointer-sized API), 48 missing `# Errors` docs, 18 missing `Debug` |
| `wx` (ui-kit + app) | 391 | 47 `Debug` missing, 50 `usize`→`i32` casts (wx pixel coordinates), 24 redundant closures, 22 collapsible `if` |

Decision needed later: the cast lints are inherent to the Scintilla and wx APIs; either allow them in the two manifests or wrap
them in checked helpers. Typed errors: `notepp_core::error::Error` (thiserror) now covers `crypto`; the other `Result<_, String>`
sites (bitwarden 12, search 6, textools 4, update 3, http 2, …) are still to migrate. `scripts/check-architecture.sh` enforces
the crate boundaries (needs Git Bash on Windows).


## Status at the end of the restructuring (Phase 7)

Verification: `cargo fmt --all -- --check`, `cargo clippy --all-targets`, `cargo test` in both workspaces and
`scripts/check-architecture.sh` all pass (`bash scripts/check-all.sh`: ALL CHECKS PASSED). `cargo clippy ... -D warnings`
does **not** pass yet: 143 warnings in `core` and 141 in `wx` remain (see Lint debt). Tests: core 202, ui-kit 57 + 1 token
test, app 82.

| # | Finding | Status |
|---|---|---|
| 1 | Kit depends on core | **Fixed.** `ui-kit` has its own `Tab`; `platform` is split into `ui_kit::native` and `app::platform`; enforced by `check-architecture.sh`. |
| 2 | Pure logic in the shell | **Fixed.** `dispatch`, `tables`, `schedule` and the secret guard are in core; `form`, `data_list`, `quick_pick`, `web_pane` models are in the kit. |
| 3 | Command execution split three ways | **Fixed in structure, partly in content.** One registry and `execute()`; `command_core` and the handler chain remain as the two executors behind it. `extra::handle` (301 lines) is not split yet. |
| 4 | Imperative menus | **Fixed.** 212 items generated from the registry, 5 families from providers, snapshot-tested. `build_menus` is still a long function (it lays out the structure). |
| 5 | Files over 400 lines | **Fixed** (2026-11-03). Split by responsibility into child modules, tests into `foo/tests.rs`; enforced by `check-architecture.sh`. |
| 6 | Functions over 60 lines | **Remaining.** 8 in core and 15 in the shell (clippy `too_many_lines`). |
| 7 | `app.rs` god object | **Remaining.** `App` has about 46 fields; command state and key map moved onto it as fields rather than out of it. |
| 8 | Hard-coded colours | **Fixed in the kit and the shell** (token test). Remaining: the editor's own palette in `core` (`sci.rs`, `settings.rs`), which is data of the editor colour scheme, not UI chrome. |
| 9 | Two theming mechanisms | **Fixed.** `Look` is derived from `Theme`. |
| 10 | No spacing, radius, font tokens | **Partly fixed.** Tokens and `Theme::px` exist and fonts are used; component pixel constants and the Win32-parity dialog positions are still literals by design. |
| 11 | `unwrap`/`expect` in production | **Fixed** for `unwrap` (denied). `expect` remains in three places (`crypto.rs` fixed key length, the menu bar lookup at app start-up, one in `pwdialogs.rs`), each a warning. |
| 12 | No typed errors | **Fixed.** `notepp_core::error::Error` (`thiserror`) replaces every `Result<_, String>`; the app has `AppError`. |
| 13 | `println!` in the shell | **Fixed.** Routed through `PROBLEM_SINK` and the trace helper. |
| 14 | `unsafe` | **Fixed.** `core` forbids it; the workspace denies it and only FFI modules allow it, each with a comment. `ui-kit::components` controls allow it for one trait method wxdragon makes unsafe. |
| 15 | Duplicated native-dialog code | **Fixed** (2026-11-03). `ui_kit::ask` (tell, yes_no, yes_no_cancel, open_files, save_file, folder, choice, colour_of, font); no builder elsewhere. |
| 16 | Global mutable state | **Fixed** (2026-11-03). Dialog state lives in its form (`Form::set_state`), Incremental Search and worker slots on `App`; what remains is deliberate and listed below. |
| 17 | Raw widget use | **Fixed** (2026-11-03) with finding 15. |
| 18 | Long work on the UI thread | **Fixed** (2026-11-03): worker threads with progress and cancel; see architecture.md, Threading. |
| 19 | No lint config or docs | **Fixed.** `[workspace.lints]` in both workspaces, `clippy.toml`, `rustfmt.toml`, `docs/architecture.md`, `docs/ux.md`, new `CLAUDE.md`, `scripts/check-all.sh`, the Claude hook. |
| 20 | Platform code mixed with UI | **Fixed.** |

### Deliberate global state

Each of these is global because its owner cannot hold it: a C callback with no user data, a callback that runs while
`App` is borrowed, or one object per process.

| State | Where | Why it is global |
|---|---|---|
| `KEYS`, `HOOK`, `CLICKS`, `MOUSE_HOOK`, `EATEN` | `ui-kit/native/windows.rs` | Win32 hook procedures are plain C functions with no user-data pointer. |
| `HUB` (theme and subscribers) | `ui-kit/theme.rs` | One theme per process; every component reads it while painting. |
| `QUEUE`, `TIMER` | `ui-kit/defer.rs` | Work run after the current event; callers have no shared owner. |
| `CALLBACKS`, `NEXT` | `ui-kit/clock.rs` | UI-only callbacks keyed by monotonic ids; worker wake-ups carry no UI objects. Owned clocks unregister and join before native destruction. |
| `CURRENT` | `ui-kit/popup_menu` | The one open popup; the keyboard and mouse hooks route to it. |
| `EDIT_HOOK`, `PROBLEM_SINK` | `ui-kit/form` | Form callbacks are plain `fn` pointers; the hook is handed to the next form and taken when it is built. The sink is set once at start. |
| `ARENA`, `OVERRIDES` | `app/menus.rs` | Native menu ids refer to entries for the frame's life; menus are rebuilt from many places. |
| `OPEN` | `app/popups.rs` | Which bar menu is showing; a stale menu closing must not clear a newer one. |
| `PANEL`, `DOCK`, `MODE`, `SHOWN`, `RESULTS` | `app/findpanel` | One docked Find panel per process, read by handlers that already hold `App` borrowed. |
| `ROOT` | `app/panels.rs` | Tree events (expanding) fire while `open_workspace` holds `App` borrowed. |
| `PENDING` | `app/tree_reader.rs` | Folders being read in the background: added by the tree's expand event (which can fire while `App` is borrowed), filled in by the timer. |
| `BUSY` | `app/pwdialogs.rs` | A Bitwarden job is running; one flag across the flow's four screens (install, unlock, vault, add), each its own form. |
| `EDITS` | `app/app.rs` | Bumped by Scintilla's change notification, which fires during commands that hold `App` borrowed. |

### Controls with nothing behind them (checked 2026-11-04)

Swept: every command against its handlers, form buttons, native buttons, Settings rows, find options, preview page messages, whiteboard events, tab and status bar events.

Fixed: the folder panel's close button, the JSON preview's `json:`, `jsonfix:` and `jpath:` messages, and the status bar's INS/OVR.

Removed at the owner's request: View > Move to Other View, Clone to Other View, Focus on Another View, Synchronize Vertical and Horizontal Scrolling, and Project Panel 1 to 3 (always greyed, no handler; Focus on Other Pane came back with the docked tab), and the unread settings `md_preview` and `whats_new_seen`. The Other View submenu is now New Instance.

### Lint debt after Phase 7

| Workspace | Warnings | Largest groups |
|---|---|---|
| `notepp-core` | 143 | 48 `missing_errors_doc`, 11 `assert!(x.is_empty())` style, 8 `too_many_lines`, 6 identical match arms, 6 structs with more than 3 bools |
| `wx` | 141 | 11 `assert!` on emptiness, 10 `format!` appended to a `String`, 9 by-reference small arguments, 9 items after statements, 15 `too_many_lines`, dead code (`mdbar::wire`, `panels::wire`, `Flow`) |

Cast, `Debug` and `unwrap` lints are at zero.

## Behaviour differences introduced

- Undo, Redo, Cut, Copy, Delete and Reload are greyed (menu and toolbar) when they cannot run.
- Toolbar tool-tips for Undo, Redo, Zoom In/Out, Word Wrap and Dark Mode read slightly differently (derived from the registry).
- A shortcut override that clashes with another command is now refused at start-up (the command keeps its default) and
  reported on the status line; before, both bound the same chord.
- Update-pill colours changed slightly (`info`, `warning`, `success` tokens); the tab badge and dirty dot use tokens with
  the same values as before.

## Security review against Notepad++ advisories (2026-11-04)

Checked the kinds of flaw reported against Notepad++: updater hijacking, DLL search order, command injection through file names, unsafe links. Fixed after v2.0.7:

| # | Severity | Finding | Fix |
|---|---|---|---|
| 1 | High | A curly quote in a file name ran as PowerShell code on Move to Recycle Bin (proven) | The path goes to a constant script through an environment variable |
| 2 | High | Updates had only a checksum from the same release page | Ed25519 signature over the version and digest file; public key in `core::update`, private key in CI |
| 3 | Medium | A clicked link navigated the web view, which has the `ipc` bridge | The page sends links to the app (http, https, mailto go to the system); `WebPane` vetoes every navigation it did not ask for |
| 4 | Medium | `cmd`, `explorer`, `rundll32`, `powershell`, `xcopy`, `ping`, `taskkill` by bare name, found in the current folder first | Full paths (`files::system_program`, `$SYSDIR`); `open_with` uses `ShellExecuteW`, so no command line parses a file name |
| 5 | Medium/Low | DLLs could be picked up from the current folder, beside the exe or from PATH | WebView2Loader.dll ships with the exe and loads by full path; after it, `SetDefaultDllDirectories` limits named loads to System32; `assets/app.manifest` pins what loads before `main` |
| 6 | Low | https to http redirects kept credentials; a `.http` file could send vault values anywhere | Credentials stay on the host and on https, vault-filled headers included; a body with vault values stops at a 307/308 away; Send asks once per scheme and host per session |

Known limits, on purpose:

- **DLLs loaded before `main`** (imports and what they pull in) are pinned to System32 in `assets/app.manifest`. Tested 2026-11-04 with 42 fake DLLs beside the exe, `comctl32` included: before the entries 11 were picked up and the app could not start; after them none was. `package.ps1` fails when the exe imports a DLL that is neither pinned nor protected by Windows. A DLL that only a new Windows version pulls in before `main` is not caught by that check.
- **WebView2Loader.dll is not linked in**, whatever older notes say: wxWidgets loads it by name. Releases 2.0.2 to 2.0.7 did not ship it (the 2.0.7 zip was checked), so a clean machine fell back to Internet Explorer and the preview stayed empty. Copies upgraded from an older build kept a leftover loader, and a Windows SDK on PATH supplies one, which is how it stayed hidden. Test web views with a minimal PATH and a clean folder. A copy of `notepp.exe` moved away from its loader has no protection for that one file: a fake beside it would load.
- **`SetDefaultDllDirectories` cuts off PATH and the exe's folder**, so it must stay after the loader has been loaded. Third-party DLLs that Windows loads by full path (shell extensions, printer drivers) no longer find libraries in their own folder through the default search.
- **Scintilla** is 5.0.0 inside wxWidgets 3.3.4, old against upstream. It comes with the toolkit, so it moves with wxdragon.
- **Copies before the first signed release** do not check signatures; they take that release on the checksum alone.
- **The program is not Authenticode-signed**, so SmartScreen still warns. The update key says nothing to Windows.
- **Print and Compare** windows have no navigation veto: their pages have no links and a handler on those short-lived views has crashed the app before.
- `cargo audit` runs in CI and reports only.

The release key: `examples/update_key.rs` makes it. The private half is the `UPDATE_SIGNING_KEY` repository secret; the release build fails if it is missing or is not the key built into the app. Losing it means installed copies accept no more updates; changing it needs a release signed by the old key that carries the new public key.

## Historical: crash on closing workaround (2026-11-05)

Closing the main window crashed twice in about 30 hidden-desktop runs, in the main process, a call through a null pointer, after sessions that used whiteboard pages. It would not come back under gdb or in repeated runs of the same sequence, so the cause is not known; a shutdown race with a web page is a guess. Since 2.0.9 the program calls `process::exit` once the session is written (`app/timers.rs`), so that teardown does not run. That hides the crash, it does not explain it: if a crash is reported while a window or page is closing with the program still running, look here first.

That paragraph records the historical workaround, not current behavior. MAIN-03 above removes it with explicit
teardown and repeated native evidence; it does not claim retrospective proof of the old null-pointer instruction.

## MCP server: what it exposes (2026-11-06)

A listening socket is new attack surface, so what stands in the way is written down here. Off by default, and bound to 127.0.0.1 only.
A web page is the main threat: it can send requests to localhost. Any request with an `Origin` is refused, and `Host` must be local, which
stops DNS rebinding. Every request needs a 256-bit token, compared in constant time, kept in its own file, on Unix readable by the owner
only. Sizes (16 KiB of headers, 32 MiB of body), time (10 seconds per request) and connections (16) are limited, and all of it is tested
on a real socket and against the running app.

Commands agents can run are an allow list (`mcp::commands`). Nothing on it reads or fills the clipboard, starts a program, reaches the
network, deletes or moves files, touches passwords or encryption, prints or ends the program. A test names the commands that must
never be on it.

On a whiteboard an agent's request reaches the page as data: it is parsed there with `JSON.parse`, never put in a script as code, and
colours are checked against a pattern, since they end up in the drawing.

Not covered, and known: a program already running as the user can read the token file, as it can read anything else of theirs. A program
that takes the port first, while Note++ is off, would receive the token from an agent configured to connect. Both need code already
running on the machine. Approval goes by the name a client gives, so it catches surprises and proves nothing: anything with the token can call itself an
allowed agent. The activity log records what happened and is not a defence: it is an ordinary file in the profile.
