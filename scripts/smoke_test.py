"""Drives the built app on Windows the way a person would, and reports how fast it opens.

Usage: python scripts/smoke_test.py <path to project-thread.exe> <folder for screenshots>
"""

import ctypes
import os
import sqlite3
import subprocess
import sys
import time
from pathlib import Path

import psutil
from PIL import ImageGrab

user32 = ctypes.windll.user32
user32.FindWindowW.restype = ctypes.c_void_p
user32.GetForegroundWindow.restype = ctypes.c_void_p
user32.IsWindowVisible.argtypes = [ctypes.c_void_p]

CTRL, SHIFT, ESCAPE, SPACE, MINUS = 0x11, 0x10, 0x1B, 0x20, 0xBD
DATABASE = Path(os.environ["APPDATA"], "com.projectthread.desktop", "project-thread.sqlite")


def press(*keys):
    for key in keys:
        user32.keybd_event(key, 0, 0, 0)
    for key in reversed(keys):
        user32.keybd_event(key, 0, 2, 0)


def write(text):
    for character in text:
        press(SPACE if character == " " else ord(character.upper()))
        time.sleep(0.01)


def visible():
    window = user32.FindWindowW(None, "Project Thread")
    return bool(window and user32.IsWindowVisible(window))


def in_front():
    window = user32.FindWindowW(None, "Project Thread")
    return visible() and user32.GetForegroundWindow() == window


def wait(what, condition, seconds=20):
    start = time.perf_counter()
    while not condition():
        if time.perf_counter() - start > seconds:
            screenshot("failure")
            sys.exit(f"FAILED: {what} did not happen within {seconds} s")
        time.sleep(0.002)
    elapsed = (time.perf_counter() - start) * 1000
    print(f"{what}: {elapsed:.0f} ms", flush=True)


def notes():
    connection = sqlite3.connect(DATABASE)
    try:
        return [row[0] for row in connection.execute("SELECT content FROM notes ORDER BY id")]
    finally:
        connection.close()


def placed():
    connection = sqlite3.connect(DATABASE)
    try:
        query = "SELECT count(*) FROM places WHERE group_id IS NOT NULL"
        return connection.execute(query).fetchone()[0]
    finally:
        connection.close()


def screenshot(name):
    ImageGrab.grab().save(Path(sys.argv[2], f"{name}.png"))


def main():
    executable = sys.argv[1]
    Path(sys.argv[2]).mkdir(parents=True, exist_ok=True)

    app = subprocess.Popen([executable, "--hidden"])
    time.sleep(8)
    if visible():
        sys.exit("FAILED: the window showed even though the app was started hidden")
    memory = sum(
        process.memory_info().private
        for process in [psutil.Process(app.pid), *psutil.Process(app.pid).children(recursive=True)]
    )
    print(f"private memory while hidden: {memory / 2**20:.0f} MB", flush=True)

    press(CTRL, SHIFT, SPACE)
    wait("shortcut to page in front", in_front)
    write("native plants for the garden")
    wait("typing saved by itself", lambda: notes() == ["native plants for the garden"])
    press(ESCAPE)
    wait("Esc hides the page", lambda: not visible())

    press(CTRL, SHIFT, SPACE)
    wait("shortcut to page in front again", in_front)
    write("garden fence quote")
    time.sleep(1)
    screenshot("matches")
    press(CTRL, SHIFT, SPACE)
    wait("shortcut hides the page", lambda: not visible())
    if notes() != ["native plants for the garden", "garden fence quote"]:
        sys.exit(f"FAILED: unexpected notes {notes()}")

    app.kill()
    app.wait()
    time.sleep(2)
    app = subprocess.Popen([executable])
    wait("full start to page in front", in_front)
    time.sleep(1)
    screenshot("blank")
    write("garden hedge or fence")
    time.sleep(1)
    press(CTRL, MINUS)
    wait("zooming out groups the notes", lambda: placed() == 3)
    time.sleep(1)
    screenshot("canvas")
    press(ESCAPE)
    time.sleep(0.5)
    if not visible():
        sys.exit("FAILED: Esc on the canvas hid the window instead of going back to the page")
    write(" again")
    wait("typing works again after the canvas", lambda: notes()[-1] == "garden hedge or fence again")
    subprocess.run([executable], timeout=20, check=False)
    if app.poll() is not None:
        sys.exit("FAILED: a second launch closed the first one")
    app.kill()


main()
