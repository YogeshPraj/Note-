# GPUI application and Kit adapter

This independent workspace implements the shared `notepp-ui-contract` ports using GPUI Kit 1.0.
The adapter does not import the editor, native wx kit or core. The separate `app` member composes the
adapter and portable core into an actual native editor; it does not switch the shipping wx application.

From this directory, with the GNU Rust/MinGW environment used by the main worktree:

```text
cargo run --locked -p notepp-gpui
cargo run --locked -p notepp-gpui -- path-to-document.md
cargo run --locked --example gallery
cargo test --locked
cargo clippy --locked --all-targets -- -D warnings
```

`notepp-gpui` is the application. `gallery` is only a component demo, not an editor.
The application uses `app/target/review-profile` for its own preferences and recovery, never the real
wx profile. The gallery owns only example data and reads neither profile.
Startup centers the application within the primary display's logical work area, reserving space for the
native titlebar/borders and taskbar. Small or offset displays do not inherit an oversized default window.
On Linux/macOS use the native host toolchain (`cargo +stable ...`) and the native build prerequisites
required by GPUI Kit's platform backend. Those platforms still need build and native acceptance.

## Application scope

The application has real document tabs, native Rust text editing/IME input, undo/redo, registry menus and
effective shortcuts, file open/save/save-as/save-all, guarded close, find/replace, portable text tools,
Personal Library, a command palette and editor/theme preferences. File and recovery IO runs off-thread.
Preferences persist toolbar, tab-bar and status-bar visibility. Hidden bars keep their data and are excluded
from keyboard focus; tab shortcuts still work. Recovery failures temporarily show the status bar even when
hidden. The native title follows the selected document's path and dirty state, or the selected auxiliary page.
Mixed line endings and encoding baselines are retained; changed external destinations are not overwritten
silently. Cancellation cannot turn a committed write into a failed save.

The extracted Rust text model is authoritative; its upstream license and notice are retained under
`app/src/rust_editor`. There is no wx/Scintilla fallback in the GPUI executable. Checkpoint limits remain
8 MiB per document and 64 KiB per UTF-8 line. Recovery admits at most 64 MiB of text plus conflict baselines.
Final exit must checkpoint successfully, or explicitly confirm leaving an unreadable prior recovery untouched.

**View > Live Preview** now hosts the retained Markdown/HTML/Mermaid/JSON engine through approved Wry 0.58.2,
alongside the authoritative editor. Rendering and named asset reads run on workers; IPC is bound to the current
document/revision. JSON edits are undoable and cannot modify a read-only, switched or stale document.
Preview scrolling follows into the editor, and JSON node navigation rejects late worker results.
Native browser surfaces hide for Kit menus, owner-modal dialogs and busy/inactive documents.
Remote image requests are off by default; changing the preference recreates the browser with the new policy.
Raw HTML stays in a non-scriptable sandbox. Browser failures are reported; close/reopen retries initialization.
Library-loading failures can be retried with Refresh.

The browser data lives inside the isolated review profile. Windows needs the WebView2 runtime; macOS uses
WKWebView. Linux/X11 additionally needs GTK 3 and WebKitGTK 4.1 development/runtime libraries; the direct GTK
dependency initializes and pumps Wry's required GTK loop. Native Wayland is not supported.
Development resource loading uses the repository's retained assets; distribution packaging is not implemented.

This is not full shipping feature parity. Original-feature restoration is integrated into the additive app;
see [the audit](../docs/audit.md) for verified implementation and remaining acceptance work.
Unsupported document formats are refused explicitly rather than opened as editable text.
macOS/Linux clipboard publication and full builds, and native IME/DPI/accessibility acceptance, remain outstanding.

### Native browser probe

From this workspace, build `cargo build --locked -p notepp-gpui --example webview-probe`.
From the repository root, run `python -B scripts\native-gpui-webview.py` on Windows. It launches on an inactive
desktop, uses disposable browser data, verifies actual Markdown/Mermaid/highlight/JSON DOM, PNG/DOCX/PDF
export and diagram success/error output, and exits
normally. It never switches desktops or forcibly terminates a process. This is runtime/DOM evidence, not
visual, focus, IME, DPI or accessibility acceptance.

## Composition

Windows backend 0.1.23 is vendored with its license intact for a scoped redraw correction: requesting an
already-pending frame must also wake the worker, which may have skipped a hidden/background window after
consuming the earlier wake. Frames still coalesce per window; no polling timer or foreground workaround is
added. The actual portable request module is tested through the adapter's `frame_request` integration target,
using the existing dependency graph's `parking_lot` as a test-only direct dependency.

Create `GpuiContext { window, app }` on the UI thread. Each control constructor returns its render
entity and a typed weak port: retain the entity in the parent and use the port for shared capabilities.
Handles reject the wrong owner window and released entities. Keep one `GpuiWindow` lifecycle owner per
window; clones share its guarded close path and dialog state. `GpuiWindow::callback` bridges shared
callbacks back into that window on a later UI turn and requires an explicit failure callback.

Buttons, text inputs, checkboxes and virtual lists use real Kit components. A single list click selects;
Enter or double-click activates. Checkboxes expose `Toggle` and `Action` (read `checked` after activation).
Programmatic toggle focus delegates through a non-tab-stop scope to Kit's own checkbox focus handle.
Disabled lists retain their live state but render disabled, non-focusable Kit rows using GPUI virtualization;
neither mouse nor keyboard interaction changes their selection while disabled.
`theme::apply` maps the existing palette and logical typography into Kit's semantic theme; it does not
multiply the shared physical scale or promise pixel-identical rendering.

The adapter modules cover the shared presentation boundary:

- `forms`: all form control kinds, retained values, change/apply/cancel and validation.
- `settings`: headings, toggles, numbers, text, choices, dropdowns, buttons and typed native extensions.
- `chrome`: tabs, toolbar/menu commands, headers, status segments, notices and popup menus.
- `quick_pick`: the shared ranking/navigation behavior with Kit input and virtual results.

Settings use Kit's `Settings`/`SettingsState`, `SettingPage`, `SettingGroup`, `SettingItem` and `SettingField`
for searchable, resizable, responsive navigation and grouped layout. Nested page titles retain their full
parent path. The adapter retains live Kit controls and typed validation/vetoes instead of converting integer
settings through floating-point fields. Kit sidebar keys move focus; Enter activates the focused page.
Replacement pages retain the selected ID and invalidate stale custom reports without losing state observation.

Document tabs already use Kit `TabBar`/`Tab`, and status regions now use Kit `StatusBar` theme tokens.
Menus use scrollable Kit `PopupMenu` instances with Kit-owned pointer/arrow/submenu/dismissal handling.
The thin command/mnemonic/swatch wrapper remains owner-specific: Kit's `AppMenuBar` reads global app menus,
which cannot directly replace independently configured main/floating-window menus or their native-surface guards.
- `progress`: snapshot-driven progress and cancellation, independently of a worker's committed outcome.
- `GpuiWindow`: guarded lifetime, native visibility/minimized/maximized state, enablement and an accessible
  name independent of the visible title. Native FFI is confined to the platform modules.

`GpuiDialogs` serializes prompts across the application because GPUI's native path chooser is app-scoped.
Messages and folder selection use native prompts; filtered open/save, choice, color and font selection
use owner-modal Kit controls. Completion is deferred for safe callback re-entry: cancellation is distinct
from failure, owner destruction completes `Detached`, and late replies cannot complete twice.

File pickers preserve the initial directory/name/filter, multiple selections and the selected save filter.
Filters accept full filename `*`/`?` patterns, not just extensions; brackets are literal and `*.*` includes
extensionless files. Matching is ASCII-case-insensitive on Windows and case-sensitive elsewhere.
Directory scanning and path validation run off the UI thread, retain exact native paths, and expose errors.
Cancel closes immediately and suppresses late worker results. Save selection requires explicit confirmation
before returning an existing destination; the picker itself never creates or overwrites a file.
Color selection requires opacity because the shared result is RGB. Font families load off-thread and sizes
must be positive whole numbers of points.

Native window services target Windows, macOS and X11/XWayland. Native Wayland is not enabled by this workspace;
an unsupported handle/protocol reports `UiError::Unsupported`, never invented state or app-wide hide behavior.
Headless test windows have no OS handle and deliberately report unsupported native state/visibility operations.
On macOS/X11, enablement gates GPUI client pointer/keyboard/IME input, not window-manager decorations or foreign
embedded views. Nonactivating X11 show requires the window manager's advertised EWMH support.

The presentation adapter is complete; the additive editor application is a separate, incomplete migration.
Other retained-engine integrations and shipping backend selection remain separate work. The shipping wx application is unchanged.
Windows headless tests and native builds do not establish macOS/Linux builds or native
IME, DPI, accessibility and platform acceptance.
The isolated native API expressions and dependency features also type-check against genuine
`aarch64-apple-darwin` and `x86_64-unknown-linux-gnu` targets; this is not a full GPUI build or native link/run.

## Stable compiler compatibility

The latest published Kit graph uses two unstable standard-library APIs. Licensed sources are preserved
under `vendor`, and patches apply only to this workspace:

- `gpui-pre-macros` 0.3.16: replace one `trim_prefix(' ')` with equivalent stable `strip_prefix`.
- `gpui-fast` 0.1.23: replace `std::mem::DropGuard` with the already-transitive `scopeguard` 1.2 guard.
  The value, cleanup callback, dereferencing and always-run/unwind cleanup behavior are preserved.
  Small engine capability extensions also support independent window accessibility naming and reversible
  window input enablement where the published public API is insufficient.

These are workspace-scoped source patches, not a nightly/bootstrap switch or registry-cache modification.
Recheck and remove them when upstream provides the stable compiler and capability APIs.
