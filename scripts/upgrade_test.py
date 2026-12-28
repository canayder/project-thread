"""Installs this version over the released one on Windows, and checks that nothing is lost.

It deletes the notes on the computer it runs on, so only run it on one made for testing.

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
from pathlib import Path

from smoke_test import (
    CTRL, DATABASE, MINUS, N, P, by_meaning, in_front, notes, number, placed, press, screenshot,
    user32, visible, wait, write,
)

APP = Path(os.environ["LOCALAPPDATA"], "Project Thread", "project-thread.exe")
WRITTEN = ["garden fence quote", "garden plants", "garden hedge or fence", "dentist on tuesday"]
TOPMOST = 8


def install(setup):
    # Without a window. Someone who installs a new version clicks through the same steps.
    subprocess.run([setup, "/S"], check=True, timeout=300)
    if not APP.is_file():
        sys.exit(f"FAILED: {setup} did not install {APP}")
    return hashlib.sha256(APP.read_bytes()).hexdigest()


def places():
    connection = sqlite3.connect(DATABASE)
    try:
        return connection.execute("SELECT note_id, group_id, x, y FROM places ORDER BY 1").fetchall()
    finally:
        connection.close()


def main():
    new, _, released = sys.argv[1:]
    Path(sys.argv[2]).mkdir(parents=True, exist_ok=True)
    shutil.rmtree(DATABASE.parent, ignore_errors=True)

    before = install(released)
    old_app = subprocess.Popen([APP])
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

    # The app is still running, as it always is.
    if install(new) == before:
        sys.exit("FAILED: the installer left the old version in place")
    wait("the installer stops the old version", lambda: old_app.poll() is not None)
    if visible():
        sys.exit("FAILED: the old window is still there")

    app = subprocess.Popen([APP])
    wait("new version starts", in_front, seconds=30)
    if notes() != WRITTEN:
        sys.exit(f"FAILED: the notes are now {notes()}")
    if not user32.GetWindowLongW(
        ctypes.c_void_p(user32.FindWindowW(None, "Project Thread")), -20
    ) & TOPMOST:
        sys.exit("FAILED: the window is no longer pinned")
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
