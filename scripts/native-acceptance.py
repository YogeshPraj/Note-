"""Windows native regressions on an inactive Win32 desktop and disposable profiles.

Never switches desktops, uses the real profile, or force-terminates a process.
Build wx first, then run: python scripts\\native-acceptance.py --cycles 30 --capture
Real screen-reader, physical monitor and IME acceptance remain separate.
"""

import argparse
import ctypes as c
from ctypes import wintypes as w
import json
import os
from pathlib import Path
import re
import shutil
import struct
import subprocess
import tempfile
import time
import uuid
import zlib


def api(library, name, result, *arguments):
    function = getattr(library, name)
    function.restype = result
    function.argtypes = arguments
    return function


class Startup(c.Structure):
    _fields_ = [
        ("cb", w.DWORD), ("reserved", w.LPWSTR), ("desktop", w.LPWSTR),
        ("title", w.LPWSTR), ("x", w.DWORD), ("y", w.DWORD),
        ("width", w.DWORD), ("height", w.DWORD), ("chars_x", w.DWORD),
        ("chars_y", w.DWORD), ("fill", w.DWORD), ("flags", w.DWORD),
        ("show", w.WORD), ("reserved_size", w.WORD),
        ("reserved_bytes", c.POINTER(c.c_byte)), ("input", w.HANDLE),
        ("output", w.HANDLE), ("error", w.HANDLE),
    ]


class ProcessInfo(c.Structure):
    _fields_ = [
        ("process", w.HANDLE), ("thread", w.HANDLE),
        ("pid", w.DWORD), ("tid", w.DWORD),
    ]

class MemoryInfo(c.Structure):
    _fields_ = [("size", w.DWORD), ("faults", w.DWORD),
                *[(field, c.c_size_t) for field in ("peak_working", "working", "peak_paged", "paged",
                  "peak_nonpaged", "nonpaged", "commit", "peak_commit", "private")]]


user = c.WinDLL("user32", use_last_error=True)
kernel = c.WinDLL("kernel32", use_last_error=True)
callback = c.WINFUNCTYPE(w.BOOL, w.HWND, w.LPARAM)
create_desktop = api(user, "CreateDesktopW", w.HANDLE, w.LPCWSTR, w.LPCWSTR, c.c_void_p, w.DWORD, w.DWORD, c.c_void_p)
close_desktop = api(user, "CloseDesktop", w.BOOL, w.HANDLE)
enum_windows = api(user, "EnumDesktopWindows", w.BOOL, w.HANDLE, callback, w.LPARAM)
enum_children = api(user, "EnumChildWindows", w.BOOL, w.HWND, callback, w.LPARAM)
window_pid = api(user, "GetWindowThreadProcessId", w.DWORD, w.HWND, c.POINTER(w.DWORD))
window_text = api(user, "GetWindowTextW", c.c_int, w.HWND, w.LPWSTR, c.c_int)
window_class = api(user, "GetClassNameW", c.c_int, w.HWND, w.LPWSTR, c.c_int)
visible = api(user, "IsWindowVisible", w.BOOL, w.HWND)
post = api(user, "PostMessageW", w.BOOL, w.HWND, w.UINT, w.WPARAM, w.LPARAM)
send = api(user, "SendMessageTimeoutW", c.c_size_t, w.HWND, w.UINT, w.WPARAM, w.LPARAM, w.UINT, w.UINT, c.POINTER(c.c_size_t))
create_process = api(kernel, "CreateProcessW", w.BOOL, w.LPCWSTR, w.LPWSTR, c.c_void_p, c.c_void_p, w.BOOL, w.DWORD, c.c_void_p, w.LPCWSTR, c.POINTER(Startup), c.POINTER(ProcessInfo))
wait = api(kernel, "WaitForSingleObject", w.DWORD, w.HANDLE, w.DWORD)
exit_code = api(kernel, "GetExitCodeProcess", w.BOOL, w.HANDLE, c.POINTER(w.DWORD))
close_handle = api(kernel, "CloseHandle", w.BOOL, w.HANDLE)
process_memory = api(kernel, "K32GetProcessMemoryInfo", w.BOOL, w.HANDLE, c.POINTER(MemoryInfo), w.DWORD)


def checked(result):
    if not result:
        raise c.WinError(c.get_last_error())
    return result


def text(window, function=window_text):
    buffer = c.create_unicode_buffer(2048)
    function(window, buffer, len(buffer))
    return buffer.value


def memory(process):
    info = MemoryInfo(size=c.sizeof(MemoryInfo))
    checked(process_memory(process, c.byref(info), info.size))
    return info


class Desktop:
    def __init__(self):
        self.name = "notepp-audit-" + uuid.uuid4().hex
        self.handle = checked(create_desktop(self.name, None, None, 0, 0x00FF, None))

    def windows(self, pid):
        found = []

        @callback
        def collect(window, _):
            owner = w.DWORD()
            window_pid(window, c.byref(owner))
            if owner.value == pid:
                found.append(window)
            return True

        c.set_last_error(0)
        if not enum_windows(self.handle, collect, 0) and c.get_last_error():
            raise c.WinError(c.get_last_error())
        return found

    def close(self):
        checked(close_desktop(self.handle))


class App:
    def __init__(self, desktop, executable, root, files, profile=None):
        self.desktop = desktop
        self.root = root
        root.mkdir(parents=True, exist_ok=True)
        self.frame = None
        self.trace = root / "trace.txt"
        self.report = root / "started.txt"
        profile = profile or root / "profile"
        config = profile / "notepp"
        config.mkdir(parents=True, exist_ok=True)
        if not (config / "settings.json").exists():
            (config / "settings.json").write_text(json.dumps({"auto_update": False, "mcp_enabled": False}), encoding="utf-8")
        environment = dict(os.environ, APPDATA=str(profile), LOCALAPPDATA=str(profile / "local"),
                           USERNAME=desktop.name, USER=desktop.name, NPP_TRACE=str(self.trace),
                           NOTEPP_START_CHECK=str(self.report))
        block = c.create_unicode_buffer("\0".join(f"{key}={value}" for key, value in sorted(environment.items(), key=lambda pair: pair[0].upper())) + "\0\0")
        startup = Startup(cb=c.sizeof(Startup), desktop=desktop.name)
        command = c.create_unicode_buffer(subprocess.list2cmdline([str(executable), *map(str, files)]))
        self.info = ProcessInfo()
        checked(create_process(str(executable), command, None, None, False, 0x08000400,
                               block, str(executable.parent), c.byref(startup), c.byref(self.info)))
        checked(close_handle(self.info.thread))

    def alive(self):
        return wait(self.info.process, 0) == 258

    def ready(self):
        deadline = time.monotonic() + 90
        while time.monotonic() < deadline:
            if not self.alive():
                raise RuntimeError(f"PID {self.info.pid} exited before showing its window")
            windows = self.desktop.windows(self.info.pid)
            candidates = [window for window in windows if visible(window) and text(window).endswith(" - Note++")]
            if candidates and self.report.exists() and "window " in self.report.read_text(encoding="utf-8"):
                self.frame = candidates[0]
                return
            time.sleep(0.1)
        raise RuntimeError(f"Window startup timed out: {[(text(window), text(window, window_class)) for window in windows]}")

    def command(self, identifier):
        checked(post(self.frame, 0x0111, identifier, 0))
        time.sleep(0.25)

    def editor(self):
        found = []

        @callback
        def collect(window, _):
            if visible(window) and "scintilla" in text(window, window_class).lower():
                found.append(window)
            return True

        enum_children(self.frame, collect, 0)
        if not found:
            raise RuntimeError("The visible native Scintilla window was not found")
        return found[0]

    def finish(self):
        self.command(1007)
        if wait(self.info.process, 30_000) != 0:
            windows = [(text(window), text(window, window_class)) for window in self.desktop.windows(self.info.pid)]
            raise RuntimeError(f"PID {self.info.pid} did not close normally: {windows}")
        status = w.DWORD()
        checked(exit_code(self.info.process, c.byref(status)))
        if status.value:
            raise RuntimeError(f"PID {self.info.pid} exited with 0x{status.value:08x}")
        trace = self.trace.read_text(encoding="utf-8")
        if "shutdown: native event loop returned" not in trace:
            raise RuntimeError("Native cleanup did not return through the event loop")
        session = self.root / "profile" / "notepp" / "autosave" / "session.json"
        if not isinstance(json.loads(session.read_text(encoding="utf-8"))["tabs"], list):
            raise RuntimeError("The final recovery generation is invalid")

    def close(self):
        if self.alive() and self.frame:
            post(self.frame, 0x0111, 1007, 0)
            wait(self.info.process, 10_000)
        if self.alive():
            print(f"LEFT RUNNING: owned test PID {self.info.pid}; no force termination attempted", flush=True)
        checked(close_handle(self.info.process))


def fixtures(root):
    markdown = root / "document.md"
    markdown.write_text("# Native lifetime check\n\nText, preview, dock and floating panes.\n", encoding="utf-8")
    board = root / "drawing.excalidraw"
    board.write_text(json.dumps({"type": "excalidraw", "version": 2, "source": "native-check",
                                "elements": [], "appState": {}, "files": {}}), encoding="utf-8")
    picture = root / "picture.png"
    def chunk(kind, data):
        return struct.pack(">I", len(data)) + kind + data + struct.pack(">I", zlib.crc32(kind + data))
    picture.write_bytes(b"\x89PNG\r\n\x1a\n" + chunk(b"IHDR", struct.pack(">IIBBBBB", 1, 1, 8, 2, 0, 0, 0))
                        + chunk(b"IDAT", zlib.compress(b"\0\x40\x90\xd0")) + chunk(b"IEND", b""))
    return markdown, board, picture


def remove_profile(root):
    for _ in range(50):
        try:
            shutil.rmtree(root)
            return
        except OSError as error:
            if error.winerror not in (5, 32, 145):
                raise
            time.sleep(0.1)
    raise RuntimeError(f"Native children still hold the isolated profile: {root}")


def cycle(desktop, executable, root, index):
    root.mkdir()
    markdown, board, picture = fixtures(root)
    variant = index % 5
    files = [markdown] if variant < 2 else ([markdown, picture, board] if variant == 2 else [markdown, board, picture])
    commands = [[], [5301], [5625], [5625], [5625, 5621, 1001, 5625, 5301]][variant]
    app = App(desktop, executable, root, files)
    try:
        app.ready()
        for command in commands:
            app.command(command)
        time.sleep(2 if variant else 0.2)
        app.finish()
    finally:
        app.close()
    print(f"PASS shutdown {index + 1}: pane combination {variant}", flush=True)
    remove_profile(root)


def capture(desktop, executable, root):
    root.mkdir()
    config = root / "profile" / "notepp" / "autosave"
    config.mkdir(parents=True)
    payload = ("a" * 1023 + "\n") * 8188
    tabs = [{"name": f"capture-{index}.txt", "content": payload, "dirty": True,
             "active": index == 7} for index in range(8)]
    (config / "session.json").write_text(json.dumps({"noteppSessionVersion": 1, "tabs": tabs}), encoding="utf-8")
    app = App(desktop, executable, root, [])
    try:
        app.ready()
        editor = app.editor()
        startup_peak = memory(app.info.process).peak_commit
        deadline = time.monotonic() + 15
        worst = 0.0
        while time.monotonic() < deadline:
            checked(post(editor, 0x0102, ord("z"), 0))
            result = c.c_size_t()
            start = time.monotonic()
            checked(send(app.frame, 0, 0, 0, 2, 100, c.byref(result)))
            worst = max(worst, (time.monotonic() - start) * 1000)
            time.sleep(0.02)
        trace = app.trace.read_text(encoding="utf-8")
        samples = [float(value) for value in re.findall(r"max ([0-9.]+) ms/buffer", trace)]
        if not samples or max(samples) > 50:
            raise RuntimeError(f"Capture exceeded 50 ms per bounded buffer, or never completed: {samples}")
        saved = json.loads((config / "session.json").read_text(encoding="utf-8"))
        if not any(len(tab.get("content") or "") > len(payload) for tab in saved["tabs"]):
            raise RuntimeError("Sustained native edits did not reach a recovery generation")
        peak = memory(app.info.process).peak_commit
        app.finish()
        print(f"PASS 64 MiB-class capture under sustained edits: max {max(samples):.3f} ms/buffer; "
              f"message response {worst:.3f} ms; main-process peak commit {peak / 1024**2:.1f} MiB "
              f"(startup peak {startup_peak / 1024**2:.1f} MiB)", flush=True)
    finally:
        app.close()
    remove_profile(root)


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--exe", type=Path, default=Path(__file__).resolve().parents[1] / "wx" / "target" / "debug" / "notepp-wx.exe")
    parser.add_argument("--cycles", type=int, default=30)
    parser.add_argument("--capture", action="store_true")
    args = parser.parse_args()
    executable = args.exe.resolve(strict=True)
    root = Path(tempfile.mkdtemp(prefix="notepp-native-audit-")).resolve()
    desktop = Desktop()
    print(f"Inactive desktop: {desktop.name}; disposable profiles: {root}", flush=True)
    try:
        for index in range(args.cycles):
            cycle(desktop, executable, root / f"cycle-{index:03}", index)
        if args.capture:
            capture(desktop, executable, root / "capture")
        remove_profile(root)
    except Exception:
        print(f"FAILED; isolated evidence retained at {root}", flush=True)
        raise
    finally:
        desktop.close()


if __name__ == "__main__":
    main()
