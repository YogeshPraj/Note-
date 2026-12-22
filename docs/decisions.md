# Decisions

One line per decision made without asking. ("Standing decisions" below refers to the restructuring brief of 2026-11-01,
which was not kept in the repository; its outcome is `docs/architecture.md`.)

- GUI abstraction starts on main with a std-only `notepp-ui-contract` crate and the existing wx progress dialog as its first adapter. Shared progress/cancellation state moves behind that boundary with compatibility re-exports; native controls, event-loop ownership and committed-save outcomes remain unchanged. No universal widget factory, GPUI rollout, external dependency or backend-feature switch is introduced at this checkpoint.
- The expanded common presentation layer moves existing models/tokens rather than duplicating them: forms/settings accept generic native extensions, capability ports accept explicit backend contexts, and dialogs use one-shot completion so future GPUI rendering need not block. wx remains the real adapter and composition root; native rendering, OS services and advanced editor integration stay specialized. No dependency or GPUI worktree change is required.
- Add the requested GPUI Kit adapter on main as an isolated `ui-gpui` workspace, using latest stable Kit 1.0.0 without switching the wx application. Typed weak handles require the owning window/context, and callback bridging defers re-entry rather than borrowing a rendering entity recursively.
- Kit's published macro/engine crates use unstable `trim_prefix`/`DropGuard` APIs. Preserve their licensed sources and apply scoped stable equivalents (`strip_prefix`, existing-transitive `scopeguard`); never enable bootstrap/nightly flags or modify the registry cache. Other workspaces do not inherit these patches.
- Native GPUI path selection is app-scoped, so adapter prompts are serialized; completion is still bound to the requester and delivered once on cancellation, error or owner destruction. Unsupported filters/pickers/window operations report typed errors instead of dropping options or inventing state. Custom renderers and native/editor acceptance remain separate work.
- Complete the main-worktree GPUI presentation adapter without switching the shipping app: Kit renders shared forms/settings/chrome/quick-pick/progress and owner-modal pickers preserve options missing from native prompts. File IO/font enumeration runs off-thread; save selection confirms replacement but never writes. Isolated native window APIs and minimal scoped engine extensions fill window capability gaps; unsupported protocols and native acceptance remain explicit.
- Add the actual `notepp-gpui` application as a member of the main-worktree GPUI workspace, not another gallery or a shipping-backend switch. Reuse the licensed extracted Rust model/input/canvas read-only from the development worktree, preserving attribution and leaving that worktree unchanged. Application composition depends on core and adapter; neither lower layer imports the app.
- The GPUI application uses its own review profile, document-bound background jobs, original conflict baselines and guarded final recovery. Recovered dirty text has no saved undo state until a real save. Logical recovery accounting includes baselines; serialization overhead does not raise the approved 8 MiB document, 64 KiB line or 64 MiB logical payload limits.
- GPUI Library uses the portable read-only Library service and actual shared controls/folder picker; storage reuses core encoding and atomic file services. Both remain independently tested. Retained web engines are not replaced with pretend previews, a wx fallback or handwritten WebView COM; a maintained hosting dependency requires owner approval.
- With webview dependency approval unavailable, resume GPUI migration without new dependencies: shared chrome visibility retains models while excluding hidden controls from rendering/focus, recovery failures override hidden status, and active-document titles use the existing owner-window port. Shipping wx behavior and profile remain unchanged.
- Following explicit owner approval, add stable Wry 0.58.2 to the main-worktree GPUI application, with its required direct GTK 3 binding on Linux. Retain the native context/child together; use bounded asynchronous named assets, an isolated browser profile, queued origin/document/revision-checked IPC and explicit overlay/dialog hiding. Raw HTML cannot run scripts. Start with live preview; export/image/whiteboard and native platform acceptance remain separate work.
- Validate the real Wry engine using a self-closing GPUI example on an inactive Windows desktop, never switching desktops or forcibly terminating processes. It checks actual Markdown, Mermaid SVG, highlighting and JSON editor DOM and cleans disposable data after native children release it; this does not establish visual/IME/DPI/accessibility acceptance.
- Repair the reported frozen background review window with a licensed, same-version Windows backend patch: every frame request re-arms the worker even if a hidden window retained its pending bit. Keep per-window coalescing and do not add polling or force foreground activation. Extract the unchanged portable wake/request types for direct adapter-workspace tests; the regression fails before the fix. Use logical visible-work-area startup bounds with reserved native-frame margins instead of inherited full-display defaults.
- Restore original GPUI features in independent editor, documents, search, export, media, layout, settings, services, native and packaging tracks, integrating into the additive executable rather than changing the shipping backend. Portable/scratch tests do not establish integrated or native feature acceptance.
- Prefer existing GPUI Kit components over custom equivalents: Settings/Page/Group/Item/Field own preference presentation, TabBar/Tab already own tabs, StatusBar owns status layout and PopupMenu owns scrolling/navigation. Keep typed validation and owner-local menu/overlay bridges where the global AppMenuBar cannot preserve main/float behavior; adopt Kit sidebar focus-then-Enter navigation explicitly.
- Toolbar polish follows Unslop by Damir Sokolovsky (@heydamir), CC BY 4.0, adapting its spacing/icon guidance to native Kit Toolbar rather than introducing web UI or dependencies. Preserve theme typography/colours, command IDs, shortcut tooltips and focus/popup contracts; bound separator height and use contextual Markdown icons.
- Extend the same Unslop direction across forms, settings, search, palettes, lists, pickers, progress and supporting panes using existing Kit components. Preserve values, validation and command routes; derive form rows from nearby vertical positions, collapse enclosing groups to headings, wrap controls and bound auxiliary surfaces. Scoped picker/search key contexts reserve their documented navigation keys before application bindings; no new dependencies or shipping-backend change.
- Apply the installed DesignPilot rules locally, without its remote AI service: bound short settings fields and retain Kit's content-width stacking; pair related search fields and disclose advanced options with an active-count warning; give Library a narrower folder sidebar that stacks at 600 pixels of actual container width. Preserve existing labels, effective options, drafts, worker guards and list activation; no new dependency, palette change or shipping-backend switch.
- Fix whiteboard menu blanking through the existing GPUI Fast native deferred popup host, not page reloads, snapshots, topmost windows or DirectComposition changes. Expose actual per-window popup-host capability in the licensed vendored engine; retain in-window occlusion when unsupported or disabled. Owner-local Kit menu command/mnemonic/focus routes and dialog/job guards remain unchanged.
- Cache the original plain menu tree once; rebuild only its recent/favourite/window data without growing the thread-local menu arena. Actual bindings and displayed accelerators use the effective KeyMap, including generated-command overrides and explicit unbinding. Preserve Kit/control bindings when replacing application shortcuts.
- Reuse the portable toolbar layout and the existing owner-bound Kit popup for Markdown Export/Copy dropdowns, positioned at measured toolbar bounds. Hidden or unmeasured controls cannot open a dropdown.
- GPUI PDF printing uses typed WebView2 interfaces from the already-approved Wry dependency graph, with exact existing direct binding versions; no handwritten COM vtable offsets or new dependency graph. Native print completion and cancellation still require runtime acceptance.
- GPUI launch hand-off, browser data and packaging remain isolated from shipping profiles. The native autostart entry is "Note++ GPUI"; writes to the shipping Run entry are rejected. Close-to-tray cancels the window close, while explicit exit retains document/recovery guards.
- Extra GPUI instances retain a portable lease and use their own session/browser directory, while preferences and encryption keys remain profile-scoped. Stale secondary checkpoints are claimed before merging; their files are removed only after the merged checkpoint commits.
- Recovery preserves document and media identities before editor subscriptions are established. New layout slots match those identities rather than page positions, so skipped restore entries cannot dock or float a different document.
- Media window migration confirms the retained page's latest scene before replacing its native host. Text editor subscriptions follow the current owner window, and each float owns Kit chrome and dialogs rather than reusing the main window's popup surface.
- Floating pages are excluded from main-strip rendering and events. Tab-number and Window-number commands retain their full-list semantics; Next/Previous Tab stays in the main strip and does nothing from a float.
- Column Editor applies through the authoritative model as one undoable batch, bound to the original document, revision, selection and caret. Batch validation caches document length rather than rescanning every line for every insertion; the 150,000-line regression retains full apply/undo/redo and style checks.
- Compare reuses the original portable side-by-side HTML builder in a readonly auxiliary retained Preview surface. It has no writable path, recovery payload, dock or float identity; revision checks reject stale comparisons.
- Binary clipboard publication stages the original raw format and a separately named versioned length frame before clearing the clipboard. Prefer the frame without guessing from raw payload bytes; preserve embedded and trailing NULs and report malformed framed data.
- Media close and migration require the latest retained scene before dropping a host. A stale committed save cannot mark newer edits clean; a refused float release retains its owner/model and prevents final main-window removal.
- MCP Mermaid capture uses the retained renderer with source/revision binding, protected-content consent and exact-once completion through asynchronous full PNG validation. Hidden capture never mutates the document or its undo history.
- Personal Library belongs to the main-branch worktree, per the owner's correction. Its headless service uses existing dependencies, fresh read-only snapshots, exact native paths and explicit errors; it does not import Kimün's case-folded paths or write/index error behavior. Frontmatter parsing and library-owned writes remain outside this slice.
- (Superseded by the side panel below.) Personal Library used a singleton native tab, kit controls and one owned cancellable worker. Notes open in normal editor tabs; the root alone is remembered in preferences. The ephemeral browser is excluded from recovery/save/dock/float/agent scene handling. Refresh is explicit and clears old results before scanning, avoiding stale-success ambiguity without a persistent index or extra dependencies.
- Markdown Export/Copy dropdowns live on the native formatting toolbar, reusing registry commands and themed popup menus. The preview page retains capture/progress/cancellation but no longer owns duplicate action menus or their command bridge.
- Markdown preview export uses `preview_export` in the app and a separate `assets/preview-export` npm manifest, rather than adding packages to the legacy shell. PDF now uses the embedded web view instead of a separate headless browser.
- PDF export bridges wxWidgets' asynchronous `PrintToPDF` and PDF-saved event rather than duplicating WebView2 COM interfaces. A frozen print-only DOM avoids screen-sized table wrappers; completion retains temporary files after cancellation until native printing stops.
- Native PDF start and completion are deferred outside WebView2 callbacks; the app returns to its normal event loop while printing, using progress workers only for saving to avoid a reentrant web-view deadlock.
- Markdown Save As reuses preview export commands with an already-selected destination; core Save As now delegates to `save_as_to` in its own workspace module so ordinary saves retain their existing adoption and encryption behavior without reopening the picker.
- Windows packaging copies the WebView2 loader from the completed wxWidgets build if the profile copy is absent: a clean runner can execute the app build script before that DLL exists; signature and clean-start checks still apply.
- Main recovery refuses a whole replacement above 8 MiB per buffer or 64 MiB aggregate, retaining the previous generation and naming the affected buffer. Incremental capture copies one buffer per UI turn without restarting for text edits; encryption finishes on one owned writer. Native Windows sustained-edit capture is measured, not a universal frame-time guarantee.
- Recovery keeps one preceding valid generation plus uniquely preserved damaged primaries. Read/preservation failures block replacement; unknown, declined and failed restore entries are retained, not superseded by reopening a disk path.
- Save workers own their inputs. Application-modal progress prevents document/revision changes during adoption, and Cancel is honored only before atomic replacement. Staging failures never fall back to truncating in-place writes.
- File-open hand-off uses versioned, uniquely staged JSON requests; unreadable requests remain retryable and malformed requests are quarantined. Publication failure offers Retry and cannot exit successfully. Legacy migration marks completion only after all required writes succeed.
- Normal exit now stops producers, joins workers, releases editor references, detaches page callbacks and destroys owners in order; cancellation restores editing. Close retries are coalesced and delayed rather than recursively draining during a borrowed WebView operation. Sixty isolated native shutdown cycles pass without forced exit.
- Recovery and periodic work use an owned, coalesced posted UI clock: Windows timers and idle-only SDK callbacks were starved by sustained input. Deferred commands keep a delayed, generation-bounded timer because immediate pending-event reposts reproduced a nested-loop livelock.

| Date | Decision | Reason |
|---|---|---|
| 2026-11-01 | Cast lints stay on workspace-wide. Core gets checked conversions in `notepp_core::num` (`try_from`, saturating); the wx workspace gets adapter modules (`ui-kit::px`, `app::platform::{scintilla, wx}`) that alone carry `#![allow(clippy::cast_*)]`. | Standing decision 1; user instruction on 2026-11-01. |
| 2026-11-01 | `notepp_core::num` helpers saturate (negative to 0, overflow to MAX) instead of wrapping. | A wrapped Scintilla position is a silent bug; saturating is safe and testable. |
| 2026-11-01 | Intentional bit truncation (colour channels, hash bytes) is written with masks and `u8::try_from(x & 0xff)`, not `as`. | Keeps the lint strict without changing results. |
| 2026-11-01 | `Result<_, String>` is migrated to `notepp_core::error::Error` (thiserror) in core and `AppError` in the app before the Command registry is built. | Standing decision 2; `execute()` returns typed errors. |
| 2026-11-01 | `cargo clippy --fix` is applied for machine-applicable lints in files being touched. | Standing decision 3. |
| 2026-11-01 | Commands keep their numeric ids; `registry::Command` gives the frequent ones a typed name, and `CommandSpec` rows hold label, palette text, default shortcut and enabled rule. | A 500-variant enum would duplicate the id table; ids are also what menus, sessions and the shortcut mapper store. |
| 2026-11-01 | App-level errors are a hand-written `AppError` (no `anyhow`). | `anyhow` would be a new dependency; `AppError` has three variants and wraps the core's typed `Error`. |
| 2026-11-01 | Commands whose enabled rule says no are ignored silently (no status message) and greyed in the menu and toolbar. | The conventional behaviour. Only Undo, Redo, Cut, Copy, Delete and Reload are gated so far. |
| 2026-11-01 | `ui-kit::num` is a copy of `notepp_core::num`. | The kit may not depend on the core. |
| 2026-11-01 | Toolbar tool-tips come from the registry (name and primary shortcut); a few keep their own text (Print, Encrypt, Passwords, Log Follow). | One place for shortcut text. Tip text of Undo, Redo, Zoom, Word Wrap and Dark Mode changed slightly (capitalisation, shortcut shown). |
| 2026-11-01 | Families (recent files, encodings, charsets, languages) are `Command` variants with an index; `MenuProvider` / `GroupedMenuProvider` in core build their items. Tabs, fold levels, hashes, presets, browsers, search engines and project slots still use id ranges. | Standing decision 4: the named families were converted; the rest have no state-dependent content and can follow the same pattern later. |
| 2026-11-01 | `KeyMap` resolves conflicts: a command on its default keeps it; between overrides the lower id wins; the loser keeps its default. Reported at start-up (trace and status line) and when the mapper is saved. | User instruction. |
| 2026-11-01 | The theme gained colors, spacing, radius, font and scale (see ui-kit/src/theme.rs). Extra tokens beyond the plan: input, bg_active, disabled, ink, accent_line, info, badge. | Existing components needed them; leaving them as literals would break the no-hard-coded-colours rule. |
| 2026-11-01 | tests/design_tokens.rs fails the build when a colour triple, hex colour string or font name appears outside theme.rs and native/. Component layout constants (heights, widths) stay as named constants in their component. | Enforces the rule; pixel metrics of a component are its own design, not shared spacing. |
| 2026-11-01 | ui-kit/src/components/ holds one component per file; the old controls.rs is split into 11 files sharing the internal themed! macro. ui_kit::controls and the old module paths are re-exported. | Phase 4 component rules. |
| 2026-11-01 | The gallery's WebPane renders blank in PrintWindow captures (WebView2 draws on its own surface). | Screenshot limitation only. |

- Allowed `clippy::wildcard_imports` workspace-wide: child modules split out of a large file use `use super::*;` to share the parent's items.
- Replaced the operating system's popup menus with `ui_kit::popup_menu` (themed, non-activating, mouse-capturing). Reason: on Windows 10.0.26300 the native dark popup renders light items on a dark gutter in every preferred-app mode, so theme tokens could not reach it. Removed `native::set_app_dark` and the TrackPopupMenu loop.
- One Settings window (`ui_kit::settings_window`) replaces the Preferences dialog: category navigation is a vertical `TabStrip`, rows apply instantly and are saved, with no OK button. Style Configurator, Shortcut Mapper, the right-click menu editor and Encryption keep their own editors, opened from a button on their page; their Settings-menu entries open the window on that page.
- Settings window editors are inline: `form::embed` builds an existing declarative form into a page (`Control::Custom`) instead of a dialog; the shortcut mapper, right-click menu editor and colour editor apply on every change, and encryption actions are page buttons that rebuild the pages. The modal versions were removed.
- Settings polish (unslop audit): no accent bar per row (accent only on the active nav item), descriptions in the muted text colour and dropped when the title says it, 4px-step spacing, text boxes and form lists drop the system border, list headers use the DarkMode_ItemsView theme. Keycap shortcuts need an owner-drawn list and are not done.
- Release size: wx release profile is opt-level s, fat LTO, one codegen unit, stripped (panic stays unwind: wxdragon catches UI-callback panics). wxdragon default features are off (no TIFF/JPEG/XPM/Tango/printing/appindicator; printing uses the web view). Result 25.5 MB vs 53.7 MB before; delivered 2.0.1 was 23.6 MB.
- Language auto-detect: text pasted (a jump of 12+ characters) into an untitled tab that is still Normal text gets a language from core::detect (structured formats first, then token scores; no guess when unsure). Choosing a language by hand locks the tab.
- 2.0.2 release: the wx shell is what ships. Windows is supported; macOS (arm64) and Linux (x64) are built by CI as experimental and attached to the release only if they build (continue-on-error). The in-app updater is Windows-only; elsewhere Check for Updates opens the releases page. Asset setup is scripts/setup-assets.js (Node, all OSes); the old Scintilla/Lexilla build script was removed (the wx build bundles them).
- Scroll position is stored and restored as a document line (Workspace::top_doc_line / set_top_doc_line), never as a display line: with word wrap, a display line restored right after a document swap (autosave, tab switch, reload) lands on a later document line. Each 10 s autosave used to move a wrapped document further down.
- Auto-update (Windows, installed release only: not debug builds, test instances or other systems): background check 10 s after start and every 6 h when Settings > Update automatically is on; a found update downloads at once and is installed at the next start, before any window exists (the new version restarts with the same files to open). One try per version (apply-attempt.txt), so a failed install cannot restart-loop. Background failures are quiet (status bar); only user-asked ones show a dialog.
- Tab tool tips: resting on a tab that is not the active one shows its name, folder and the first 12 lines (90 characters each) of its text; read by briefly swapping the tab's document into the view and restoring selection and scroll (Workspace::tab_preview). The active tab has no tip (its text is on screen); whiteboards show their element count.
- Native message boxes and pickers are built only in `ui_kit::ask` (tell, yes_no, yes_no_cancel, open_files, save_file, folder, choice, colour_of, font); `check-architecture.sh` fails on a dialog builder anywhere else. The themed message dialog replaces `ask`'s inside, not its callers.
- Dialog state lives in its form (`Form::set_state` / `with_state` / `take_state`), not in `thread_local!` statics: form callbacks are plain `fn` pointers, so the form carries what they need. Worker threads hand results through an `Arc<Mutex<_>>` slot the app owns. Globals kept on purpose are listed in audit.md, Deliberate global state.
- Messages and questions use the themed `ui_kit::message_box` (icon, wrapped text, buttons right-aligned with the primary rightmost: OK; No, Yes; Cancel, No, Yes). Enter presses the default, Esc the cancelling one. It is laid out explicitly with one label per line: in the dark theme a native static paints only its first line, and a sizer layout left the text unpainted.
- Error notices from the workspace (`Ui::error`) and the manual update check's result are toasts (`ui_kit::toast::Toaster`, owned by `WxUi`), not message boxes; before startup completes they stay message boxes. Toasts follow owner moves/resizes, hide with the owner and stack up to three. Hiding to the tray never re-enables modal error notices. Windows publishes an MSAA alert for each visible error; the rebindable palette command View: Notification History opens the last 50 notices in an accessible read-only text tab. Native focus/screen-reader acceptance is still required.
- DPI: PerMonitorV2 is paired with owner-scoped event/construction metrics, wxWidgets control/sizer/font rescaling, per-view editor margins and toast reflow. GTK/Cocoa keep logical coordinates. `NOTEPP_UI_SCALE` remains a process-wide layout test hook; physical 100%/150%/200% monitor/IME acceptance is not replaced by model tests.
- Screen readers: each custom-painted bar publishes its items while painting (`ui_kit::a11y::Items`); a press from a reader runs on a one-shot timer, since it can open a dialog. Debug builds use the GUI subsystem like release, so running the app never opens a console window; stderr can still be redirected.
- The preview page reports a scroll to the editor only while the user is scrolling it (wheel, keys, touch, or a mouse press, plus 500 ms): renders and images loading also scroll the page and used to pull the editor away from the caret. Clicking a tab gives the keyboard to the tab's content, like Ctrl+Tab.
- Docked tab: one at a time, in a second view that swaps with the current one, so no command needed changing. Docking another replaces it; Dock acts on the current tab, and the tab menu makes the clicked tab current first. The main view never shows the docked tab: a tab closing there falls to its neighbour. Left and Top put the dock first. The preview keeps its own pane to the right of both. The badge on a tab is as wide as its text (`dock` needs more than the old 24 px).
- Splitter sashes are painted from the theme (`theme::own_sash`): the toolkit uses a system colour, a light bar in the dark theme. The handler must not skip the paint event, and a resize asks for a paint just after it, because the toolkit also draws the sash directly when it lays out.
- Keyboard in the bars: F6 and Shift+F6 (registry commands, so rebindable), since Tab must type in the editor. The menu bar is left out: F10 and Alt reach it. `ui_kit::keynav` walks the items a bar publishes for screen readers, so bars share one implementation. Bars have wxWANTS_CHARS so arrows and Tab reach them, so a bar handles them itself.
- Preview blocks: tables, code blocks and Mermaid diagrams get a hover toolbar (Copy; diagrams also zoom out/in/Fit, Copy image, Copy source; Ctrl+wheel and drag-to-pan on a diagram). Page zoom scales each pane (`#body > *`) rather than the scrolling box, and wide tables and diagrams scroll sideways. The page is not a secure context, so it has no clipboard API: text copies through a hidden textarea, and a diagram goes to the app as raw RGBA pixels (`copy-image:w:h:base64`) which the app puts on the clipboard as a bitmap.
- Markdown preview: GitHub alerts (`> [!NOTE]` and the four others) come from the parser's GFM option and are styled in the page; every heading gets a GitHub-style id (`Headings` in core's preview.rs, `-1`/`-2` for repeats; heading attributes stay off, so braces are never turned into attributes) and the page scrolls to it when an in-page link is clicked.
- Preview libraries: highlight.js 11.12 (common languages, browser build, `assets/highlight.min.js`, 129 KB) colours fenced code with a language tag, and KaTeX 0.19 (`assets/katex.min.js`, 273 KB) typesets `\$..\$` and `\$\$..\$\$` (parsed by pulldown-cmark's math option) as MathML, which the system WebView draws itself, so no fonts or stylesheet are shipped. Both load on first use like Mermaid (`need-highlight` / `need-katex`); the colours are our own tokens in preview.html, light and dark. Blocks without a language stay plain; code over 60 000 characters is not coloured.
- Picture tabs (`TabKind::Image`): Ctrl+V with only a picture on the clipboard (text wins) or opening a .png/.jpg/.gif/.bmp/.webp file opens a tab whose `content` is the file's bytes as base64, shown by `assets/imageeditor.html` in its own web view (a plain canvas editor: crop, rotate, flip, resize, pen, highlighter, arrow, rectangle, ellipse, text, pixelate, undo/redo, copy, save), so no new dependency; no ready-made Rust editor can be embedded in this shell (Satty/Swappy are Wayland-only apps, PaintFE is an egui app). The page decodes, edits and sends back a PNG (`state:<edited>:<base64>`); Rust only holds, saves and puts it on the clipboard. Pictures are always saved as PNG (a chosen .jpg becomes .png); a non-PNG file opens as an unsaved picture so Save never writes PNG bytes into a .jpg. A pasted picture reaches the page as raw RGBA, since the page has no clipboard access. `is_page()` means whiteboard or picture (no Scintilla view); `is_whiteboard()`/`is_image()` are for what only one of them needs.
- Picture editor layout follows the common screenshot editors: a left icon bar (Select, Rectangle, Ellipse, Line, Arrow, Freehand, Text, Speech bubble, Step label, Highlight, Hide/pixelate, then Crop, Rotate left/right, Flip horizontal/vertical, Resize), a top row of Save, Copy, Undo, Redo, Delete and zoom, and a properties row (fill, line colour, thickness, text size). Annotations are objects until the picture is saved, copied, cropped, rotated, flipped or resized: they can be selected, moved, resized by handles, restyled and deleted (double-click edits text), and those picture-wide operations flatten them into the picture first. After drawing one, the tool returns to Select. The page sends the app the flattened PNG, never the objects.
- Picture overlays: paste into an image page centres an original-size image above existing content, growing the canvas right/down if needed; immutable canvas references stay in undo snapshots while geometry is cloned, and only the composite raster is persisted/copied (open-page overlays remain editable).
- Picture canvas: with the Select tool and nothing selected, eight dots sit on the picture's border; dragging one grows or shrinks the canvas from that side (new area is white, shrinking crops, annotation objects keep their place on the picture). It is undoable and shows the new size while dragging. This is a canvas resize, not a scale: Resize in the left bar scales the pixels.
- Moving the picture on a bigger canvas: the editor remembers where the original picture sits (`photo`) through canvas resizes. The Centre button puts it in the middle, and dragging the background with Select (nothing selected) moves it; annotation objects move with it, so they stay in place on the picture, and the exposed area is white. Crop, rotate, flip and Resize flatten and reset it to the whole canvas.
- Tab and Shift+Tab are not shortcuts of the Indent commands, for the same reason as Del: a plain editing key stays with the focused control. The editor types at the caret and indents a multi-line selection itself. Do not bind plain editing keys as menu shortcuts.
- Del is not a shortcut of Edit > Delete: the key stays with the focused control (the editor handles it natively, the Find box edits its own text). The menu shows `Delete key` as a hint, which is not a parsable chord, so it makes no accelerator.
- The update signature covers `Note++ update <version>` plus the digest file, not the digest alone: an old genuine build served under a higher tag would otherwise pass. The private key was generated locally and is not in the repository.
- The update download addresses must start with this repository's release path, on top of the signature.
- `ring` is a direct dependency of core only for checking update signatures; it was already in the build through ureq's TLS.
- Links in the preview open in the system browser on a single click, without a confirmation, as in any browser. Only http, https and mailto; relative links do nothing, as before.
- Vault consent is per scheme and host for the session and is not saved: agreeing for https does not cover http.
- The Recycle Bin keeps going through PowerShell with the path as data, and now runs without a console window.
- The release ships Microsoft's WebView2Loader.dll beside the exe. `Scintilla.dll`, left by older builds, is deleted by the installer and the updater: the exe has Scintilla built in.
- The clean-start check in `package.ps1` runs only on a build server: run locally it would open a window.
- The preview divider's position is one share for all tabs, kept while the program runs and not saved: a tab has no width of its own, and moving it in one tab moves it in the next.
- Floating tabs: every kind of tab floats and docks, and one tab always stays in the strip (a text tab, beside a dock). A floating tab loses its pin, since it comes back last and pinned tabs come first. Each floating whiteboard or picture is a WebView2 page of its own, as the user chose over a native whiteboard (2026-11-05).
- Close All and the other "close many" commands are about the strip: a floating window is closed by the user, one at a time.
- Ctrl+Tab does nothing in a floating window: the other tabs are in the main window.
- The tab menu's old Undock is now Dock Back, for docked and floating tabs alike; Undock now means "make it a window".
- Floating windows have no parent window, so that they minimise and appear on the taskbar on their own.
- One whiteboard page and one picture page serve the dock, each kept once made: a dock holds one tab, and a page costs a WebView2 start. They stay loaded after Dock Back.
- The whiteboard's source moved from `old-src/src` to `whiteboard/`, as `old-src` is not to be extended; the build and its packages stay there for now.
- Only the icons a tree uses are saved in a whiteboard file: all twenty are in every page, and a board with no tree must not grow.
- A tree's connector lines use Excalidraw's dotted style, which is coarser than a classic tree's at this size: finer dots would mean many more shapes per row.
- The Library shows the built-in items under Excalidraw's own heading "Excalidraw Library", which has no setting to change.
- MCP: `tools/list` gives every tool whatever the level: an agent told "ask the user to choose Edit" helps more than one that cannot know the tool exists, and the level can change while it is connected.
- MCP: opening a file and switching tabs are allowed at Read only. They change what is on screen, not any file, and reading a file needs them.
- MCP: with no workspace folder an agent reaches open tabs only.
- MCP: new documents and opened files come to the front, as they do for the user; working on an existing tab does not move the user.
- MCP: a save refuses a file changed on disk since it was read, and a save to a path refuses any existing file other than the tab's own. Saving a hidden tab activates it for the moment, as Save All does.
- MCP: the copied setup is treated as a password: kept out of the clipboard history and cleared after 30 seconds.
- MCP: the default port is 47811, away from the usual development ports. If something else has it, Settings says so and the port can be changed.
- MCP: connections over the limit of 16 wait in the system's queue. Turning one away unread resets it on Windows, which a client takes for a failure.
- MCP: the commands agents can run are an allow list, not the deny list first agreed: the result today is the same, but a command added later stays out until someone has looked at it, instead of being open by default.
- MCP: commands are named by their palette text, which is already unique and is what the user sees. Commands with no palette text cannot be run.
- MCP: Edit runs the commands that change text, plus selection and bookmarks. Full adds the view, the window, tab order, pinning, a new whiteboard, and closing unchanged tabs.
- MCP: copying is out along with pasting, so that an agent never overwrites the user's clipboard. It can read documents directly.
- MCP: the families (languages, encodings) and docking and floating are not available to agents yet: families need an argument, and docking whiteboards is asynchronous.
- MCP: a whiteboard comes to the front for any agent call, also for reading, as a page only holds the tab it shows and a hidden tab's text could miss the last strokes.
- MCP: agents draw through Excalidraw's own converter in the page, not by writing the file: text is measured, and the result is what a drawn shape is.
- MCP: `whiteboard_image` exists so that an agent can check its drawing. Coordinates alone do not show overlaps.
- MCP: a tree reads as one item with its nodes, however many shapes draw it. An agent changes a tree by giving back all of it (`set_tree`).
- MCP: an arrow between shapes is a straight line. Moving a shape redraws its arrows straight, including one the user had bent.
- MCP: agents have no Undo on a whiteboard: Excalidraw does not offer one to a program. The user's Ctrl+Z takes back each agent step.
- MCP: a picture's annotations stay objects an agent can read and change, as they are for the user, until a rotate, flip, crop or resize makes them part of the picture.
- MCP: an agent's `hide` uses blocks in proportion to the area, as a fixed size left small things recognisable. Its description tells agents to cover something with a filled rectangle to remove it for good: pixelation is not redaction.
- MCP: the picture an agent sees is at most 1600 pixels on its longest side, enough to read and small enough to send. Rotating, cropping and saving work on the full picture.
- MCP: pictures are saved as PNG whatever name is given, as they are for the user.
- MCP: `imageagent.js` is a file of its own so that it can be tested without a browser, at the cost of one marker in `imageeditor.html`.
- MCP: approval goes by the name an agent gives, which it can make up. It catches an agent the user did not expect; it is not proof of identity, which the question's wording respects ("calls itself"). The token is the lock.
- MCP: the approval question defaults to No, as Enter on an unexpected dialog must not let an agent in. A Yes is remembered in the settings, a No until the server stops.
- MCP: a tool call waits up to 30 seconds for that answer on its own thread, so an agent can go straight on after a Yes. After that it is told to try again.
- MCP: Stop turns the server off and leaves it off, as a Stop an agent could undo by reconnecting would stop nothing. It is in the Tools menu and on the status bar's AI segment.
- MCP: an agent counts as connected for five minutes after its last call, as agents can think for minutes and HTTP does not say when one has gone.
- MCP: the activity log is a file in the profile and is shown as a snapshot in a read-only tab, not opened as the file: the file changes as agents work, which would raise "changed by another program" again and again. Times are UTC, as core has no time zone data.
- MCP: every call is logged, reads too: what an agent looked at is what a user wants to know afterwards.
- MCP: a refused tool call counts as an answer in the log with its reason, so the log shows what agents tried as well as what they did.
- MCP: `preview_diagram` is at Read only, as it changes nothing and moves nothing: it draws out of sight in the preview page, whether or not the pane is showing.
- MCP: a tab given to `preview_diagram` is searched for its first mermaid block, or is taken whole. An agent wanting another block gives it as text.
- MCP: a diagram for an agent is always in the light theme, so that its picture reads the same whatever the user's theme.
- MCP: a busy port is tried again every three seconds for as long as agents are on, and the failure is said once. So if two Note++ have agents on, the second takes over when the first closes.
- The main window comes back where it was left, maximised or not, as floating windows already did. A place is used only while its title bar is on a screen that exists now; otherwise the window takes at most nine tenths of the main screen's usable area, in its middle. A fixed size centred on the screen put the title bar above a 1920 by 1200 laptop at 150%.
- Floating windows follow the same rule, so a window can never open where it cannot be grabbed.
- The WinUI spike lives in `spike/winui`, its own Cargo workspace outside both product workspaces, so its preview dependencies never reach a release build or the checks; windows-reactor is pinned to an exact version.
- The main menu bar's structure lives in core::main_menu (moved from the wx app, snapshot test crates/core/tests/menus.golden); the wx shell only realizes it.
- The toolbar's buttons and order are core::toolbar; the wx shell picks the icons (Note++'s SVGs).

## The WinUI 3 migration is abandoned

Version 2.1.1 (the wx shell) stays the Windows app. The WinUI shell was dropped before release: its menu bar repeated entries on every redraw (windows-reactor 0.100.0 bug) and its tab strip and menus needed patched crates, so it could not stay on stock controls. The shared core::main_menu and core::toolbar, built along the way, stay because wx uses them.

## The close button sends Note++ to the system tray

The window's close button hides the window and leaves Note++'s icon in the tray (wx shell, wx/crates/app/src/tray.rs). A double-click on the icon, its menu's Open Note++, or a second launch brings the window back. File > Exit, the tray menu's Exit, an installing update, and the system forcing the window closed (logging off) still end the program. The session is saved before the window goes to the tray, so ending Note++ from outside loses nothing. The icon is read from the executable's own assets/app.ico (core::icon).
- Compare: differences inside a changed line come from `dissimilar` (diff-match-patch with its cleanup of coincidental matches), so phrases are marked, not single letters. Lines of a changed block are paired by likeness of their words (at least 35% alike), not by position; a pair with too little in common shows side by side without marks. The right-hand marks are green.
- Preview: the export toolbar ID is `preview-exports`, not `exports`, so the browser's named DOM globals cannot divert JSONEditor's UMD export into the toolbar element.

## The GPUI editor surface is GPUI Component's code editor

The GPUI app's hand-drawn editor canvas is gone; `EditorState`/`Editor` from gpui-kit draws, types (IME included), selects, scrolls and folds. The Rust model stays the document every command works on and owns the one undo history (the surface's Undo/Redo keys run it). `rust_editor/bridge.rs` keeps them equal: surface edits reach the model through its change event, model changes reach the surface as one replacement.
- A line break typed or pasted into a `\r\n` or `\r` document becomes the document's own break.
- Edits beyond the 8 MiB / 64 KiB line limits are taken back on the surface with the usual error.
- Overtype (Insert) is the model's: a typed character replaces the next one up to the line end.
- Note++'s tokenizer highlights through the surface's highlighter seam (no syntect or tree-sitter); its fold ranges, plus Hide Lines ranges, are the surface's fold candidates.
- Style Tokens, Mark/Find results, smart highlighting and bookmarks are surface decorations.
- The surface's own context menu is off; right-click shows the application's editor menu.
- Completion keeps Note++'s pick-list, anchored to the surface's caret.
- Column Mode no longer turns a plain drag into a rectangle; Alt+drag (the surface's) and Begin/End Select do.

## The GPUI app uses the system's file, color and font dialogs

Open, Save, Choose Folder, color and font requests open the operating system's own dialogs; only the choice list (no system equivalent) stays a GPUI Kit dialog. Message boxes were already the system's.
- Files: GPUI's own prompts (IFileOpenDialog/IFileSaveDialog, NSOpenPanel/NSSavePanel, the XDG portal). They take no filter list: Save adds the chosen filter's first extension when the name has none, and Open starts in the system's last folder.
- Windows: comdlg32's ChooseColor and ChooseFont, owned by the window, on a worker thread.
- macOS: the shared NSColorPanel and NSFontPanel in a modal session. They have no OK/Cancel, so closing answers with what they show; an unchanged value counts as cancelled.
- Linux: GTK's GtkColorChooserDialog and GtkFontChooserDialog (the GTK the preview's web view already loads), pumped between frames.
- A headless test window has no native handle, so these answer `Unsupported` in tests; the dialogs themselves are native acceptance.

## Look of the GPUI app

- Interface text size is a setting (`ui_font_size`, 8 to 24 points, default 10; Preferences > Appearance). Menus, tabs, bars and Preferences scale with it; the editor's text keeps its own size. The wx app follows the system's size and ignores it.
- The editor takes its colours from Note++'s theme through Kit's highlight theme; there is no separate palette.
- A Markdown page's tools sit below the tabs, so switching pages does not move the tabs. Toggles that are on look pressed.
- The question before closing unsaved work names the file and offers Save, Don't Save and Cancel. It stays the system's message box, which Windows draws light in dark mode too.
- On Windows the title bar follows Note++'s light or dark mode, not the system's.
- A finished background job clears its own status message; a message it reported stays.

## Controls in the GPUI app come from GPUI Kit

- Every number is Kit's stepper (`Control::Number` in Preferences, `Kind::Number(min, max)` in dialogs): buttons, Up/Down, limits, no letters. Find Characters keeps text boxes because it also takes hex.
- Preferences toggles are Kit switches; dialogs keep checkboxes, since those only act on OK.
- Password fields have Kit's eye button, so the separate "Show password" boxes are gone.
- The editor font is chosen only in the system's font picker; the box for typing a font name is gone.
- Lists, search results and long dialogs show Kit's scrollbar. Kit moves a scrollable's id, border and role into its content, so the scrolling part is a child of the framed box.
- Folder tree and side panel rows are Kit list rows with folder, file and arrow icons.

## Notepad++ shortcuts

- Defaults follow Notepad++'s own table (`Parameters.cpp`). Ctrl+P prints; Quick Open moved to Ctrl+Alt+P. Ctrl+Shift+R and Ctrl+Shift+P stay Block Uncomment and Command Palette until macros exist.
- Alt+1 to 8 and Alt+Shift+1 to 8 fold and unfold a level, Ctrl+Num 1 to 9 go to a tab, Ctrl+1 to 5 and Ctrl+Shift+1 to 5 jump to the next or previous style.
- A menu's second keys work too ("Ctrl+Z or Alt+Backspace": Alt+Backspace, Ctrl+Shift+Z, Shift+Del, Ctrl+Ins, Shift+Ins, Ctrl+PgDn, Ctrl+PgUp), until the user changes that command's shortcut.
- GPUI reads a numpad digit as the digit, so in the GPUI app Ctrl+Num 1 to 5 are Ctrl+1 to 5 (style jumps), and only Ctrl+Num 6 to 9 go to a tab. The wx app tells them apart.
- Zoom is shared by every document, as Notepad++'s view zoom is, and new documents open at it; it is kept with the settings (`zoom`) across restarts. Ctrl+wheel takes one step a notch, using Windows' lines-per-notch setting.
- In the GPUI editor: Ctrl+wheel zooms, Ctrl+click adds a caret, Ctrl+Up/Down scroll a line, Ctrl+Shift+Backspace/Delete delete to the line start/end, Alt+Home/End go to the line start/end, Alt+Shift+Up/Down add a caret above/below.
- Left out: paragraph moves (Ctrl+[ and Ctrl+] stay Kit's outdent and indent), word-part moves (Ctrl+/ and Ctrl+\), call-tip paging (Alt+Up/Down), F1 and F5.

## Personal Library is a side panel built on a shared tree component

- The owner chose a side panel over a three-pane notes app or a card grid, and asked to reuse open source before
  writing UI. No GPUI notes sidebar is reusable: Quiet.md (MIT) is a whole app whose sidebar is tied into its own
  session and design layers, Plinth is GPL-3.0, and gpui-notes has no license. GPUI Kit's tree is used instead.
- `notepp_ui_gpui::tree_panel::TreePanel` wraps Kit's tree with a header of icon actions, an optional search box, a
  status line and an empty state with one offered action. The folder tree and the Library both use it. It keeps the
  selected row across updates by id; ids come from exact paths (Debug formatting), so no two paths share one.
- The panel binds Enter to Kit's Confirm under its own context; Kit opens folders and the panel opens items. Home/End
  in the folder tree, which the old hand-drawn rows had, are not in Kit's tree and were dropped.
- The Library's separate tags field and folder list were replaced by one search box (`#word` is an exact tag) and the
  tree itself. Search runs as you type against the scanned snapshot; text typed during a scan searches when it lands.
- Not done: a draggable panel width (the 260-pixel column stays fixed) and a rendered preview of the selected note.

## Review fixes while the owner was away (2026-12-22)

- The Find panel moved out of the editor into the workbench, docked at the bottom under the tabs (owner's request).
  A "Current tab" box, on by default, switches Find/Count/Find All/Mark/Replace All to every open document tab.
  All tabs are searched in one worker job; results are applied only if every touched tab is unchanged.
- Found text stays highlighted while the Find panel has focus (Kit's `set_selection_focus`).
- The command palette is an overlay like Quick Open instead of a tab, with shortcuts right-aligned in quick-pick rows.
- Library roots keep their plain drive spelling (no `\\?\` prefix) in titles and sessions.
- Restoring sessions merged from crashed instances drops clean duplicate tabs of one file; edited copies stay.
- View > Markdown Toolbar and Personal Library show checkmarks; the folder tree's root row shows the folder name.
- Not done: Text Direction RTL/LTR (Kit has only a window-wide layout direction).

## Notepad++ Find dialog parity (2026-12-22)

- History uses a Kit drop-down button next to each Kit input, not Kit's Combobox: the combobox is a pick list, and the
  Find box must stay a free text input with Enter and incremental typing.
- Replace in Files never writes a file that changed since the search or that would not re-encode byte for byte, and
  replaces in the tab (unsaved, undoable) for files already open. It refuses to start when the search hit its limits.
  Files still respect the 8 MiB / 64 KiB-line checkpoint limits; a file that would exceed them is skipped and named.
- Mark defaults follow Notepad++: "Purge for each search" and "Bookmark line" start off.
- Menu commands now see a mouse selection: `sync_surface` also pulls the surface's selection, which sends no event.
  Before, Find, Select and Find and other menu commands acted on the last keyboard or command selection.
- Not done: Notepad++'s dialog transparency (the panel is docked) and Find in Projects (no project panels).

## Tab strip parity with the wx app (2026-12-22)

- Pin, colour, dock, undock, the close variants, compare and reveal already worked from the tab menu; the gaps were
  in the strip itself. A pinned tab shows Lucide's pin icon instead of the word "Pinned". The tab colour is a round
  swatch before the name, because Kit tabs set their own borders and the old top border never showed. Middle-click
  closes an unpinned tab, as in wx.
- Opened paths and window titles drop Windows' `\\?\` prefix (core `library::plain`), so a tab restored from an older
  session no longer shows it.
- Hovering a tab that is not selected shows its name, folder and first 12 lines (wx's preview). The chrome asks for the
  text only when the tooltip opens, so large documents cost nothing until hovered.
- Layout saves were debounced by restarting the timer on every refresh, so a docked or floating tab could go unsaved
  until a clean exit. A pending write for the same layout now stands. After a crash the recovered tabs get new
  identities, so a slot also keeps its path when that file is open only once; copies of one file still match by
  identity alone.
- Find All lists a line with several hits once (Notepad++), while the counts stay per hit.
- Kit's context menus may draw past the window; GPUI Fast keeps them on the visible screen, so they are not cut off.

## MCP tools after the tab and path changes (2026-12-22)

- Tabs keep the plain drive path from creation (`new_document`), also when restored from a session saved with a
  `\\?\` path, so `list_tabs` and `open_file` agree with the window title and an agent's path finds the open tab.
- `list_tabs` gives a readable text tab's `language`, as the wx app does.
- Pin, colour, dock and the Find panel options stay user-side: agents reach them only through `run_command`, under the
  same command policy as the wx app.

## Repository cleanup and preview releases (2026-12-22)

- Kept: `crates/core`, `crates/ui-contract`, `ui-gpui` (GPUI adapter), `wx` (wx adapter), `vendor`, `assets`,
  `whiteboard`. Removed: `old-src` (1.x Electron app), `spike/winui`, `features/` (1.x notes), `docs/winui3-plan.md`.
  Old branches are `archive/*` tags (`gpui-interface`, `native-port`, `wx-port`, `old-win-rust`, `agents-fix-list`).
- The bundled web assets are built in `whiteboard/` (`build.cjs`, a lock file with only Excalidraw, Mermaid, React and
  esbuild at the versions the old lock pinned). No dependency was added; the rest of the 1.x packages are gone.
- Only the GPUI adapter is released, for Windows, from the private repository `YogeshPraj/Note-preview`; the release
  steps run only there (`github.repository` guard). wx is built and tested on every push and never published.
- The updater reads that repository through the API with a token: `NOTEPP_UPDATE_TOKEN`, else `gh auth token`. The app
  stores no token; ureq drops `Authorization` on the redirect to GitHub's storage host. Without a token a check says
  how to sign in. Assets are `NotePP-GPUI-windows-x64.zip` (+ `.sha256`, `.sha256.sig`, same Ed25519 key) holding
  `notepp-gpui.exe`. The package, the tag and the app all use the root `Cargo.toml` version.
- Installed wx 2.x copies keep updating from the public repository's old releases; they never see preview builds.
