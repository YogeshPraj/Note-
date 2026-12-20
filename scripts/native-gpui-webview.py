"""Run the GPUI/Wry DOM probe on an inactive Win32 desktop with disposable browser data.

Build first: cargo build --locked -p notepp-gpui --example webview-probe (in ui-gpui).
This verifies native browser execution, not visual/IME/DPI/accessibility acceptance.

Native coverage, run serially in the real WebView2 preview page on the inactive desktop with disposable data:
Markdown/Mermaid SVG/highlighting/JSON rendering; whole-document PNG capture decoded by the core PNG decoder;
editable DOCX written by the app helpers with the rendered diagram embedded; WebView2 PrintToPdf to a temp file
(complete %PDF- file, one native completion, page cleanup); and the agent diagram path for one valid diagram (decoded
PNG) and one invalid diagram (Mermaid's own error). NOT covered: the print dialog, the clipboard, protected-document
confirmation dialogs, Save As, cancellation, and visual/DPI/IME/accessibility checks; the probe uses no application window.
"""
import ctypes as c
import importlib.util
import json
from pathlib import Path
import tempfile

spec = importlib.util.spec_from_file_location("native_audit", Path(__file__).with_name("native-acceptance.py"))
audit = importlib.util.module_from_spec(spec)
spec.loader.exec_module(audit)

def check_result(result, root):
    flags = {key: result.get(key) for key in ("markdown", "mermaid", "highlight", "json")}
    sizes = {key: result.get(key, {}) for key in ("png", "docx", "pdf", "diagram")}
    error = result.get("diagram_error", "")
    ok = (
        flags == {"markdown": True, "mermaid": True, "highlight": True, "json": True}
        and set(result) == set(flags) | set(sizes) | {"diagram_error"}
        and all(isinstance(sizes[k].get("bytes"), int) and sizes[k]["bytes"] > 0 for k in sizes)
        and all(sizes[k].get("width", 0) > 1 and sizes[k].get("height", 0) > 1 for k in ("png", "diagram"))
        and sizes["docx"].get("diagrams", 0) >= 1
        and isinstance(error, str) and error.startswith("Mermaid says:")
    )
    if not ok:
        raise RuntimeError(f"Unexpected native result: {result}. Evidence: {root}")


root = Path(tempfile.mkdtemp(prefix="notepp-gpui-webview-"))
desktop = audit.Desktop()
app = None
completed = False
try:
    executable = Path(__file__).resolve().parents[1] / "ui-gpui" / "target" / "debug" / "examples" / "webview-probe.exe"
    output = root / "result.json"
    app = audit.App(desktop, executable, root, [output])
    if audit.wait(app.info.process, 150000) == 258:
        for window in desktop.windows(app.info.pid):
            audit.checked(audit.post(window, 0x0010, 0, 0))
        if audit.wait(app.info.process, 10000) == 258:
            raise RuntimeError(f"Probe PID {app.info.pid} did not close; no process was terminated. Evidence: {root}")
        raise RuntimeError(f"Native browser probe timed out. Evidence: {root}")
    code = audit.w.DWORD()
    audit.checked(audit.exit_code(app.info.process, c.byref(code)))
    if code.value != 0:
        raise RuntimeError(f"Native browser probe exited with {code.value}. Evidence: {root}")
    result = json.loads(output.read_text(encoding="utf-8"))
    check_result(result, root)
    print("Native GPUI/Wry probe passed: DOM rendering, PNG, DOCX, PrintToPdf and diagram success/error paths.")
    completed = True
finally:
    if app is None or not app.alive():
        if app is not None:
            audit.checked(audit.close_handle(app.info.process))
        desktop.close()
        if completed:
            audit.remove_profile(root)
