"""Failure-path acceptance on the same inactive desktop/disposable-profile harness.

Run after building wx: python scripts\\native-reliability.py
No real profile, foreground interaction or force termination.
"""

import ctypes as c
from ctypes import wintypes as w
import importlib
import json
from pathlib import Path
import tempfile
import time
import sys

sys.dont_write_bytecode = True
n = importlib.import_module("native-acceptance")
get_id = n.api(n.user, "GetDlgCtrlID", c.c_int, w.HWND)
move = n.api(n.user, "SetWindowPos", w.BOOL, w.HWND, w.HWND, c.c_int, c.c_int, c.c_int, c.c_int, w.UINT)
rect = n.api(n.user, "GetWindowRect", w.BOOL, w.HWND, c.POINTER(w.RECT))
open_file = n.api(n.kernel, "CreateFileW", w.HANDLE, w.LPCWSTR, w.DWORD, w.DWORD, c.c_void_p, w.DWORD, w.DWORD, w.HANDLE)


class GuiInfo(c.Structure):
    _fields_ = [("size", w.DWORD), ("flags", w.DWORD),
                ("active", w.HWND), ("focus", w.HWND), ("capture", w.HWND),
                ("menu", w.HWND), ("move", w.HWND), ("caret", w.HWND), ("area", w.RECT)]


gui_info = n.api(n.user, "GetGUIThreadInfo", w.BOOL, w.DWORD, c.POINTER(GuiInfo))
current_thread = n.api(n.kernel, "GetCurrentThreadId", w.DWORD)
thread_desktop = n.api(n.user, "GetThreadDesktop", w.HANDLE, w.DWORD)
attach_desktop = n.api(n.user, "SetThreadDesktop", w.BOOL, w.HANDLE)


def until(check, description, timeout=30):
    deadline = time.monotonic() + timeout
    while time.monotonic() < deadline:
        value = check()
        if value:
            return value
        time.sleep(0.05)
    raise RuntimeError(f"Timed out: {description}")


def children(window):
    found = []

    @n.callback
    def collect(child, _):
        found.append(child)
        return True

    n.enum_children(window, collect, 0)
    return found


def dialog(app, fragment, button):
    def find():
        for window in app.desktop.windows(app.info.pid):
            controls = children(window)
            label = "\n".join(n.text(child) for child in controls)
            choices = [child for child in controls if n.text(child).replace("&", "") == button and n.visible(child)]
            if fragment in label and choices:
                return window, choices[0]
        return None

    window, control = until(find, f"dialog containing {fragment!r}, button {button!r}")
    n.checked(n.post(window, 0x0111, get_id(control) & 0xFFFF, control))
    time.sleep(0.15)


def seed(root, content="preserved checkpoint", broken=False):
    config = root / "profile" / "notepp" / "autosave"
    config.mkdir(parents=True)
    saved = {"noteppSessionVersion": 1, "tabs": [{"name": "retained.txt", "content": content, "dirty": True, "active": True}]}
    path = config / "session.json"
    path.write_text('{"tabs":[' if broken else json.dumps(saved), encoding="utf-8")
    if broken:
        (config / "session.json.bak").write_text(json.dumps(saved), encoding="utf-8")
    return path


def session(root):
    return json.loads((root / "profile" / "notepp" / "autosave" / "session.json").read_text(encoding="utf-8"))


def handoff(desktop, executable, root):
    primary = n.App(desktop, executable, root, [])
    sender = None
    try:
        primary.ready()
        document = root / "open with spaces \u65e5.txt"
        document.write_text("native hand-off payload", encoding="utf-8")
        sender = n.App(desktop, executable, root / "sender", [document], root / "profile")
        if n.wait(sender.info.process, 30_000) != 0:
            raise RuntimeError("The second process did not finish its hand-off")
        code = w.DWORD()
        n.checked(n.exit_code(sender.info.process, c.byref(code)))
        if code.value:
            raise RuntimeError(f"The second process failed: {code.value}")
        until(lambda: document.name in n.text(primary.frame), "primary opening the handed-off Unicode path")
        primary.finish()
        tabs = [tab for tab in session(root)["tabs"] if tab.get("filePath") and Path(tab["filePath"]).samefile(document)]
        if len(tabs) != 1:
            raise RuntimeError(f"The request was lost or duplicated: {tabs}")
        print("PASS native two-process Unicode hand-off", flush=True)
    finally:
        if sender:
            sender.close()
        primary.close()
    n.remove_profile(root)


def backup(desktop, executable, root):
    path = seed(root, broken=True)
    original = path.read_bytes()
    app = n.App(desktop, executable, root, [])
    try:
        dialog(app, "Cannot restore", "OK")
        dialog(app, "previous recovery generation", "Yes")
        app.ready()
        app.finish()
        if not any(tab.get("content") == "preserved checkpoint" for tab in session(root)["tabs"]):
            raise RuntimeError("The explicitly selected backup was not recovered")
        archives = list(path.parent.glob("session.json.bad.*"))
        if not archives or any(copy.read_bytes() != original for copy in archives):
            raise RuntimeError("The damaged original was not preserved unchanged")
        print("PASS native damaged-primary warning, explicit backup choice and preservation", flush=True)
    finally:
        app.close()
    n.remove_profile(root)

def denied_restore(desktop, executable, root):
    path = seed(root)
    original = path.read_bytes()
    locked = open_file(str(path), 0x80000000, 0, None, 3, 0, None)
    if locked == c.c_void_p(-1).value:
        raise c.WinError(c.get_last_error())
    app = n.App(desktop, executable, root, [])
    try:
        dialog(app, "Cannot restore", "OK")
        app.ready()
        n.checked(n.post(app.editor(), 0x0102, ord("z"), 0))
        until(lambda: app.trace.exists() and "Crash recovery is unavailable:" in app.trace.read_text(encoding="utf-8"),
              "failed checkpoint while the primary is unreadable", 25)
        n.checked(n.close_handle(locked))
        locked = None
        if path.read_bytes() != original:
            raise RuntimeError("The unreadable primary was replaced")
        app.finish()
        if path.with_suffix(".json.bak").read_bytes() != original:
            raise RuntimeError("The recovered primary was not retained as a valid preceding generation")
        print("PASS native sharing-denied startup warning and checkpoint preservation", flush=True)
    finally:
        if locked is not None:
            n.checked(n.close_handle(locked))
        app.close()
    n.remove_profile(root)


def close_cancel(desktop, executable, root):
    payload = ("a" * 1023 + "\n") * 8192
    path = seed(root, payload)
    original = path.read_bytes()
    app = n.App(desktop, executable, root, [])
    try:
        app.ready()
        editor = app.editor()
        n.checked(n.post(editor, 0x0102, ord("z"), 0))
        app.command(1007)
        dialog(app, "cannot be kept", "No")
        if not app.alive() or path.read_bytes() != original:
            raise RuntimeError("Cancelling unsafe close lost the window or previous checkpoint")
        n.checked(n.post(editor, 0x0100, 8, 1))
        n.checked(n.post(editor, 0x0101, 8, 1))
        app.finish()
        if not any(tab.get("content") == payload for tab in session(root)["tabs"]):
            raise RuntimeError("Cancelled close did not restore editing and preserve the original document")
        print("PASS native recovery-budget close warning, Cancel, edit protection restoration and retry", flush=True)
    finally:
        app.close()
    n.remove_profile(root)


def migration(desktop, executable, root):
    legacy = root / "profile" / "notepp-native"
    legacy.mkdir(parents=True)
    (legacy / "settings.json").write_text(json.dumps({"font": "Consolas", "tab_width": 8}), encoding="utf-8")
    menu = "1001\n1002\n"
    (legacy / "contextmenu.txt").write_text(menu, encoding="utf-8")
    config = root / "profile" / "notepp"
    config.mkdir()
    (config / "settings.json").write_text(json.dumps({"auto_update": False, "mcp_enabled": False, "tab_width": 2}), encoding="utf-8")
    app = n.App(desktop, executable, root, [])
    try:
        app.ready()
        app.finish()
        settings = json.loads((config / "settings.json").read_text(encoding="utf-8"))
        if settings["tab_width"] != 2 or settings["font"] != "Consolas":
            raise RuntimeError("Legacy migration overwrote configured preferences or missed absent ones")
        if not (config / ".native-imported").exists() or (config / "contextmenu.txt").read_text(encoding="utf-8") != menu:
            raise RuntimeError("The required migration files were not committed")
        print("PASS native isolated legacy import preserving configured preferences", flush=True)
    finally:
        app.close()
    n.remove_profile(root)


def bounds(window):
    area = w.RECT()
    n.checked(rect(window, c.byref(area)))
    return area.left, area.top, area.right, area.bottom


def focus(app):
    info = GuiInfo(size=c.sizeof(GuiInfo))
    previous = n.checked(thread_desktop(current_thread()))
    n.checked(attach_desktop(app.desktop.handle))
    try:
        n.checked(gui_info(app.info.tid, c.byref(info)))
    finally:
        n.checked(attach_desktop(previous))
    return info.focus


def notice_geometry(app, toast):
    old = bounds(app.frame)
    before = bounds(toast)
    n.checked(move(app.frame, None, old[0] + 31, old[1] + 23, old[2] - old[0] + 120, old[3] - old[1] + 80, 0x0014))
    until(lambda: bounds(toast) != before, "toast repositioning")
    after, owner = bounds(toast), bounds(app.frame)
    if (old[2] - before[2], old[3] - before[3]) != (owner[2] - after[2], owner[3] - after[3]):
        raise RuntimeError("The visible notice lost its owner corner/status inset")
    n.checked(n.post(app.frame, 0x0112, 0xF020, 0))
    until(lambda: not n.visible(toast), "notice hiding with minimized owner")
    time.sleep(0.15)
    n.checked(n.post(app.frame, 0x0112, 0xF120, 0))
    until(lambda: n.visible(toast), "notice returning with restored owner")


def write_failure(desktop, executable, root):
    path = seed(root)
    original = path.read_bytes()
    app = n.App(desktop, executable, root, [])
    locked = None
    try:
        app.ready()
        before = focus(app)
        if not before:
            raise RuntimeError("No native keyboard focus to verify on the isolated desktop")
        locked = open_file(str(path), 0x80000000, 0, None, 3, 0, None)
        if locked == c.c_void_p(-1).value:
            raise c.WinError(c.get_last_error())
        n.checked(n.post(app.editor(), 0x0102, ord("z"), 0))
        def toast():
            return next((window for window in desktop.windows(app.info.pid)
                         if n.visible(window) and n.text(window).startswith("Crash recovery is unavailable:")), None)
        alert = until(toast, "the native recovery failure notice", 25)
        if focus(app) != before:
            raise RuntimeError("The error notice stole keyboard focus")
        notice_geometry(app, alert)
        until(lambda: app.trace.read_text(encoding="utf-8").count("Crash recovery is unavailable:") >= 2, "automatic failed-write retry", 25)
        app.command(9003)
        until(lambda: "Notifications" in n.text(app.frame), "notification history opening")
        n.checked(n.close_handle(locked))
        locked = None
        if path.read_bytes() != original:
            raise RuntimeError("The failed recovery write changed the previous checkpoint")
        until(lambda: any(n.visible(window) and n.text(window) == "Crash recovery is available again."
                          for window in desktop.windows(app.info.pid)), "recovery availability after storage recovers", 25)
        app.finish()
        tabs = session(root)["tabs"]
        history = "\n".join(tab.get("content") or "" for tab in tabs if tab.get("name") == "Notifications")
        if history.count("Crash recovery is unavailable:") != 1:
            raise RuntimeError(f"Repeated identical failures were not throttled in notification history: {history!r}")
        if not any("z" in (tab.get("content") or "") for tab in tabs if tab.get("name") == "retained.txt"):
            raise RuntimeError("Recovered storage did not persist the edited document")
        print("PASS native failure/retry/throttle/recovery; toast move/resize/minimize and focus; notification history", flush=True)
    finally:
        if locked is not None and locked != c.c_void_p(-1).value:
            n.checked(n.close_handle(locked))
        app.close()
    n.remove_profile(root)


def main():
    root = Path(tempfile.mkdtemp(prefix="notepp-native-reliability-")).resolve()
    desktop = n.Desktop()
    executable = Path(__file__).resolve().parents[1] / "wx" / "target" / "debug" / "notepp-wx.exe"
    print(f"Inactive desktop: {desktop.name}; disposable profiles: {root}", flush=True)
    try:
        for test in (handoff, backup, denied_restore, close_cancel, migration, write_failure):
            test(desktop, executable, root / test.__name__)
        n.remove_profile(root)
    except Exception:
        print(f"FAILED; isolated evidence retained at {root}", flush=True)
        raise
    finally:
        desktop.close()


if __name__ == "__main__":
    main()
