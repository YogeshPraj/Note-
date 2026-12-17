---
description: Native services and future WebView hosting in the GPUI-only development application.
applyTo: "gpui/src/platform/**/*.rs"
---

# GPUI native services

- The extracted Rust model and GPUI canvas own editing. Do not restore a native editor child or alternate host.
- Keep unsafe confined to explicitly allowed FFI modules, with checked errors and owned-resource cleanup.
- Use `HasWindowHandle::window_handle(window)` explicitly: GPUI's inherent method returns an unrelated handle type.
- Clipboard publication must succeed before cut removes text; failure leaves source/undo unchanged.
- Embed Common Controls v6 resources in Windows GNU binaries and tests: GPUI imports `TaskDialogIndirect`.
- GPUI Kit's native popup host requires DirectComposition. Do not disable it or introduce topmost popup workarounds.
- Defer synthetic keystrokes/native callback deliveries to avoid re-entering borrowed GPUI entities.
- Future WebViews use confined local asset protocols, worker reads and queued callback delivery. Wry IPC does not
  accept a `file:///` request URI; validate the actual mapped URI.
- Verify visible rendering, focus, selection, IME and mixed-DPI behavior on an isolated virtual desktop.
  Accessibility nodes and unit tests are not native acceptance. Never steal focus/mouse or use the real profile.
