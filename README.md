<div align="center">

# Note++

### A fast, developer-focused text editor

*Written in Rust on the Scintilla editing engine. Familiar, quick editing, with live previews, a whiteboard, encrypted files, an HTTP scratchpad and a Bitwarden-backed password inserter built in. Now for Windows, macOS and Linux.*

[![Latest release](https://img.shields.io/github/v/release/YogeshPraj/Note-?label=latest&color=2563eb)](https://github.com/YogeshPraj/Note-/releases/latest)
[![Downloads](https://img.shields.io/github/downloads/YogeshPraj/Note-/total?label=downloads&color=16a34a)](https://github.com/YogeshPraj/Note-/releases)
[![Latest downloads](https://img.shields.io/github/downloads/YogeshPraj/Note-/latest/total?label=latest%20downloads&color=16a34a)](https://github.com/YogeshPraj/Note-/releases/latest)
[![Build](https://img.shields.io/github/actions/workflow/status/YogeshPraj/Note-/build.yml?label=build)](https://github.com/YogeshPraj/Note-/actions/workflows/build.yml)
[![License](https://img.shields.io/badge/license-MIT-green.svg)](#license)

[**Download**](#download) • [Features](#features) • [Build from source](#build-from-source) • [Releases](#releases) • [Report a bug](https://github.com/YogeshPraj/Note-/issues/new?labels=bug&title=%5BBug%5D%20) • [Request a feature](https://github.com/YogeshPraj/Note-/issues/new?labels=enhancement&title=%5BFeature%5D%20)

</div>

---

## Screenshots

<table>
  <tr>
    <td width="50%"><a href="docs/screenshots/markdown-mermaid.png"><img src="docs/screenshots/markdown-mermaid.png" alt="Markdown with a Mermaid diagram, previewed live beside the editor"></a><br><sub><b>Markdown + Mermaid</b>: live preview that scrolls with the editor.</sub></td>
    <td width="50%"><a href="docs/screenshots/json-preview.png"><img src="docs/screenshots/json-preview.png" alt="JSON text beside its editable tree view"></a><br><sub><b>JSON</b>: an editable tree view next to the text.</sub></td>
  </tr>
  <tr>
    <td width="50%"><a href="docs/screenshots/editing.png"><img src="docs/screenshots/editing.png" alt="Rust source with syntax highlighting, code folding and the minimap"></a><br><sub><b>Editing</b>: syntax highlighting, folding, line numbers and a minimap.</sub></td>
    <td width="50%"><a href="docs/screenshots/whiteboard.png"><img src="docs/screenshots/whiteboard.png" alt="A whiteboard tab with a hand-drawn flow chart"></a><br><sub><b>Whiteboard</b>: sketch in a tab; it is saved with your session.</sub></td>
  </tr>
</table>

## About

> **Status:** the next Note++ is a GPUI adapter (`ui-gpui/`) over the same portable core. It is in private preview: its
> releases are published to a private repository and only its owner can download and update them. The wxWidgets 2.x
> releases below stay available here until the GPUI app is made public.

**Note++ 2.0** is a native desktop editor: quick to start, light on memory, and familiar from the first minute. The editing core is [Scintilla](https://www.scintilla.org/) with [Lexilla](https://www.scintilla.org/Lexilla.html) lexers, kept separate from the platform layer (`crates/core` is portable; one wxWidgets shell in `wx/` targets Windows, macOS and Linux behind a `Platform` trait). Menus, tabs and dialogs are native, with previews, the whiteboard and the compare view in the system WebView.

**Platforms:** Windows 10/11 (64-bit), macOS (Apple Silicon) and Linux (64-bit). Windows is the tested, supported build. The macOS and Linux builds are new in 2.0.2 and **experimental**: they are built from the same code but have had far less testing, so expect rough edges and please [report them](https://github.com/YogeshPraj/Note-/issues/new).

Version 2.0 replaces the earlier 1.x line. It keeps the same data folder (`%APPDATA%\notepp`), so open tabs, unsaved text, settings and the encryption profile carry over on the first start.

## Download

| Platform | Download | Status |
|---|---|---|
| **Windows 10/11** (64-bit) | [Installer (`NotePP-Setup-<version>.exe`)](https://github.com/YogeshPraj/Note-/releases/latest) · [Portable zip](https://github.com/YogeshPraj/Note-/releases/latest/download/NotePP-windows-x64.zip) | Supported |
| **macOS** 11+ (Apple Silicon) | [`NotePP-macos-arm64.zip`](https://github.com/YogeshPraj/Note-/releases/latest/download/NotePP-macos-arm64.zip) | Experimental |
| **Linux** (x86-64, GTK 3) | [`NotePP-linux-x64.tar.gz`](https://github.com/YogeshPraj/Note-/releases/latest/download/NotePP-linux-x64.tar.gz) | Experimental |

All files are on the [latest release page](https://github.com/YogeshPraj/Note-/releases/latest), each with a `.sha256` checksum. The macOS and Linux files are attached after their build finishes; if one is missing from a release, that build failed, and you can [build from source](#build-from-source) instead. Intel Macs and Linux on ARM have no download yet.

## Features

### Editing
- Multi-tab editing with syntax highlighting for dozens of languages (Language menu), code folding, bookmarks, word wrap, minimap, indent guides and whitespace/EOL symbols.
- Find, Replace, Mark and Find in Files with a results panel; incremental search; regular expressions.
- Encodings the traditional way: *Encode in* / *Convert to*, ANSI code pages, UTF-8 (with or without BOM), UTF-16; line endings (CRLF / LF / CR).
- Sessions: tabs and unsaved text survive restarts and crashes; Load / Save Session; Recent Files.
- Familiar default shortcuts, a **Shortcut Mapper**, a **Style Configurator** with built-in themes (Monokai, Dracula, Solarized and more), light and dark mode, and an editor for the right-click menu.
- Command Palette (`Ctrl+Shift+P`), Quick Open (`Ctrl+P`), Print Preview, Page Setup, distraction-free mode.
- Tabs you can pin and colour, with Close All / Close Others / Reveal in File Tree / Copy Full Path from the right-click menu.
- Folder as Workspace tree with a one-click close button.
- **JWT decoding**: when a text pad holds only a JSON Web Token (bare, or as `Bearer <token>` / `Authorization: Bearer <token>`), the preview pane shows its header, payload, claims with readable times, and whether it has expired. It is decoded locally and the signature is not verified.
- **Favourites**: mark a tab or a file as a favourite (*Tab: Add / Remove Favourite*) and reach it from the *Favourites* menu. A favourite tab with no file yet keeps its text across restarts, and one you save becomes a favourite file.
- **Word documents**: **Save As** a Markdown file as `.docx` (headings, bold, italic, strikethrough, code, links, lists, quotes, rules and tables), or open a `.docx` and it appears as Markdown in a new tab you can save as `.md`. The Word file is never overwritten, and pictures, colours, fonts and page layout are left out. It is done locally, with no Word needed.
- **Quick Notes**: a private, offline notebook kept as one Markdown file, `brain\quick-notes.md`, with a heading per day. Capture a thought from anywhere in Note++ (`Ctrl+Alt+N`), send the selected text to it, open today's note, search it (`Ctrl+Alt+Y`), show it in a side panel, open its folder or export it, all from the *Quick Notes* menu. AI agents can read it (see below).
- **Pictures**: copy an image anywhere and press `Ctrl+V` in a text tab: it opens in a new tab with an icon bar on the left (select, rectangle, ellipse, line, arrow, freehand, text, speech bubble, numbered step label, highlight, hide by pixelating, crop, rotate, flip, resize). Paste again in that picture tab (or use **Edit > Paste**) to merge another image as a movable overlay at original size; the canvas grows if needed. Overlays and annotations can be moved, resized or deleted with undo/redo; Save and Copy output the merged picture while keeping its objects editable in the open tab. Most picture files open the same way (PNG, JPEG, GIF, BMP, WebP, AVIF, TIFF, ICO, TGA, QOI and more). **Save** writes a picture back in its own type; **Save As** offers PNG, JPEG, WebP, AVIF, GIF, BMP, TIFF and others, preselecting the file's own type. Saving an edited JPEG or AVIF re-encodes it, so it loses a little quality each time.

### Previews
- **Markdown** and **HTML** live preview (`Ctrl+Shift+V`), with Mermaid diagrams rendered inside Markdown, syntax-coloured code blocks, math (`$x^2$` and `$$…$$`), GitHub alerts (`> [!NOTE]`), heading anchors, and Copy buttons on tables, code and diagrams (diagrams also zoom and copy as a picture).
- **Markdown preview exports**: **Export > PDF / DOCX / PNG** saves a separate copy of the complete document; **Copy > Clipboard / As Image** copies formatted content or the full preview image. PDF preserves selectable text and needs installed Edge, Chrome or Chromium (run headlessly with a temporary profile). DOCX keeps editable text and embeds images and rendered Mermaid diagrams. PNG/image copies use a single image, limited to 64 million pixels and 32767 pixels per side; blocked or cross-origin images that cannot be captured produce an error rather than disappearing.
- **JSON** tree view and editor; **Mermaid** (`.mmd`) diagram preview.
- **Log Follow** mode for `.log` / `.out` / `.err`: live tail with level filters (ERROR / WARN / INFO / DEBUG), text or regex search, stack traces kept with their line.

### Tools
- **Compare**: two files, or a file against the clipboard, with a side-by-side diff.
- **Whiteboard**: a hand-drawn canvas (Excalidraw) in its own tab; saved as JSON. Agents can fill it offline: `whiteboard_guide` and `draw_elements` take the same element format as Excalidraw's own MCP server (labelled shapes, arrows joined to shapes, `delete` and `cameraUpdate` entries), and `add_mermaid` draws Mermaid text, with flowcharts and sequence diagrams as editable shapes and other types (class, state, ER, pie, ...) as one picture. Note++ never runs or calls Excalidraw's server; an agent can use that one next to Note++'s if you want it.
- **Encrypted pad**: per-file AES-256-GCM encryption with a password and a recovery key.
- **HTTP scratchpad**: write requests in a `.http` file and send them with `Ctrl+Enter`.
- **AI agents (MCP)**: turn on *Settings > AI Agents* and an agent such as Claude Code connects to the running Note++ to list, read, search, edit and save your documents and run Note++'s own text commands, draw on a whiteboard (shapes, joined arrows, Agent trees, Mermaid diagrams, or a whole drawing in [Excalidraw MCP](https://github.com/excalidraw/excalidraw-mcp)'s element format), annotate and edit pictures, search and read Quick Notes, check Mermaid diagrams, and look at the result, each change one undo step. Off by default, Read only until you choose more, on this computer only, with a token. You are asked before a new agent can work and before one can use an encrypted document; the status bar shows who is connected, with Stop and an activity log. Passwords and the clipboard stay out of reach.
- **Passwords**: insert secrets from your Bitwarden vault (through the official Bitwarden CLI) without copying them to the clipboard.
- Text tools: hashes (MD5, SHA-1, SHA-256, ...), Base64, case conversion, sort, line operations.

### Updates
- **Windows updates itself.** A few seconds after start (and every few hours) Note++ checks GitHub for a newer release, downloads it in the background and says so in the status bar: it is installed the next time you start Note++, with your tabs and any files you opened still there. A green toolbar notice lets you install it right away instead. Updates are signed: a download is used only when its signature and SHA-256 check out. Turn it off under *Settings > General* or *? > Update Automatically*. macOS and Linux builds do not update themselves; *Check for Updates* opens the releases page.

## Install

### Windows

Download **`NotePP-Setup-<version>.exe`** from [Releases](https://github.com/YogeshPraj/Note-/releases/latest) and run it. It installs for the current user (no administrator rights needed), adds Start-menu and desktop shortcuts, lists Note++ under *Open with* and adds *Edit with Note++* to the Explorer menu. An installed 1.x release is replaced automatically.

Prefer no installer? `NotePP-windows-x64.zip` is the same app as a plain folder: unzip it anywhere and run `notepp.exe`.

Requires Windows 10 or 11 (64-bit) with the WebView2 runtime, which ships with Windows 11 and current Windows 10. Data is kept in `%APPDATA%\notepp`.

### macOS (experimental)

Unzip `NotePP-macos-arm64.zip` and drag **Note++.app** to Applications. The app is not signed or notarised, so macOS will refuse the first start: right-click the app and choose *Open*, or run `xattr -dr com.apple.quarantine /Applications/Note++.app`. Data is kept in `~/.config/notepp`.

### Linux (experimental)

```sh
tar xzf NotePP-linux-x64.tar.gz
./NotePP/notepp
```

Needs GTK 3 and WebKitGTK 4.1 (Ubuntu/Debian: `sudo apt install libgtk-3-0 libwebkit2gtk-4.1-0`). Previews and the whiteboard need WebKitGTK. Data is kept in `~/.config/notepp`.

Updates: Windows installs update themselves (see Updates above). On macOS and Linux, *Check for Updates* opens the releases page.

## Build from source

The portable core (`crates/core`) builds and tests anywhere: `cargo test`. Two adapters sit on it, each a separate Cargo
workspace: the GPUI adapter in `ui-gpui/` (the one released) and the wxWidgets adapter in `wx/` (built and tested, not
released; wxWidgets itself is built from source the first time, 10 to 20 minutes, then cached).

First, on every system, fetch the web assets the repository does not store (Node.js 18+; Mermaid and Excalidraw are built in `whiteboard/`):

```sh
node scripts/setup-assets.js
```

**Windows**: [Rust](https://rustup.rs/) with the `stable-x86_64-pc-windows-gnu` toolchain (pinned in `rust-toolchain.toml`), MinGW-w64 with the UCRT runtime including CMake and Ninja (`winget install BrechtSanders.WinLibs.POSIX.UCRT`), and LLVM for `libclang`. See [`wx/README.md`](wx/README.md) for the environment variables.

```powershell
cd ui-gpui; cargo run -p notepp-gpui   # the GPUI adapter (from the repository root)
cd wx; cargo run -p notepp-wx          # the wxWidgets adapter (from the repository root)
```

**Linux and macOS**: `RUSTUP_TOOLCHAIN=stable` overrides the Windows toolchain pinned in the repository. The packages each adapter needs are listed in [`build.yml`](.github/workflows/build.yml) (the `gpui` job for `ui-gpui/`) and [`wx/README.md`](wx/README.md).

Native crashes on Windows are written to `%APPDATA%\notepp\crash.log`.

## Releases

Every push and pull request builds and tests the core and both adapters ([`build.yml`](.github/workflows/build.yml)). Only the GPUI adapter is released, for Windows, and only from the private preview repository: a tag `vX.Y.Z` there that matches the version in `Cargo.toml` publishes `NotePP-GPUI-Setup-X.Y.Z.exe` (installer) and `NotePP-GPUI-windows-x64.zip` with its `.sha256` and `.sha256.sig` (what the in-app updater downloads). The updater reads that repository with a GitHub token: `NOTEPP_UPDATE_TOKEN`, or the sign-in of the GitHub CLI (`gh auth login`).

To build the Windows files locally (after the setup above):

```powershell
powershell -File scripts\package-gpui.ps1   # builds dist\NotePP-GPUI
powershell -File scripts\release.ps1        # dist\release\NotePP-GPUI-windows-x64.zip + .sha256
```

## Project layout

```
crates/core/        portable logic (its own crate): tabs, sessions, encodings, search, crypto, updater
crates/ui-contract/ the toolkit-neutral chrome, form and menu data both adapters draw
ui-gpui/            the GPUI adapter, the app that is released (its own workspace)
wx/                 the wxWidgets adapter, built and tested but not released (see wx/README.md)
vendor/             patched GPUI Fast and wxdragon-sys glue
assets/             icons, preview pages, bundled Mermaid / jsoneditor / whiteboard
whiteboard/         the Excalidraw whiteboard page and the build of the bundled web assets
installer/          the NSIS installer scripts and their sidebar image
scripts/            asset setup, package, release and installer scripts, CI checks
```

Gotchas worth knowing when working on the editor core:
- `SCI_SETPROPERTY` (e.g. `fold`) is forwarded to the lexer; set it *after* `SCI_SETILEXER` or it is dropped.
- Lexilla lexers number their styles independently, so each language needs its own palette.

## Security

- The executable only loads DLLs from `System32` and its own folder.
- Document previews do not fetch images from the web unless you turn that on in the settings.
- Updates are downloaded over HTTPS and must carry a valid Ed25519 signature made with the release key, plus a matching SHA-256 checksum, before they are unpacked. The program itself is not Authenticode-signed, so Windows SmartScreen can still warn on first install.
- Encrypted files use AES-256-GCM with keys derived from your password (PBKDF2); unsaved text of an encrypted tab is never written to the session file as plain text.

If you find a vulnerability, please open a private security advisory on GitHub rather than a public issue.

## License

MIT. Scintilla and Lexilla are by Neil Hodgson and are used under the HPND license. The whiteboard's tree icons are [Tabler Icons](https://tabler.io/icons) (MIT, `whiteboard/tree/LICENSE-tabler-icons`). The preview also bundles [highlight.js](https://highlightjs.org/) (BSD-3-Clause), [KaTeX](https://katex.org/) (MIT), [Mermaid](https://mermaid.js.org/) (MIT) and [JSON Editor](https://github.com/josdejong/jsoneditor) (Apache-2.0).

---

<div align="center">

Created by [**Yogesh Prajapati**](https://github.com/YogeshPraj)

[Report a bug](https://github.com/YogeshPraj/Note-/issues) • [Request a feature](https://github.com/YogeshPraj/Note-/issues) • [Releases](https://github.com/YogeshPraj/Note-/releases)

</div>
