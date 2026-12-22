# UX Guidelines

## Reference
Behavior follows long-established editor conventions; visuals follow Windows Fluent guidelines (clean, flat, generous spacing).

## Principles
1. Keyboard first: every action has a command, every command can be bound to a key. Default shortcuts follow Notepad++ (see decisions.md, "Notepad++ shortcuts"), including Ctrl+wheel zoom and Ctrl+click for another caret.
2. Never block the UI: anything that can take >100 ms runs in the background with a progress indicator and is cancelable.
3. No data loss: unsaved changes are always confirmed; crash recovery / session restore for open tabs.
4. Predictable: same action looks and behaves the same everywhere (one component per pattern).
5. Accessible: visible focus ring, full keyboard navigation in dialogs, minimum contrast 4.5:1 for text.
6. Scales: correct at 100%-200% DPI; layout never relies on fixed pixel sizes outside theme tokens.

## Layout
- Spacing only from the scale: 2 / 4 / 8 / 12 / 16 / 24 (`Theme::spacing`, scaled by `Theme::px`).
- Dialogs: title, content, buttons right-aligned; primary action rightmost; Esc cancels, Enter confirms.
- Status bar: line/col, selection length, encoding, line endings, language, zoom (clickable to change).

## Feedback
- Errors: non-blocking toast for recoverable errors; dialog only when user decision is required.
- Crash recovery failures name their cause, remain in the status bar and retry automatically. Repeated identical notices are throttled to once per minute; success clears the warning. A recovery-budget failure keeps the previous copy and asks the user to save the affected document.
- Startup reports damaged/unreadable recovery files and offers the preceding valid generation. Entries that cannot be restored remain retained; opening the disk file does not discard unsaved recovery content.
- Saves check encoding and perform conversion, encryption and IO on progress workers. Cancel/failure before commit preserves the destination and document state; cancellation after atomic commit cannot undo a successful save.
- Destructive actions (close unsaved, replace all): confirmation, and undoable where possible.
- Empty states: explain what to do next (e.g. "No results for 'foo'. Try regex mode?").

## Personal library

- **View > Personal Library** opens or closes a side panel under the folder tree, also available in the command
  palette. Notes open in normal editor tabs; the panel is not restored as a document.
- **Choose Folder** remembers the selected root in preferences. Opening the panel again scans that root. With no
  folder chosen, the panel says so and offers Choose Folder; no folder is chosen or created without the user's action.
- Notes show by title, grouped under their folders, with up to three of their tags. Folders start open; the panel
  remembers which ones you closed until another root is chosen.
- One search box filters as you type. Every word must appear across titles, relative paths and content; words that
  start with `#` are exact tags, so `#rust` does not match `#rusty`.
- Click a note, or press Enter on it, to open it. Arrow keys move through the tree and open or close folders. The Library
  does not own a second editor or create/rename/delete notes.
- Scans and searches run on a cancellable worker with progress in the panel; Cancel replaces the header buttons while
  one runs. Failed or cancelled operations never display partial results as success. Refresh clears previous results
  rather than silently retaining stale content.
- Use **Refresh** after saves or external edits. The Library has no automatic watcher or persistent content index.
- Document Save/Print/edit commands do not operate on the panel, and it cannot dock or float.

## Additive GPUI application

- Startup uses centered logical work-area bounds with room for the native titlebar/borders and taskbar,
  including small and offset displays. Background startup must redraw after recovery without requiring
  foreground activation to replace the disabled restoring screen.
- Preferences can hide the toolbar, tab bar and status bar without closing documents or removing shortcuts.
  Hiding a focused bar returns focus to the editor; hidden controls cannot be reached through bar navigation.
- A recovery failure overrides hidden status-bar preference until recovery resumes, so the warning stays visible.
- The native title shows the selected document's path (or untitled name), with `*` for unsaved changes.
  Auxiliary tabs show their page title. Saving or undoing to the savepoint removes the unsaved marker.
- **View > Live Preview** shows retained Markdown, HTML, Mermaid and JSON content beside the editor.
  Coalesced worker snapshots follow edits; stale browser messages never change a different document.
  JSON tree edits and fixes are undoable and respect read-only state. Scrolling follows into the editor;
  JSON node selection is discarded if its worker finishes after the document changes.
- Kit menus appear above the native preview, picture editor and whiteboard without blanking their content
  when native popup hosting is available. If native popup hosting is unavailable or disabled, the in-window
  menu still hides native content to prevent it covering the menu. Dialogs and document operations retain
  their independent native-content guards.
  Pressing inside the whiteboard or picture editor dismisses its owner window's open application menu,
  including submenus, without restoring old GPUI focus or consuming the page's pointer interaction.
  Remote image requests require the explicit preference; changing it restarts the isolated browser.
  Raw HTML scripts are disabled. Initialization/loading failures are visible errors, not a fallback editor;
  close/reopen retries initialization and Refresh retries failed libraries.
- Original menus/toolbars, Markdown export/copy, image/whiteboard tabs and additional original workflows are
  under integration. Export/Copy dropdowns reuse the owner-bound Kit popup at measured toolbar bounds.
- F6 and Shift+F6 cycle through visible editor/tool/tab/status areas; hidden bars are skipped.
- Interface text size (Preferences > Appearance, 8 to 24 points) scales the GPUI menus, tabs, bars and Preferences.
- The GPUI command toolbar uses Kit Toolbar layout with short, centred group separators; its controls scale with
  the interface text size, and toggles that are on look pressed. Narrow windows wrap controls instead of clipping them. Registry labels and effective shortcuts remain in accessible names and tooltips.
  File-operation cancellation stays in progress UI and on its effective shortcut, not a permanent toolbar button.
- Markdown formatting controls appear only when the selected editor's language is Markdown and the
  toolbar preference is enabled. They sit below the tabs, so switching pages does not move the tabs. They use Kit's Lucide icons rather than long text labels; Export/Copy
  retain their measured dropdown anchors. Plain untitled documents no longer show disabled Markdown tools.
- Preferences use Kit's searchable, resizable settings layout with grouped controls and full nested page paths.
  Kit sidebar navigation moves keyboard focus; Enter activates the page. Search can change the visible page
  without resetting accepted values or invalid numeric drafts. Rebuilding preferences keeps the selected page ID.
- The status bar uses Kit's semantic status colours and layout; clickable encoding/EOL/zoom actions and F6
  focus behavior are unchanged. Long menus use Kit scrolling instead of extending beyond the window.
- Shared forms align nearby label/input rectangles into left-to-right rows; enclosing group rectangles become
  compact headings rather than blank space. Content scrolls independently of the confirmation buttons.
- Settings toggles, numbers, dropdowns and action buttons sit beside their labels on wide pages; Kit stacks
  them when the settings content area is at most 480 logical pixels wide. Number boxes with step buttons are 136 pixels,
  dropdowns at most 240 and text fields at most 360, leaving longer text and custom editors on their own row.
  Choices and colour/shortcut/context-menu action rows wrap.
  Shortcut and context-menu selections use Kit ListItem rows. Long list text truncates visually but retains
  its full accessible name.
- Find, Replace, Find in Files, Mark and Incremental search keep visible field labels and wrapping mode/action
  rows. The panel scrolls within half the viewport height, leaving space for the editor. Escape closes it;
  palette navigation and Escape take precedence over application shortcuts while their filter is focused.
- Replace pairs the pattern and replacement; Find in Files pairs the folder and filters below the pattern.
  Related fields share a row when two 240-pixel field bases fit, otherwise stack without losing drafts.
  Case, word, regex and wrap options remain immediately visible. Advanced options disclose newline matching,
  extended escapes, backward direction and selection scope. Collapsing never resets their values; an active
  count warns when hidden options still apply, and the Kit disclosure button exposes its expanded state.
- The Find panel is docked along the bottom of the window, under every tab, not inside one document; switching tabs
  keeps it open. While it has the keyboard, the document still draws its selection, so a found match stays visible.
- "Current tab" (on by default) limits Find, Count, Find All, Mark and Replace All to the selected tab. Off, they cover
  every open document tab: Find Next goes on into the next tab, results list each tab's name, and Replace All changes
  nothing unless every tab is unchanged since the search (each tab undoes its own replacements). Replace (one match)
  always acts in the selected tab. Read-only tabs are skipped and counted.
- Notepad++ Find dialog parity: opening Find puts one line of selected text in the Find box. Find and Replace each
  have a drop-down of the last 10 terms (kept with the settings), and Replace / Find in Files have a swap button.
- Find in Files has Replace in Files (asks first; files open in a tab change in the tab and stay unsaved and undoable;
  other files are written only if unchanged since the search and re-encoded byte for byte; cancel stops between
  files), "Follow current doc." and `!\folder` exclusions in Filters.
- Mark has "Bookmark line", "Purge for each search" (off: marks add up until Clear Marks) and Copy Marked Text.
  Incremental has "Highlight all" and shows the match count.
- The result list groups the latest search by file (each group folds) with earlier searches folded below it. Its
  right-click menu has Copy, Copy Pathnames, Find in These Results, Open All, Collapse/Expand All, Clear All and
  Purge for Every Search.
- The command palette is a popup over the editor, like Quick Open, not a tab; each command's shortcut sits right-aligned.
- The folder tree and Personal Library share one tree panel component (GPUI Kit's tree with a header, optional search
  and empty state), in a 260-pixel column capped at 30% of the window; when both are open they split it.
  Labelled text/tag filters wrap independently; lists keep their own scrolling and Enter/double-click activation.
  This prioritises note titles over folder names rather than shrinking two equal columns to unreadable widths.
- Quick Open and Windows pickers stay within the workbench with consistent padding and a labelled filter.
  Side panes are capped at 30% of the workbench width each. Status controls remain 24 pixels high within
  a 28-pixel bar; separators are short rather than full-height.
- File/font pickers name their fields for assistive technology. Worker and picker status is announced once;
  errors use alert semantics. Progress Cancel is naturally sized and right-aligned. Native preview/media
  failures occupy a separate padded error row instead of competing with a full-size host surface.
- Native close-to-tray must not destroy the window; File > Exit still follows unsaved-document and recovery guards.
- Integrated feature checks and native platform acceptance are still required; source integration is not acceptance.
- These behaviors apply to the additive GPUI executable, not a shipping-backend switch or full parity claim.

### Restored editing and document tools

- **Column Editor** offers text or repeated decimal/hexadecimal/octal/binary numbers, increments and optional
  leading zeros. It changes the original selection as one undoable action; a changed target must reopen the form.
- Style Tokens mark/copy/jump through whole words or selected text; markers follow edits. The Minimap shares the
  editor's authoritative model, indicates the visible region and supports click/drag navigation.
- Style Configurator applies default text/background, gutter text/background and function/property colours to
  existing and newly opened editors; switching themes resolves that theme's overrides without changing document text.
- Summary and Paste Special retain the original command behavior. Binary copy/paste preserves NULs rather than
  treating the payload as terminated text; failed clipboard publication never removes a cut selection.
- Compare opens the original side-by-side HTML report as a readonly auxiliary tab, not another editable document.
  It hides under dialogs/menus and cannot be saved, docked, floated or restored as document content.
- Closing or moving a picture/whiteboard waits for its latest scene. A failed flush/release keeps the tab/window
  open with an error; saving an older snapshot never discards newer edits.
- Password entry is masked unless explicitly shown. Windows idle lock uses the configured timeout and activity
  in owned main/floating/dialog windows; zero disables the timer.
- RTL/LTR paragraph direction remains unavailable until the toolkit supports correct shaping and caret mapping.
  String reversal is not a substitute. Native visual/IME/DPI and platform feature acceptance remain separate.

## Markdown preview export

- The main Markdown formatting toolbar has **Export** (PDF, DOCX, PNG) and **Copy** (Clipboard, As Image) dropdowns after the formatting buttons. These use themed native menus with registered commands and effective shortcuts, and work even when the preview is closed. The preview header retains zoom, maximise, refresh, close and export progress/Cancel, not duplicate export/copy controls.
- On a Markdown document, **File > Save As** also offers PDF, DOCX and PNG in its file-type dropdown. These use the same preview exports without a second save dialog, opening the preview if needed. Ordinary Markdown/text destinations still save and rename the document normally; export destinations leave its filename and unsaved state unchanged.
- Exports use the complete document, not the visible scroll area, and never rename or change the Markdown tab. A document changed during capture must be exported again.
- PDF is selectable-text output from the existing embedded web view, including its rendered diagrams and font support; no separately installed browser is required. Print layout excludes preview controls and scrolling/zoom, and lets tables flow across pages. DOCX has editable text plus embedded images/diagrams. Clipboard copies HTML with plain text; As Image copies a bitmap.
- Capturing shows status and Cancel; file conversion/writing runs with progress and cancellation. Missing images, invalid diagrams, cross-origin capture restrictions and oversized images are errors, not partial success. Protected content needs confirmation before copying/exporting.
- Cancelling PDF export prevents the destination from being written. Native printing may finish internally before its temporary files and frozen print snapshot are released; another capture waits for that completion.

## Picture paste

- Ctrl+W reaches the application's configured command (Close Tab by default), including while editing an image textbox. Pending image edits are sent first, so closing still checks unsaved changes.
- Ctrl+V or Edit > Paste in a picture tab adds the clipboard picture above the existing image in the same tab, including docked and floating panes. Textbox paste remains ordinary text paste.
- The new image retains its original pixel size, centred on a canvas that grows when necessary. It stays selectable, movable, resizable and removable, with undo/redo including canvas growth.
- Save and Copy use the merged picture without removing the editable overlay in the open tab. Clipboard images pasted into text tabs still open a new picture tab; clipboard text still takes precedence.
- Loading pictures, malformed pixels and oversized merged canvases produce an error without inserting a partial image.

## Theming
- Light and dark themes required for every screen and component.
- Syntax colors come from the theme palette, never hard-coded in language definitions.

## Where the code stands against these rules

These are the target. Known gaps (see `docs/audit.md` for the full list):

| Rule | State |
|---|---|
| Docked tab | Tab menu > Dock > Left, Right, Top or Bottom shows that tab, whatever its kind in its own editor pane, with a draggable splitter; Undock puts it back. One tab at a time; a whiteboard cannot be docked. While docked, each pane has a header with its file name: the current pane has an accent line and the other is dimmed, the docked one has a `dock` badge and a close mark that undocks, and a line under a tab in the strip marks the tab in the other pane. F8 or a click on a pane or its header moves between them. The pane, its side and the split survive a restart. |
| Floating tab | Tab menu > Dock > Undock makes the tab a window of its own, whatever its kind, with the usual title-bar buttons and a Dock Back button in the bar under them. Several can float. Closing the window closes the document, asking first if it has unsaved changes. Dock Back puts it last in the tab strip. The Window menu lists floating documents and brings them forward. Find, the status bar and the preview stay in the main window. |
| Tree on the whiteboard | The whiteboard's Library has Agent and Tree. Each is a compact tree of real shapes: right-click a row for Add child, Add sibling, Change icon, Rename, Move up, Move down and Delete; double-click renames; the box beside a row folds it. New rows take an icon from their name. Right-clicking anywhere else gives the usual menu. |
| Keyboard first | Commands are in one registry with default shortcuts; the shortcut mapper edits them. Alt+letter and F10 open the menus, also while a web page has the keyboard. F6 and Shift+F6 move through the editor, toolbar, tabs and status bar (Tab types in the editor, so it cannot leave it). Inside a bar: Left, Right, Home, End move, Enter or Space presses, Tab goes on, Esc returns to the editor. |
| Never block the UI | Find in Files, the Quick Open listing, tree folder reads, session encryption/writing, hashing, save encoding/conversion/encryption/IO and all file reads run off the UI thread, with progress and Stop/Cancel where they can take long. Editor-owned capture/adoption stays on it. Recovery captures one buffer per turn, with 8 MiB per-buffer/64 MiB aggregate budgets and one writer. Posted clock ticks prevent continuous typing from starving recovery. The Windows native 64 MiB-class sustained-edit test measured 7.188 ms maximum per buffer and 63 ms message response; this is not a hardware-independent frame-time guarantee or total-process memory cap. |
| Accessible | Contrast of text on every theme background is tested. The custom-painted bars (menu, tool, tab, status) show their items to screen readers and can be pressed through them (`ui_kit::a11y`, MSAA, Windows only). The Settings page list takes the keyboard: Up, Down, Home, End, with a focus ring. A ring shows where the keyboard is in a bar, only while it is there. |
| Scales | Windows uses PerMonitorV2 with per-window event/construction metrics, native control/sizer/font rescaling, per-view editor margins and owner-scaled toast reflow. Independent floating windows retain their own scale. GTK/Cocoa use logical coordinates. Model tests cover independent 100%/150%/200% margins; real mixed-monitor crispness, hit testing, caret/IME and dialog acceptance is still required. `NOTEPP_UI_SCALE` is a process-wide layout test override, not physical monitor acceptance. |
| Toasts | `ui_kit::toast`: errors that need no answer and update results show bottom-right; up to three stack, each goes after 5 s (info) or 10 s (error) or on a click. They follow owner moves/resizes, respect the status-bar inset and hide with the owner. Only before startup completes do errors fall back to a message box. Errors inside a modal flow stay in that flow. View: Notification History is a rebindable palette command showing the last 50 notices in a read-only text tab. Visible errors publish native Windows MSAA, GTK ATK or Cocoa announcements without requesting focus. Isolated Windows tests verify placement, minimize/restore, focus retention, throttling and history; actual screen-reader announcement and non-Windows acceptance remain required. |
| Dark mode | Custom components and stock controls follow the theme, and so do messages and questions (`ui_kit::message_box`). The system pickers (open/save, folder, colour, font) and the progress window stay light. |
| Editor syntax colours | The editor's palette lives in `core` (`sci.rs`, `settings.rs`); the theme's `Syntax` tokens are for the kit's own surfaces. |
