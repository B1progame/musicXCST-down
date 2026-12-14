from __future__ import annotations

import os
import argparse
import re
import shutil
import subprocess
import sys
import tempfile
import time
import zipfile
import threading
from pathlib import Path
from typing import Callable


Log = Callable[[str], None]
APP_NAME = "MusicXCST Downloader"


def format_progress(percent: int) -> str:
    percent = max(0, min(100, int(percent)))
    filled = round(percent / 10)
    return f"[{'#' * filled}{'-' * (10 - filled)}] {percent}%"


def progress_from_log(message: str) -> int:
    """Extract progress only from formatted progress lines, never destination paths."""
    if not message.startswith(("Extracting [", "Installing [")):
        return 4
    match = re.search(r"(\d+)%$", message)
    return int(match.group(1)) if match else 4


def _safe_extract(payload: Path, staging: Path, log: Log) -> Path:
    root = staging / APP_NAME
    with zipfile.ZipFile(payload) as archive:
        members = archive.infolist()
        if not members:
            raise RuntimeError("Installer payload is empty.")
        last_percent = -1
        for index, member in enumerate(members, start=1):
            relative = Path(member.filename)
            if relative.is_absolute() or ".." in relative.parts:
                raise RuntimeError("Installer payload contains an unsafe path.")
            if not relative.parts or relative.parts[0] != APP_NAME:
                raise RuntimeError("Installer payload has an unexpected root folder.")
            destination = staging / relative
            if member.is_dir():
                destination.mkdir(parents=True, exist_ok=True)
                continue
            destination.parent.mkdir(parents=True, exist_ok=True)
            with archive.open(member) as source, destination.open("wb") as target:
                shutil.copyfileobj(source, target)
            percent = round(index / len(members) * 100)
            if percent != last_percent and (percent % 5 == 0 or percent == 100):
                log(f"Extracting {format_progress(percent)}")
                last_percent = percent
    if not (root / f"{APP_NAME}.exe").exists():
        raise RuntimeError("Installer payload does not contain the application executable.")
    log(f"Payload extracted: {len(members)} files")
    return root


def _copy_with_progress(source: Path, target: Path, log: Log) -> None:
    files = [path for path in source.rglob("*") if path.is_file()]
    last_percent = -1
    for index, source_file in enumerate(files, start=1):
        destination = target / source_file.relative_to(source)
        destination.parent.mkdir(parents=True, exist_ok=True)
        last_error = None
        for attempt in range(12):
            try:
                shutil.copy2(source_file, destination)
                last_error = None
                break
            except PermissionError as exc:
                last_error = exc
                time.sleep(0.5)
        if last_error is not None:
            raise last_error
        percent = round(index / len(files) * 100)
        if percent != last_percent and (percent % 5 == 0 or percent == 100):
            log(f"Installing {format_progress(percent)}")
            last_percent = percent


def _remove_stale_runtime(app_root: Path, target: Path, log: Log) -> None:
    """Drop the old Python runtime folder when the new payload (the Rust edition) does not use it."""
    stale = target / "_internal"
    if stale.is_dir() and not (app_root / "_internal").exists():
        log("Removing the old Python runtime...")
        shutil.rmtree(stale, ignore_errors=True)


def install_payload(payload: Path, target: Path, log: Log = print) -> Path:
    """Install the staged app without touching %APPDATA% settings or history."""
    payload = Path(payload).resolve()
    target = Path(target).resolve()
    if not payload.is_file():
        raise FileNotFoundError(f"Payload not found: {payload}")
    target.parent.mkdir(parents=True, exist_ok=True)
    with tempfile.TemporaryDirectory(prefix="musicxcst-installer-") as temp_dir:
        staging = Path(temp_dir)
        app_root = _safe_extract(payload, staging, log)
        log(f"Installing to {target}")
        _remove_stale_runtime(app_root, target, log)
        _copy_with_progress(app_root, target, log)
    log("Application files installed.")
    return target


def _payload_path() -> Path:
    bundle_root = Path(getattr(sys, "_MEIPASS", Path(__file__).parent))
    return bundle_root / "payload.zip"


def _icon_path() -> Path:
    bundle_root = Path(getattr(sys, "_MEIPASS", Path(__file__).parent))
    return bundle_root / "icon.ico"


def _install_target() -> Path:
    local_app_data = Path(os.environ.get("LOCALAPPDATA") or Path.home() / "AppData" / "Local")
    return local_app_data / "Programs" / APP_NAME


def _process_is_running(pid: int) -> bool:
    if pid <= 0:
        return False
    if os.name == "nt":
        import ctypes
        from ctypes import wintypes

        # Process handles are pointer-sized. Declare the WinAPI signatures so
        # ctypes does not truncate them to its default 32-bit integer type on
        # 64-bit Windows. Wait on the process's signaled state, not just whether
        # its process object can be opened.
        kernel32 = ctypes.WinDLL("kernel32", use_last_error=True)
        kernel32.OpenProcess.argtypes = (wintypes.DWORD, wintypes.BOOL, wintypes.DWORD)
        kernel32.OpenProcess.restype = wintypes.HANDLE
        kernel32.WaitForSingleObject.argtypes = (wintypes.HANDLE, wintypes.DWORD)
        kernel32.WaitForSingleObject.restype = wintypes.DWORD
        kernel32.CloseHandle.argtypes = (wintypes.HANDLE,)
        kernel32.CloseHandle.restype = wintypes.BOOL
        synchronize = 0x00100000
        handle = kernel32.OpenProcess(synchronize, False, pid)
        if not handle:
            return False
        try:
            wait_timeout = 0x00000102
            wait_failed = 0xFFFFFFFF
            result = kernel32.WaitForSingleObject(handle, 0)
            if result == wait_failed:
                return True
            return result == wait_timeout
        finally:
            kernel32.CloseHandle(handle)
    try:
        os.kill(pid, 0)
    except OSError:
        return False
    return True


def wait_for_process_exit(pid: int, log: Log = print, timeout: float = 45.0) -> None:
    """Wait for the previous app process to release files before copying."""
    if not _process_is_running(pid):
        return
    log("Closing the previous version...")
    deadline = time.monotonic() + timeout
    while _process_is_running(pid) and time.monotonic() < deadline:
        time.sleep(0.25)
    if _process_is_running(pid):
        raise RuntimeError("The previous application is still running. Close it and retry the update.")


def _mix(a, b, t):
    t = max(0.0, min(1.0, t))
    return tuple(round(a[i] + (b[i] - a[i]) * t) for i in range(3))


def _hex(c):
    return "#%02x%02x%02x" % tuple(int(v) for v in c)


def _hex_to_rgb(value):
    value = value.lstrip("#")
    return tuple(int(value[i:i + 2], 16) for i in (0, 2, 4))


class VisualInstaller:
    """Frameless installer window: gradient Circular progress ring, live equalizer, success burst."""

    W, H = 560, 580
    BG = (18, 19, 21)
    TRACK = (42, 43, 49)
    TEXT = "#f2f3f5"
    MUTED = "#9a9da6"
    DIM = "#6b6e78"
    ACCENT_A = (255, 107, 94)
    ACCENT_B = (255, 176, 107)
    GOOD = (87, 227, 137)
    BAD = (255, 92, 98)
    CENTER = (280, 262)
    RADIUS = 118
    SEGMENTS = 90

    def __init__(self):
        import math
        import random
        import tkinter as tk

        self.tk, self.math, self.random = tk, math, random
        self.root = tk.Tk()
        self.root.title(f"{APP_NAME} Update")
        self.root.overrideredirect(True)
        self.root.configure(bg=_hex(self.BG))
        screen_w, screen_h = self.root.winfo_screenwidth(), self.root.winfo_screenheight()
        self.root.geometry(f"{self.W}x{self.H}+{(screen_w - self.W) // 2}+{(screen_h - self.H) // 2}")
        self.root.attributes("-topmost", True)
        self.root.attributes("-alpha", 0.0)
        self.root.protocol("WM_DELETE_WINDOW", lambda: None)
        self.canvas = tk.Canvas(self.root, width=self.W, height=self.H, bg=_hex(self.BG), highlightthickness=0, bd=0)
        self.canvas.pack()
        self._round_corners()

        self.target = 0.0
        self.shown = 0.0
        self.status = "Preparing update..."
        self.detail = "Your settings and downloads are kept"
        self.mode = "run"
        self.t0 = 0.0
        self.mode_since = 0.0
        self.particles = []
        self.close_rect = None
        self._drag = (0, 0)
        self.canvas.bind("<ButtonPress-1>", self._press)
        self.canvas.bind("<B1-Motion>", self._move)
        self._draw_static()
        import time
        self._time = time
        self.t0 = time.monotonic()
        self.root.after(0, self._tick)

    # ---- window plumbing -------------------------------------------------
    def _round_corners(self) -> None:
        try:
            import ctypes

            self.root.update_idletasks()
            hwnd = ctypes.windll.user32.GetParent(self.root.winfo_id()) or self.root.winfo_id()
            preference = ctypes.c_int(2)  # DWMWCP_ROUND
            ctypes.windll.dwmapi.DwmSetWindowAttribute(hwnd, 33, ctypes.byref(preference), 4)
        except Exception:
            pass

    def _press(self, event) -> None:
        if self.close_rect and self.close_rect[0] <= event.x <= self.close_rect[2] and self.close_rect[1] <= event.y <= self.close_rect[3]:
            self.root.destroy()
            return
        self._drag = (event.x_root - self.root.winfo_x(), event.y_root - self.root.winfo_y())

    def _move(self, event) -> None:
        self.root.geometry(f"+{event.x_root - self._drag[0]}+{event.y_root - self._drag[1]}")

    # ---- drawing helpers -------------------------------------------------
    @staticmethod
    def _rounded(x0, y0, x1, y1, r):
        return [x0 + r, y0, x1 - r, y0, x1, y0, x1, y0 + r, x1, y1 - r, x1, y1, x1 - r, y1, x0 + r, y1, x0, y1, x0, y1 - r, x0, y0 + r, x0, y0]

    def _logo(self, cx, cy, size, tag):
        c, k = self.canvas, size / 256.0
        ox, oy = cx - size / 2, cy - size / 2
        p = lambda x, y: (ox + x * k, oy + y * k)
        tile = [v for pt in self._rounded(8, 8, 248, 248, 58) for v in [pt]]
        pts = []
        for i in range(0, len(tile), 2):
            pts.extend(p(tile[i], tile[i + 1]))
        c.create_polygon(pts, smooth=True, fill="#2b2c31", outline="#3b3c43", tags=tag)
        tri = []
        for x, y in [(96, 66), (198, 128), (96, 190)]:
            tri.extend(p(x, y))
        c.create_polygon(tri, fill=_hex(self.ACCENT_A), outline=_hex(self.ACCENT_A), width=20 * k, joinstyle=self.tk.ROUND, tags=tag)
        for line in ([(122, 100), (122, 141)], [(102, 122), (122, 142), (142, 122)], [(102, 160), (142, 160)]):
            flat = []
            for x, y in line:
                flat.extend(p(x, y))
            c.create_line(flat, fill="white", width=12 * k, capstyle=self.tk.ROUND, joinstyle=self.tk.ROUND, tags=tag)

    def _draw_static(self) -> None:
        c = self.canvas
        c.create_polygon(self._rounded(1, 1, self.W - 1, self.H - 1, 18), smooth=True, fill="", outline="#2a2b31", width=1)
        self._logo(self.W / 2 - 92, 62, 44, "static")
        c.create_text(self.W / 2 - 62, 52, text="MusicXCST", anchor="w", fill=self.TEXT, font=("Segoe UI Semibold", 20))
        c.create_text(self.W / 2 - 62, 76, text="Updating your desktop app", anchor="w", fill=self.MUTED, font=("Segoe UI", 10))

    def _grad(self, t):
        base = self.GOOD if self.mode == "ok" else self.BAD if self.mode == "fail" else None
        if base:
            return _mix(base, (200, 255, 220) if self.mode == "ok" else (255, 150, 150), t * 0.7)
        return _mix(self.ACCENT_A, self.ACCENT_B, t)

    # ---- frame -----------------------------------------------------------
    def _tick(self) -> None:
        now = self._time.monotonic() - self.t0
        c, math = self.canvas, self.math
        c.delete("dyn")
        self.root.attributes("-alpha", min(1.0, now / 0.45))
        cx, cy = self.CENTER

        goal = 100.0 if self.mode == "ok" else self.target
        self.shown += (goal - self.shown) * 0.09
        if abs(goal - self.shown) < 0.05:
            self.shown = goal
        grow = min(1.0, now / 0.8)
        frac = self.shown / 100.0

        # breathing halo
        pulse = 0.5 + 0.5 * math.sin(now * 2.2)
        tint = self._grad(0.3)
        for i, r in enumerate((176, 160, 144, 130)):
            c.create_oval(cx - r, cy - r, cx + r, cy + r, fill=_hex(_mix(self.BG, tint, (0.025 + 0.02 * i) * (0.6 + 0.4 * pulse) * grow)), outline="", tags="dyn")

        # track and gradient arc
        r, width = self.RADIUS, 13
        c.create_oval(cx - r, cy - r, cx + r, cy + r, outline=_hex(self.TRACK), width=width, tags="dyn")
        step = 360.0 / self.SEGMENTS
        lit = int(self.SEGMENTS * frac * grow + 0.5)
        for i in range(lit):
            color = self._grad(i / max(1, self.SEGMENTS - 1))
            c.create_arc(cx - r, cy - r, cx + r, cy + r, start=90 - i * step, extent=-(step + 1.2), style=self.tk.ARC, outline=_hex(color), width=width, tags="dyn")
        if lit:
            angle = math.radians(90 - lit * step)
            hx, hy = cx + r * math.cos(angle), cy - r * math.sin(angle)
            head = self._grad(lit / self.SEGMENTS)
            for rad, mix in ((19, 0.12), (14, 0.28), (9, 1.0)):
                c.create_oval(hx - rad, hy - rad, hx + rad, hy + rad, fill=_hex(_mix(self.BG, head, mix)) if mix < 1 else "white", outline="", tags="dyn")
            c.create_oval(hx - 6, hy - 6, hx + 6, hy + 6, fill=_hex(head), outline="", tags="dyn")

        # centre readout
        if self.mode == "ok":
            k = min(1.0, (now - self.mode_since) / 0.45)
            ease = 1 - (1 - k) ** 3
            pts = [(cx - 34, cy + 2), (cx - 10, cy + 26), (cx + 36, cy - 26)]
            partial = [pts[0]]
            span = ease * 2
            seg1 = min(1.0, span)
            partial.append((pts[0][0] + (pts[1][0] - pts[0][0]) * seg1, pts[0][1] + (pts[1][1] - pts[0][1]) * seg1))
            if span > 1:
                seg2 = span - 1
                partial.append((pts[1][0] + (pts[2][0] - pts[1][0]) * seg2, pts[1][1] + (pts[2][1] - pts[1][1]) * seg2))
            flat = [v for pt in partial for v in pt]
            c.create_line(flat, fill=_hex(self.GOOD), width=11, capstyle=self.tk.ROUND, joinstyle=self.tk.ROUND, tags="dyn")
        elif self.mode == "fail":
            for a, b in (((cx - 26, cy - 26), (cx + 26, cy + 26)), ((cx + 26, cy - 26), (cx - 26, cy + 26))):
                c.create_line(a[0], a[1], b[0], b[1], fill=_hex(self.BAD), width=11, capstyle=self.tk.ROUND, tags="dyn")
        else:
            c.create_text(cx, cy - 8, text=f"{int(self.shown)}", fill=self.TEXT, font=("Segoe UI Semibold", 54), tags="dyn")
            c.create_text(cx + 52 + 6 * (len(str(int(self.shown))) - 1), cy - 22, text="%", fill=self.MUTED, font=("Segoe UI", 16), anchor="w", tags="dyn")
            c.create_text(cx, cy + 40, text="I N S T A L L I N G", fill=self.DIM, font=("Segoe UI Semibold", 8), tags="dyn")

        # status
        c.create_text(self.W / 2, 440, text=self.status, fill=self.TEXT, font=("Segoe UI Semibold", 13), width=480, tags="dyn")
        c.create_text(self.W / 2, 468, text=self.detail, fill=self.DIM, font=("Segoe UI", 10), width=480, tags="dyn")

        # equalizer
        bars, left, bottom, max_h = 40, 50, 548, 44
        gap = 4
        bw = (self.W - 2 * left - gap * (bars - 1)) / bars
        energy = 0.12 if self.mode != "run" else 0.25 + 0.6 * frac
        for i in range(bars if self.mode != "fail" else 0):
            wave = abs(math.sin(now * (1.6 + 0.31 * (i % 5)) + i * 0.9) * math.cos(now * (0.9 + 0.17 * (i % 3)) + i * 1.7))
            h = 4 + max_h * (0.15 + 0.85 * wave) * energy
            x = left + i * (bw + gap)
            color = _mix(self.BG, self._grad(i / bars), 0.55)
            c.create_rectangle(x, bottom - h, x + bw, bottom, fill=_hex(color), outline="", tags="dyn")

        # success burst
        if self.particles:
            alive = []
            for part in self.particles:
                part[0] += part[2]
                part[1] += part[3]
                part[3] += 0.12
                part[4] -= 1
                if part[4] > 0:
                    alive.append(part)
                    size = 2 + part[4] / 14
                    c.create_oval(part[0] - size, part[1] - size, part[0] + size, part[1] + size, fill=_hex(_mix(self.BG, part[5], min(1.0, part[4] / 30))), outline="", tags="dyn")
            self.particles = alive

        # close button on failure
        if self.mode == "fail":
            x0, y0, x1, y1 = self.W / 2 - 70, 496, self.W / 2 + 70, 536
            self.close_rect = (x0, y0, x1, y1)
            c.create_polygon(self._rounded(x0, y0, x1, y1, 20), smooth=True, fill="#2b2c31", outline="#3b3c43", tags="dyn")
            c.create_text(self.W / 2, 516, text="Close", fill=self.TEXT, font=("Segoe UI Semibold", 11), tags="dyn")

        if self.mode == "ok" and now - self.mode_since > 1.7:
            self.root.destroy()
            return
        self.root.after(16, self._tick)

    # ---- API used by the worker thread ----------------------------------
    def update(self, percent: int, status: str) -> None:
        self.target = float(max(0, min(100, int(percent))))
        self.status = status

    def finish(self, success: bool, message: str) -> None:
        now = self._time.monotonic() - self.t0
        self.mode_since = now
        if success:
            self.mode = "ok"
            self.status = "Update complete"
            self.detail = "Launching the updated app..."
            for _ in range(80):
                angle = self.random.uniform(0, 6.2832)
                speed = self.random.uniform(2.5, 7.5)
                color = self._grad(self.random.random())
                self.particles.append([self.CENTER[0], self.CENTER[1], speed * self.math.cos(angle), speed * self.math.sin(angle) - 2, self.random.randint(30, 70), color])
        else:
            self.mode = "fail"
            self.status = "Update could not be completed"
            self.detail = message

    def run(self) -> int:
        self.root.mainloop()
        return 0


def main() -> int:
    parser = argparse.ArgumentParser(add_help=False)
    parser.add_argument("--wait-pid", type=int, default=0)
    args, _ = parser.parse_known_args()
    visual = VisualInstaller()

    def worker() -> None:
        try:
            if args.wait_pid:
                wait_for_process_exit(args.wait_pid, log=lambda message: visual.update(2, message))
            visual.update(5, "Preparing files...")
            target = install_payload(
                _payload_path(),
                _install_target(),
                log=lambda message: visual.update(
                    progress_from_log(message),
                    "Installing update...",
                ),
            )
            visual.update(100, "Launching updated app...")
            subprocess.Popen([str(target / f"{APP_NAME}.exe")], close_fds=True)
            visual.finish(True, "")
        except Exception as exc:
            visual.finish(False, str(exc))

    threading.Thread(target=worker, daemon=True).start()
    return visual.run()


if __name__ == "__main__":
    raise SystemExit(main())
