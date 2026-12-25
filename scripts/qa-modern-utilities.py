"""Render real Win32 controls on a private, non-input desktop (Windows, pywin32, Pillow).

Usage: python scripts/qa-modern-utilities.py <wintools-test.exe> <new-output-dir>
Get the test executable from cargo test --locked -p wintools --no-run --message-format=json.
Never starts the installer or the application's production entry points.
"""
from contextlib import closing
import argparse
from pathlib import Path
import os
import subprocess
import uuid

from PIL import Image
import pywintypes
import win32api
import win32con as c
import win32event
import win32file
import win32process
import win32service


CASES = (
    ("calculator", "calc::tests::compact_window_keeps_keypad_and_history_functional", (400, 500), (880, 610)),
    ("events", "events::tests::native_compact_event_workspace_with_synthetic_rows", (544, 500), (920, 620)),
)


def run_test(exe, desktop_name, test, env, work, log):
    sa = pywintypes.SECURITY_ATTRIBUTES()
    sa.bInheritHandle = True
    su = win32process.STARTUPINFO()
    su.lpDesktop = desktop_name
    su.dwFlags = c.STARTF_USESTDHANDLES | c.STARTF_USESHOWWINDOW
    su.wShowWindow = c.SW_HIDE
    with closing(win32file.CreateFile(str(log), c.GENERIC_WRITE, c.FILE_SHARE_READ, sa,
                              c.CREATE_NEW, c.FILE_ATTRIBUTE_NORMAL, None)) as output, \
            closing(win32file.CreateFile("NUL", c.GENERIC_READ, c.FILE_SHARE_READ | c.FILE_SHARE_WRITE, sa,
                                 c.OPEN_EXISTING, c.FILE_ATTRIBUTE_NORMAL, None)) as inp:
        su.hStdOutput = su.hStdError = output
        su.hStdInput = inp
        cmd = subprocess.list2cmdline([str(exe), test, "--exact", "--ignored", "--nocapture", "--test-threads=1"])
        proc, thread, _, _ = win32process.CreateProcess(str(exe), cmd, None, None, True,
                                                       c.CREATE_NO_WINDOW, env, str(work), su)
        thread.Close()
        try:
            if win32event.WaitForSingleObject(proc, 30000) == win32event.WAIT_TIMEOUT:
                win32api.TerminateProcess(proc, 2)
                raise RuntimeError(f"{test} hung; see {log}")
            code = win32process.GetExitCodeProcess(proc)
        finally:
            proc.Close()
    result = log.read_text(encoding="utf-8", errors="replace")
    if code or "1 passed; 0 failed" not in result:
        raise RuntimeError(f"{test} failed (exit {code}):\n{result}")


def main():
    ap = argparse.ArgumentParser(description=__doc__)
    ap.add_argument("test_binary", type=Path)
    ap.add_argument("new_output_dir", type=Path)
    args = ap.parse_args()
    exe = args.test_binary.resolve(strict=True)
    # Prevent accidentally treating the production command-line dispatcher as a test harness.
    if not (exe.name.startswith("wintools-") and exe.suffix.lower() == ".exe"):
        ap.error("Expected a Cargo wintools-<hash>.exe test binary, not wintools.exe")
    root = args.new_output_dir.resolve()
    root.mkdir(parents=True, exist_ok=False)
    desktop_name = "ElevenRustUtilityQA-" + uuid.uuid4().hex
    access = (c.DESKTOP_CREATEWINDOW | c.DESKTOP_CREATEMENU | c.DESKTOP_READOBJECTS |
              c.DESKTOP_WRITEOBJECTS | c.DESKTOP_ENUMERATE)
    desktop = win32service.CreateDesktop(desktop_name, 0, access, None)
    signatures = {}
    try:
        for mode in ("light", "dark"):
            work = root / mode
            data, local, roaming = (work / name / "WinRust" for name in ("data", "local", "roaming"))
            for loc in (data, local, roaming):
                loc.mkdir(parents=True)
            (data / "lang.txt").write_text("ru\n", encoding="utf-8")
            (local / "appearance.txt").write_text(f"mode={mode}\naccent=#A253AB\n", encoding="utf-8")
            env = os.environ.copy()
            env.pop("WINRUST_STYLE", None)
            env.update(PROGRAMDATA=str(data.parent), APPDATA=str(roaming.parent),
                       LOCALAPPDATA=str(local.parent), WINRUST_LANG="ru")
            for app, test, small, wide in CASES:
                for variant, (width, height) in (("compact", small), ("wide", wide)):
                    base = root / f"{app}-{variant}-{mode}"
                    ppm, png = base.with_suffix(".ppm"), base.with_suffix(".png")
                    env.update(ELEVENRUST_FIXTURE_WIDTH=str(width), ELEVENRUST_FIXTURE_HEIGHT=str(height),
                               ELEVENRUST_FIXTURE_PPM=str(ppm))
                    run_test(exe, desktop_name, test, env, work, base.with_suffix(".txt"))
                    with Image.open(ppm) as frame:
                        assert frame.width > 240 and frame.height > 220, "missing native fixture"
                        assert len(frame.convert("RGB").getcolors(frame.width * frame.height)) > 16, "blank frame"
                        signatures[(app, variant, mode)] = (frame.size, frame.convert("L").getpixel((0, 0)))
                        frame.save(png)
                    ppm.unlink()  # Only this fixture's verified PPM in our exclusively created output directory.
                    print(png.name, flush=True)
        for app, *_ in CASES:
            for variant in ("compact", "wide"):
                light, dark = (signatures[app, variant, m] for m in ("light", "dark"))
                if light[0] != dark[0] or light[1] - dark[1] < 64:
                    raise RuntimeError(f"{app}/{variant}: wrong size or theme did not visibly apply")
            compact, wide = (signatures[app, v, "light"][0] for v in ("compact", "wide"))
            if not (wide[0] > compact[0] and wide[1] > compact[1]):
                raise RuntimeError(f"{app}: size variation was ignored")
    finally:
        desktop.CloseDesktop()


if __name__ == "__main__":
    main()
