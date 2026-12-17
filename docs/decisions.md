# Decisions — GPUI development

- The owner designated this branch a clean GPUI/Rust development line, with no Scintilla/Lexilla engine, wxWidgets shell or fallback; `main` stays unchanged until proper acceptance.
- The approved cleanup backs up uncommitted legacy work outside the repository before deleting old shells, vendors, scratch implementations and release wiring.
- The extracted RSCode editor is the default and only editor; the former opt-in and integration-probe launch modes are removed.
- Portable core logic, shared assets and the whiteboard engine remain for incremental ports; missing app features are explicitly unavailable rather than routed through an old host.
- RSCode stays pinned to `623e146de5002d5ba16e8b206a4f43382ddbd668`; retain Apache-2.0/MIT notices and modification provenance.
- The owner approved first-checkpoint limits of 8 MiB per file and 64 KiB of UTF-8 per line.
- Existing whiteboard/preview dependencies are relocated without version upgrades; asset generation no longer depends on an obsolete desktop app.
- Core <- GPUI is the current dependency direction; native services are confined to adapters and all live edits use the extracted model.
- Use GPUI Kit theme tokens and ready-made controls. Keep functions at most 60 lines, Rust files at most 400 lines, typed errors and zero strict-Clippy warnings.
- CI is development-check-only. Packaging, installation, automatic publication and merging to main require separate approval after native/feature/data-loss/performance acceptance.
- Pin Windows GNU Rust 1.100.0 for local/CI consistency with the application's minimum version; the owner approved behavior-preserving core fixes for the compiler's new Clippy warnings.
