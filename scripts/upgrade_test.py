"""Installs this version over the released one on Windows, and checks that nothing is lost.

It deletes the notes on the computer it runs on, so only run it on one made for testing.

The app was called Project Thread up to version 0.1.36, so this also covers its change of name.

Usage: python scripts/upgrade_test.py <new setup.exe> <folder for screenshots> <released setup.exe>
"""

import ctypes
import hashlib
import os
import shutil
import sqlite3
import subprocess
import sys
import time
import winreg
from pathlib import Path

import smoke_test
from smoke_test import (
    CTRL, DATABASE, MINUS, N, P, by_meaning, in_front, notes, number, page, placed, press,
    screenshot, user32, visible, wait, write,
)

FIRST_NAME = "Project Thread"
APP = Path(os.environ["LOCALAPPDATA"], "Notecluster", "notecluster.exe")
FIRST_APP = Path(os.environ["LOCALAPPDATA"], FIRST_NAME, "project-thread.exe")
SHORTCUTS = Path(os.environ["APPDATA"], "Microsoft", "Windows", "Start Menu", "Programs")
WRITTEN = ["garden fence quote", "garden plants", "garden hedge or fence", "dentist on tuesday"]
TOPMOST = 8


def installed():
    """The app's file, under either name."""
    found = [app for app in (APP, FIRST_APP) if app.is_file()]
    if len(found) != 1:
        sys.exit(f"FAILED: installed are {found}")
    return found[0]


def started_with_windows():
    """What Windows starts when someone signs in, by name."""
    path = r"Software\Microsoft\Windows\CurrentVersion\Run"
    found = {}
    # The app is on the second one when it runs as administrator, as it does on GitHub's machines.
    for root in (winreg.HKEY_CURRENT_USER, winreg.HKEY_LOCAL_MACHINE):
        with winreg.OpenKey(root, path) as key:
            values = [winreg.EnumValue(key, index) for index in range(winreg.QueryInfoKey(key)[1])]
        found |= {name: command for name, command, _ in values if name in ("Notecluster", FIRST_NAME)}
    return found


def install(setup):
    # Without a window. Someone who installs a new version clicks through the same steps.
    subprocess.run([setup, "/S"], check=True, timeout=300)
    return hashlib.sha256(installed().read_bytes()).hexdigest()


def places():
    connection = sqlite3.connect(DATABASE)
    try:
        return connection.execute("SELECT note_id, group_id, x, y FROM places ORDER BY 1").fetchall()
    finally:
        connection.close()


def main():
    new, _, released = sys.argv[1:]
    Path(sys.argv[2]).mkdir(parents=True, exist_ok=True)
    if APP.is_file():
        # From an earlier run. "_?=" makes this wait until it is done.
        uninstaller = APP.with_name("uninstall.exe")
        subprocess.run(f'"{uninstaller}" /S _?={APP.parent}', check=True, timeout=300)
    shutil.rmtree(DATABASE.parent, ignore_errors=True)

    before = install(released)
    # The page has the name that the app has.
    smoke_test.TITLE = FIRST_NAME if installed() == FIRST_APP else "Notecluster"
    old_app = subprocess.Popen([installed()])
    wait("released version starts", in_front, seconds=90)
    for text in WRITTEN:
        write(text)
        time.sleep(0.6)
        press(CTRL, N)
        time.sleep(0.3)
    wait("notes saved by the released version", lambda: notes() == WRITTEN)
    press(CTRL, P)
    pinned = "SELECT count(*) FROM settings WHERE key = 'pinned' AND value = 'yes'"
    wait("pinned in the released version", lambda: number(pinned) == 1)
    wait("grouped by meaning in the released version", by_meaning, seconds=240)
    press(CTRL, MINUS)
    wait("the garden notes have a group", lambda: placed() >= 3)
    time.sleep(1)
    screenshot("released version")
    kept = places()
    print("Windows started", started_with_windows(), flush=True)

    # The app is still running, as it always is.
    if install(new) == before:
        sys.exit("FAILED: the installer left the old version in place")
    wait("the installer stops the old version", lambda: old_app.poll() is not None)
    if installed() != APP or (SHORTCUTS / f"{FIRST_NAME}.lnk").exists():
        sys.exit("FAILED: the app is still there under its first name")
    if not (SHORTCUTS / "Notecluster.lnk").exists():
        sys.exit("FAILED: the Start menu does not have the app")
    if visible():
        sys.exit("FAILED: the old window is still there")

    smoke_test.TITLE = "Notecluster"
    app = subprocess.Popen([APP])
    wait("new version starts", in_front, seconds=30)
    starts = started_with_windows()
    if list(starts) != ["Notecluster"] or str(APP) not in starts["Notecluster"]:
        sys.exit(f"FAILED: Windows starts {starts}")
    if notes() != WRITTEN:
        sys.exit(f"FAILED: the notes are now {notes()}")
    if not user32.GetWindowLongW(
        ctypes.c_void_p(page()), -20
    ) & TOPMOST:
        sys.exit("FAILED: the window is no longer pinned")
    # No one presses a key within a few milliseconds of seeing the page.
    time.sleep(0.5)
    press(CTRL, MINUS)
    time.sleep(3)
    screenshot("new version over the released one")
    if places() != kept:
        sys.exit(f"FAILED: notes moved from {kept} to {places()}")
    press(CTRL, N)
    write("garden shed")
    wait("a new note saved by the new version", lambda: notes() == [*WRITTEN, "garden shed"])
    app.kill()
    app.wait()


main()
