"""Drives the built app on Windows the way a person would, and reports how fast it opens.

Usage: python scripts/smoke_test.py <path to project-thread.exe> <folder for screenshots>
"""

import ctypes
import ctypes.wintypes
import os
import shutil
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

CTRL, SHIFT, ESCAPE, SPACE, MINUS, N, P, ENTER = 0x11, 0x10, 0x1B, 0x20, 0xBD, 0x4E, 0x50, 0x0D
READ_PAGES = "SELECT count(*) FROM links WHERE title LIKE '%Tulip%'"
DATABASE = Path(os.environ["APPDATA"], "com.projectthread.desktop", "project-thread.sqlite")


def press(*keys):
    for key in keys:
        user32.keybd_event(key, 0, 0, 0)
    for key in reversed(keys):
        user32.keybd_event(key, 0, 2, 0)


def write(text):
    for character in text:
        # Which key gives a character, and whether Shift is needed, depends on the keyboard layout.
        key = user32.VkKeyScanW(ctypes.c_wchar(character))
        press(*([SHIFT] if key & 0x100 else []), key & 0xFF)
        time.sleep(0.01)


def describe(window):
    title, kind = ctypes.create_unicode_buffer(200), ctypes.create_unicode_buffer(200)
    process = ctypes.c_ulong()
    user32.GetWindowTextW(ctypes.c_void_p(window), title, 200)
    user32.GetClassNameW(ctypes.c_void_p(window), kind, 200)
    user32.GetWindowThreadProcessId(ctypes.c_void_p(window), ctypes.byref(process))
    name = psutil.Process(process.value).name() if psutil.pid_exists(process.value) else "gone"
    shown = "shown" if user32.IsWindowVisible(window) else "hidden"
    return f"{window} {title.value!r} class={kind.value!r} process={name}:{process.value} {shown}"


def explain():
    """Prints the windows involved, because a failure can't be reproduced off Windows."""
    front = user32.GetForegroundWindow()
    print("in front:", describe(front) if front else "nothing", flush=True)
    windows = []
    callback = ctypes.WINFUNCTYPE(ctypes.c_bool, ctypes.c_void_p, ctypes.c_void_p)
    user32.EnumWindows(callback(lambda window, _: windows.append(window) or True), None)
    for window in windows:
        line = describe(window)
        if "project-thread" in line or line.endswith("shown"):
            print("window:", line, flush=True)
    held = [key for key in range(1, 255) if user32.GetAsyncKeyState(key) & 0x8000]
    print("keys held:", held, flush=True)
    connection = sqlite3.connect(DATABASE)
    for table in ("notes", "links", "reminders"):
        print(f"{table}:", connection.execute(f"SELECT * FROM {table}").fetchall(), flush=True)
    connection.close()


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
            explain()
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


def number(query):
    connection = sqlite3.connect(DATABASE)
    try:
        return connection.execute(query).fetchone()[0]
    finally:
        connection.close()


def placed():
    return number("SELECT count(*) FROM places WHERE group_id IS NOT NULL")


def by_meaning():
    return number("SELECT count(*) FROM settings WHERE key = 'grouped_by'") == 1


def notifications():
    """How many of the app's notifications Windows is holding."""
    script = (
        "[Windows.UI.Notifications.ToastNotificationManager, Windows.UI.Notifications,"
        " ContentType=WindowsRuntime]::History.GetHistory('com.projectthread.desktop').Count"
    )
    command = ["powershell", "-NoProfile", "-Command", script]
    return int(subprocess.run(command, capture_output=True, text=True).stdout.strip() or 0)


def reminders():
    """Tries checkboxes and a reminder on the blank page that is in front."""
    write("water the tulips, remind me in 1 minute")
    press(ENTER)
    write("/checkbox")
    press(ENTER)
    write("fill the can")
    press(ENTER)
    write("feed")
    note = "water the tulips, remind me in 1 minute\n\u2610 fill the can\n\u2610 feed"
    wait("checkboxes and text saved", lambda: notes()[-1] == note)
    wait("reminder kept", lambda: number("SELECT count(*) FROM reminders") == 1)
    time.sleep(1)
    screenshot("reminder")
    waiting = "SELECT count(*) FROM reminders WHERE ifnull(due_at, snoozed_until) IS NOT NULL"
    wait("reminder shown", lambda: number(waiting) == 0, seconds=70)
    time.sleep(2)
    screenshot("notification")
    if notifications() != 1:
        sys.exit("FAILED: Windows has no notification from the app")
    press(ESCAPE)
    wait("Esc hides the page after a reminder", lambda: not visible())
    # What the buttons on the notification open.
    os.startfile("project-thread:snooze/1/10")
    wait("snoozed from the notification", lambda: number(waiting) == 1)
    time.sleep(1)
    if visible():
        sys.exit("FAILED: snoozing opened the window")
    os.startfile(f"project-thread:open/{number('SELECT note_id FROM reminders')}")
    wait("note opened from the notification", in_front)
    time.sleep(1)
    screenshot("note from the notification")


def place():
    frame = ctypes.wintypes.RECT()
    window = ctypes.c_void_p(user32.FindWindowW(None, "Project Thread"))
    user32.GetWindowRect(window, ctypes.byref(frame))
    return frame


def drag(x, y, across):
    user32.SetCursorPos(x, y)
    time.sleep(0.3)
    user32.mouse_event(2, 0, 0, 0, 0)
    for step in range(1, across + 1):
        user32.SetCursorPos(x + step, y)
        time.sleep(0.01)
    screenshot("transparency slider")
    user32.mouse_event(4, 0, 0, 0, 0)


def pin_and_transparency():
    """Checks the pin over another window, and that the window shows through the page."""
    behind = subprocess.Popen(
        [sys.executable, "-c", "import tkinter as t; w = t.Tk(); w.title('behind');"
         " w.state('zoomed'); w.configure(bg='#ff0000'); w.focus_force(); w.mainloop()"]
    )
    frame = place()
    # Empty paper, below the text and above the footer.
    spot = ((frame.left + frame.right) // 2, (frame.top + frame.bottom) // 2)
    try:
        wait("another window opens", lambda: bool(user32.FindWindowW(None, "behind")))
        time.sleep(3)
        color = ImageGrab.grab().getpixel(spot)[:3]
        screenshot("pinned over another window")
        print("page at about 50% over red:", color, flush=True)
        # Half red shows through white paper, or through dark paper.
        if not (color[0] > 130 and color[0] - color[1] > 90):
            screenshot("failure")
            explain()
            sys.exit("FAILED: the pinned page is not on top or not see-through")
    finally:
        behind.kill()


def memory(app, when):
    parent = psutil.Process(app.pid)
    used = sum(
        process.memory_info().private for process in [parent, *parent.children(recursive=True)]
    )
    print(f"private memory {when}: {used / 2**20:.0f} MB", flush=True)


def screenshot(name):
    ImageGrab.grab().save(Path(sys.argv[2], f"{name}.png"))


def main():
    executable = sys.argv[1]
    Path(sys.argv[2]).mkdir(parents=True, exist_ok=True)

    # The first start on a computer sets up the browser component, which can take many seconds.
    app = subprocess.Popen([executable])
    wait("very first start to page in front", in_front, seconds=90)
    app.kill()
    app.wait()
    time.sleep(2)

    app = subprocess.Popen([executable, "--hidden"])
    time.sleep(8)
    if visible():
        sys.exit("FAILED: the window showed even though the app was started hidden")
    memory(app, "while hidden")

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

    wait("language model fetched and notes grouped by meaning", by_meaning, seconds=240)
    press(CTRL, N)
    write("tulips and roses in the flower beds")
    time.sleep(3)
    memory(app, "while writing, with the language model")
    screenshot("matches by meaning")
    press(CTRL, MINUS)
    wait("a note that shares no words joins the group", lambda: placed() == 4)
    time.sleep(1)
    screenshot("canvas by meaning")
    press(CTRL, N)
    write("https://www.rhs.org.uk/plants/tulip")
    time.sleep(1)
    press(CTRL, MINUS)
    wait("the page behind a link is read", lambda: number(READ_PAGES) == 1, seconds=40)
    wait("the link joins the group", lambda: placed() == 5)
    time.sleep(1)
    screenshot("canvas with a link")
    press(ESCAPE)
    time.sleep(0.5)
    press(ESCAPE)
    wait("Esc hides the page with the language model loaded", lambda: not visible())
    time.sleep(75)
    memory(app, "a minute after hiding")
    press(CTRL, SHIFT, SPACE)
    wait("shortcut to page in front after a rest", in_front)
    reminders()
    press(CTRL, P)
    pinned = "SELECT count(*) FROM settings WHERE key = 'pinned' AND value = 'yes'"
    wait("Ctrl+P pins the window", lambda: number(pinned) == 1)
    # The icon is third from the right, and its slider is 96 wide for 70%.
    frame = place()
    drag(frame.right - 110, frame.top + 18, 69)
    chosen = "SELECT ifnull(max(value), 0) FROM settings WHERE key = 'transparency'"
    wait("transparency set in one drag", lambda: 48 <= int(number(chosen)) <= 52)
    app.kill()
    app.wait()
    time.sleep(2)
    app = subprocess.Popen([executable])
    wait("full start while pinned and see-through", in_front)
    pin_and_transparency()
    app.kill()
    app.wait()

    # The model must not slow down opening the app, so compare starts with and without it.
    model = next(Path(os.environ["LOCALAPPDATA"], "com.projectthread.desktop").glob("embedding*"))
    aside = model.with_name("aside")
    for _ in range(3):
        for with_model in (True, False):
            time.sleep(3)
            if not with_model:
                model.rename(aside)
            app = subprocess.Popen([executable])
            wait(f"full start {'with' if with_model else 'without'} the model", in_front)
            app.kill()
            app.wait()
            if not with_model:
                shutil.rmtree(model, ignore_errors=True)
                aside.rename(model)


main()
