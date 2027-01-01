"""Drives the built app on Windows the way a person would, and reports how fast it opens.

Usage: python scripts/smoke_test.py <path to notecluster.exe> <folder for screenshots>
"""

import ctypes
import ctypes.wintypes
import os
import shutil
import sqlite3
import subprocess
import sys
import tempfile
import time
import zipfile
from pathlib import Path

import psutil
from PIL import ImageGrab

# The notes can be in Turkish, which the console of a Windows computer may not be able to show.
sys.stdout.reconfigure(encoding="utf-8")

user32 = ctypes.windll.user32
user32.FindWindowW.restype = ctypes.c_void_p
user32.GetForegroundWindow.restype = ctypes.c_void_p
user32.IsWindowVisible.argtypes = [ctypes.c_void_p]

CTRL, SHIFT, ESCAPE, SPACE, MINUS, M, N, P, ENTER = (
    0x11, 0x10, 0x1B, 0x20, 0xBD, 0x4D, 0x4E, 0x50, 0x0D
)
ZERO, TAB, UP, DOWN, ALT, S = 0x30, 0x09, 0x26, 0x28, 0x12, 0x53
TITLE = "Notecluster"
READ_PAGES = "SELECT count(*) FROM links WHERE title LIKE '%Tulip%'"
# The app was called Project Thread at first, and keeps its notes in the folder of that name.
MODELS = Path(os.environ["LOCALAPPDATA"], "com.projectthread.desktop")
RECORDINGS = Path(__file__).parent.parent / "src-tauri" / "voice"
DATABASE = Path(os.environ["APPDATA"], "com.projectthread.desktop", "project-thread.sqlite")
# What Windows calls the app, and the kind of address that opens it.
APP_ID, SCHEME = "com.projectthread.desktop", "project-thread"


def press(*keys):
    for key in keys:
        user32.keybd_event(key, 0, 0, 0)
    for key in reversed(keys):
        user32.keybd_event(key, 0, 2, 0)


def hold(seconds, *keys):
    for key in keys:
        user32.keybd_event(key, 0, 0, 0)
    time.sleep(seconds)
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
        if "notecluster" in line or line.endswith("shown"):
            print("window:", line, flush=True)
    held = [key for key in range(1, 255) if user32.GetAsyncKeyState(key) & 0x8000]
    print("keys held:", held, flush=True)
    connection = sqlite3.connect(DATABASE)
    for table in ("notes", "links", "reminders", "places"):
        print(f"{table}:", connection.execute(f"SELECT * FROM {table}").fetchall(), flush=True)
    print("groups:", connection.execute("SELECT id, title, x, y FROM groups").fetchall(), flush=True)
    connection.close()


def page():
    """The app's window. Another program can have one with the same title, so the title is not enough."""
    return user32.FindWindowW("Tauri Window", TITLE)


def visible():
    window = page()
    return bool(window and user32.IsWindowVisible(window))


def in_front():
    return visible() and user32.GetForegroundWindow() == page()


def wait(what, condition, seconds=20):
    start = time.perf_counter()
    # What was in front, and since when, in case it never happens.
    seen = []
    while not condition():
        front = (user32.GetForegroundWindow(), visible())
        if not seen or seen[-1][1] != front:
            seen.append((time.perf_counter() - start, front))
        if time.perf_counter() - start > seconds:
            for after, (window, shown) in seen[-20:]:
                front = describe(window) if window else "nothing"
                print(f"after {after:.1f} s, page {'shown' if shown else 'hidden'}: {front}")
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
        f" ContentType=WindowsRuntime]::History.GetHistory('{APP_ID}').Count"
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
    os.startfile(f"{SCHEME}:snooze/1/10")
    wait("snoozed from the notification", lambda: number(waiting) == 1)
    time.sleep(1)
    if visible():
        sys.exit("FAILED: snoozing opened the window")
    os.startfile(f"{SCHEME}:open/{number('SELECT note_id FROM reminders')}")
    wait("note opened from the notification", in_front)
    time.sleep(1)
    screenshot("note from the notification")


def place():
    frame = ctypes.wintypes.RECT()
    window = ctypes.c_void_p(page())
    user32.GetWindowRect(window, ctypes.byref(frame))
    return frame


def drag(start, end, picture):
    user32.SetCursorPos(*start)
    time.sleep(0.3)
    user32.mouse_event(2, 0, 0, 0, 0)
    steps = max(abs(end[0] - start[0]), abs(end[1] - start[1]), 1)
    for step in range(1, steps + 1):
        user32.SetCursorPos(
            *(round(a + (b - a) * step / steps) for a, b in zip(start, end))
        )
        time.sleep(0.005)
    screenshot(picture)
    user32.mouse_event(4, 0, 0, 0, 0)


def click(spot):
    user32.SetCursorPos(*spot)
    time.sleep(0.3)
    user32.mouse_event(2, 0, 0, 0, 0)
    user32.mouse_event(4, 0, 0, 0, 0)
    time.sleep(0.3)


def right_click(spot):
    user32.SetCursorPos(*spot)
    time.sleep(0.3)
    user32.mouse_event(8, 0, 0, 0, 0)
    user32.mouse_event(16, 0, 0, 0, 0)
    time.sleep(0.5)


def spread():
    """Shows every note on the canvas, and returns their places and where a place is on screen."""
    press(ZERO)
    time.sleep(1)
    connection = sqlite3.connect(DATABASE)
    query = "SELECT note_id, group_id, x, y FROM places"
    places = {note: (group, x, y) for note, group, x, y in connection.execute(query)}
    connection.close()
    # The same sums as `fit` in src/scene.ts.
    across = [x for _, x, _ in places.values()]
    down = [y for _, _, y in places.values()]
    left, right, top, bottom = min(across) - 120, max(across) + 120, min(down) - 80, max(down) + 80
    frame = place()
    width, height = frame.right - frame.left, frame.bottom - frame.top
    scale = min((width - 80) / (right - left), (height - 150) / (bottom - top), 1)

    def on_screen(x, y):
        return (
            round(frame.left + width / 2 + (x - (left + right) / 2) * scale),
            round(frame.top + height / 2 + (y - (top + bottom) / 2) * scale),
        )

    return places, on_screen


def group_of(note):
    return number(f"SELECT ifnull(max(group_id), 0) FROM places WHERE note_id = {note}")


SPACE_NOTES = ["hello uranus", "hello mars", "planets", "space", "nasa moon missions"]
TEST_NOTES = ["this is a test note.", "test note again", "i am testing this."]


def groups_by_hand():
    """Two subjects get a group each, and the mouse can rename a group and move a note."""
    first = number("SELECT max(id) FROM notes") + 1
    for text in SPACE_NOTES + TEST_NOTES:
        press(CTRL, N)
        time.sleep(0.2)
        write(text)
        time.sleep(0.8)
    space = range(first, first + len(SPACE_NOTES))
    tests = range(space.stop, space.stop + len(TEST_NOTES))
    press(CTRL, MINUS)

    def apart():
        groups = [{group_of(note) for note in notes} for notes in (space, tests)]
        return all(len(group) == 1 and 0 not in group for group in groups) and groups[0] != groups[1]

    wait("space and test notes get a group each", apart, seconds=40)
    time.sleep(1)
    screenshot("canvas with several groups")

    places, on_screen = spread()
    group = group_of(space[0])
    members = [(x, y) for other, x, y in places.values() if other == group]
    middle = (min(x for x, _ in members) + max(x for x, _ in members)) / 2
    x, y = on_screen(middle, min(y for _, y in members) - 80 - 24)
    click((x, y - 14))
    write("my planets")
    screenshot("renaming a group")
    press(ENTER)
    named = f"SELECT count(*) FROM groups WHERE id = {group} AND title = 'my planets'"
    wait("group renamed with the mouse", lambda: number(named) == 1)

    places, on_screen = spread()
    moved, target = tests[0], places[space[0]]
    drag(on_screen(*places[moved][1:]), on_screen(*target[1:]), "moving a note")
    wait("note moved to another group", lambda: group_of(moved) == group)
    time.sleep(0.5)

    places, on_screen = spread()
    # The corner is empty while the view shows every note, and not so close that the view moves.
    frame = place()
    drag(on_screen(*places[moved][1:]), (frame.left + 45, frame.bottom - 45), "to an empty space")
    known = {other for other, _, _ in places.values()}
    wait("note moved to a group of its own", lambda: group_of(moved) not in known | {0})
    time.sleep(1)
    screenshot("canvas arranged by hand")

    for text in ("flights to rome", "hotel booking"):
        press(CTRL, N)
        time.sleep(0.2)
        write(text)
        time.sleep(1.5)
    press(CTRL, MINUS)
    time.sleep(3)
    spread()
    frame = place()
    corner = (frame.left + 45, frame.bottom - 45)
    click(corner)
    # The first click only lets go of a selection, so these two make the double-click.
    time.sleep(1)
    for _ in range(2):
        user32.mouse_event(2, 0, 0, 0, 0)
        user32.mouse_event(4, 0, 0, 0, 0)
        time.sleep(0.05)
    time.sleep(0.5)
    write("travel")
    screenshot("typing a title in an empty space")
    press(ENTER)
    wait("group added with a title", lambda: number("SELECT count(*) FROM groups WHERE title = 'travel'") == 1)
    joined = (
        "SELECT count(*) FROM places p JOIN groups g ON g.id = p.group_id WHERE g.title = 'travel'"
    )
    wait("loose notes move to the title they fit", lambda: number(joined) == 2, seconds=40)
    time.sleep(1)
    screenshot("canvas with a title of its own")


def done_deleted_and_moved():
    """Marks a note as done, deletes another, and drags a group by its title, all on the canvas."""
    places, on_screen = spread()
    group = number("SELECT id FROM groups WHERE title = 'my planets'")
    done, deleted = [note for note in places if places[note][0] == group][:2]
    right_click(on_screen(*places[done][1:]))
    screenshot("menu of a note")
    press(ENTER)
    wait("note marked as done", lambda: number(f"SELECT done FROM notes WHERE id = {done}") == 1)
    time.sleep(0.5)
    screenshot("a note that is done")

    count = "SELECT count(*) FROM notes WHERE deleted_at IS NULL"
    before = number(count)
    for keys, left in ([ENTER], before), ([TAB, ENTER], before - 1):
        # The box starts at Cancel, and Delete is next to it.
        right_click(on_screen(*places[deleted][1:]))
        press(DOWN)
        press(ENTER)
        time.sleep(0.5)
        screenshot("asking before deleting")
        for key in keys:
            press(key)
        wait(f"{left} notes left of {before}", lambda: number(count) == left)
        time.sleep(1)
    if number(f"SELECT deleted_at IS NULL FROM notes WHERE id = {deleted}"):
        sys.exit("FAILED: another note was deleted")

    places, on_screen = spread()
    if deleted in places:
        sys.exit("FAILED: the deleted note still has a place")
    members = [(x, y) for other, x, y in places.values() if other == group]
    middle = (min(x for x, _ in members) + max(x for x, _ in members)) / 2
    x, y = on_screen(middle, min(y for _, y in members) - 80 - 24)
    frame = place()
    drag((x, y - 14), (frame.right - 45, frame.bottom - 45), "moving a group")

    def distances():
        now, _ = spread()
        moved = {(now[n][1] - x, now[n][2] - y) for n, (g, x, y) in places.items() if g == group}
        stayed = all(now[note] == spot for note, spot in places.items() if spot[0] != group)
        return moved if stayed and all(now[note][0] == places[note][0] for note in places) else set()

    wait("group moved as a whole", lambda: len(distances()) == 1 and distances() != {(0, 0)})
    if number(f"SELECT count(*) FROM groups WHERE id = {group} AND title = 'my planets'") != 1:
        sys.exit("FAILED: the moved group lost its name")
    screenshot("canvas after moving a group")


def title_of(group):
    """Where the title of a group is on screen, while the canvas shows everything."""
    places, on_screen = spread()
    members = [(x, y) for other, x, y in places.values() if other == group]
    middle = (min(x for x, _ in members) + max(x for x, _ in members)) / 2
    x, y = on_screen(middle, min(y for _, y in members) - 80 - 24)
    return x, y - 14


def cluster(title):
    """The id of a group, and its title and notes in the order they are exported."""
    group = number(f"SELECT id FROM groups WHERE title = '{title}'")
    connection = sqlite3.connect(DATABASE)
    texts = [text for text, in connection.execute(
        "SELECT n.content FROM notes n JOIN places p ON p.note_id = n.id"
        f" WHERE p.group_id = {group} AND n.deleted_at IS NULL ORDER BY n.id"
    )]
    connection.close()
    return group, [title, *texts]


def export(title, name, picture, as_text=False):
    """Exports a group through the dialog that Windows shows, or closes that without a name."""
    right_click(title)
    press(DOWN)
    press(DOWN)
    press(ENTER)
    dialog = lambda: user32.FindWindowW("#32770", "Export notes")
    wait("dialog for exporting opens", lambda: bool(dialog()))
    time.sleep(2)
    screenshot(picture)
    if name is None:
        press(ESCAPE)
        wait("dialog for exporting closes", lambda: not dialog())
        time.sleep(0.5)
        return
    write(name)
    time.sleep(0.5)
    if as_text:
        # The kind of file comes after its name, and starts at Word.
        press(TAB)
        time.sleep(0.3)
        # Its first letter picks "Text file". Enter does nothing there, but Alt+S is the Save button.
        write("t")
        time.sleep(0.5)
        screenshot(f"{picture} chosen")
        press(ALT, S)
    else:
        press(ENTER)
    wait("dialog for exporting closes", lambda: not dialog())
    time.sleep(0.5)
    screenshot(f"{picture} done")


def whole_cluster():
    """Copies, exports, lists and deletes a group with its menu."""
    group, texts = cluster("my planets")
    title = title_of(group)
    right_click(title)
    screenshot("menu of a cluster")
    press(DOWN)
    press(ENTER)

    time.sleep(1)
    screenshot("notes copied")

    def check(what, text, texts=texts):
        at = 0
        for part in texts:
            found = text.find(part, at)
            if found < 0:
                screenshot("failure")
                sys.exit(f"FAILED: {what} lacks {part!r}, or not in this order: {text!r}")
            at = found + len(part)
        print(f"{what}: title and {len(texts) - 1} notes in order", flush=True)

    # Not read with a window of its own, which would take the keyboard from the app.
    command = ["powershell", "-NoProfile", "-Command", "Get-Clipboard -Raw"]
    check("clipboard", subprocess.run(command, capture_output=True, text=True).stdout)

    folder = Path(tempfile.mkdtemp())

    def saved(name):
        time.sleep(1)
        found = [file.name for file in folder.iterdir()]
        if name not in found:
            screenshot("failure")
            sys.exit(f"FAILED: {name} was not saved, but {found}")
        return folder / name

    export(title, None, "export")
    if not visible():
        sys.exit("FAILED: closing the dialog hid the window")
    export(title, str(folder / "typed.txt"), "export with a typed ending")
    check("text file", saved("typed.txt").read_text(encoding="utf-8-sig"))
    # Without an ending, it becomes a Word document.
    export(title, str(folder / "planets"), "export as a document")
    document = zipfile.ZipFile(saved("planets.docx")).read("word/document.xml")
    check("Word document", document.decode("utf-8"))

    listed = f"SELECT count(*) FROM groups WHERE id = {group} AND listed"
    before = spread()[0]
    right_click(title)
    press(ENTER)
    wait("cluster shown as a list", lambda: number(listed) == 1)
    time.sleep(1)
    screenshot("cluster as a list")
    # The list is under the same title.
    right_click(title)
    screenshot("menu of a list")
    press(ENTER)
    wait("cluster shown as cards again", lambda: number(listed) == 0)
    # The page hears of it a moment later, and only then is there a new place for everything.
    time.sleep(0.5)
    if spread()[0] != before:
        sys.exit("FAILED: the list moved notes")

    count = "SELECT count(*) FROM notes WHERE deleted_at IS NULL"
    before = number(count)
    for keys, left in ([ENTER], before), ([TAB, ENTER], before - len(texts) + 1):
        right_click(title)
        press(UP)
        press(ENTER)
        time.sleep(0.5)
        screenshot("warning before deleting a cluster")
        for key in keys:
            press(key)
        wait(f"{left} notes left of {before}", lambda: number(count) == left)
        time.sleep(1)
    if number(f"SELECT count(*) FROM groups WHERE id = {group}"):
        sys.exit("FAILED: the deleted cluster is still there")
    screenshot("canvas without the cluster")

    other, texts = cluster("travel")
    export(title_of(other), str(folder / "chosen"), "export as text", as_text=True)
    check("chosen text file", saved("chosen.txt").read_text(encoding="utf-8-sig"), texts)


def welcome():
    """Someone new finds the canvas with the mouse, sees the examples there, and removes them."""
    examples = "SELECT count(*) FROM notes WHERE example AND deleted_at IS NULL"
    wait("examples for someone new", lambda: number(examples) == 9)
    time.sleep(1)
    screenshot("first start")
    frame = place()
    click((frame.left + 50, frame.top + 18))
    found = "SELECT count(*) FROM settings WHERE key = 'welcome' AND value = 'no'"
    wait("the button opens the canvas", lambda: number(found) == 1)
    time.sleep(1)
    screenshot("canvas with the examples")
    if placed() != 9:
        sys.exit(f"FAILED: {placed()} examples are in a group")
    # In the line at the bottom, which is in the middle of the window.
    click(((frame.left + frame.right) // 2 + 156, frame.bottom - 37))
    wait("one click removes the examples", lambda: number(examples) == 0)
    time.sleep(1)
    screenshot("canvas without the examples")
    if number("SELECT count(*) FROM groups") or number("SELECT count(*) FROM places"):
        sys.exit("FAILED: the examples left something behind")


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


def start(executable, recording=None):
    """Starts the app, with a recording to hear in place of the microphone."""
    environment = dict(os.environ)
    if recording:
        environment["NOTECLUSTER_MICROPHONE"] = str(RECORDINGS / recording)
    app = subprocess.Popen([executable], env=environment)
    wait("start to page in front", in_front)
    time.sleep(1)
    return app


def stop(app):
    app.kill()
    app.wait()
    time.sleep(2)


def voice(executable):
    """Talks to the app in English and Turkish. The computer that tests this has no microphone."""
    app = start(executable, "tomorrow-en.wav")
    before = memory(app, "before talking")
    count = number("SELECT count(*) FROM reminders")
    press(CTRL, M)
    time.sleep(1)
    screenshot("offer to download speech to text")
    press(CTRL, M)
    time.sleep(3)
    screenshot("downloading speech to text")
    wait("speech model fetched", lambda: any(MODELS.glob("nemotron*/encoder.onnx.data")), seconds=600)
    time.sleep(1)
    screenshot("speech to text is ready")

    # The recording takes 4 seconds, and goes on with silence.
    clock = time.perf_counter()
    hold(5, CTRL, M)
    screenshot("after talking")
    said = "Remind me tomorrow at eleven to call the dentist"
    wait("English speech written down", lambda: notes()[-1].rstrip(".") == said, seconds=30)
    print(f"from the first press to the whole note: {time.perf_counter() - clock:.1f} s", flush=True)
    wait("spoken reminder set", lambda: number("SELECT count(*) FROM reminders") == count + 1)
    time.sleep(1)
    screenshot("a note by voice")
    during = memory(app, "after talking, with the speech model")

    # The model is in memory now, so words come while someone is still talking.
    press(CTRL, N)
    time.sleep(0.3)
    written = len(notes())
    press(CTRL, M)
    wait("first words after opening the microphone", lambda: len(notes()) > written)
    if len(notes()[-1]) >= len(said):
        sys.exit("FAILED: the words only came at the end")
    screenshot("while talking")
    # The page goes away in the middle of the sentence, and what was said until then is kept.
    press(ESCAPE)
    wait("Esc hides the page while talking", lambda: not visible())
    time.sleep(3)
    kept = notes()[-1]
    print("kept after Esc:", kept, flush=True)
    # The word that was cut off can come out as another one.
    if not kept.startswith("Remind") or len(kept) >= len(said):
        sys.exit(f"FAILED: unexpected words {kept!r}")
    time.sleep(125)
    after = memory(app, "two minutes after talking")
    if during - before < 100 or after - before > (during - before) / 2:
        sys.exit("FAILED: the speech model did not leave memory")
    stop(app)

    app = start(executable, "monday-tr.wav")
    count = number("SELECT count(*) FROM reminders")
    hold(5, CTRL, M)
    said = "Her pazartesi dokuz buçukta hatırlat"
    wait("Turkish speech written down", lambda: notes()[-1].rstrip(".") == said, seconds=30)
    wait("spoken Turkish reminder set", lambda: number("SELECT count(*) FROM reminders") == count + 1)
    stop(app)

    app = start(executable)
    press(CTRL, M)
    time.sleep(2)
    screenshot("without a microphone")
    write("still typing")
    wait("typing works without a microphone", lambda: notes()[-1] == "still typing")
    stop(app)


def memory(app, when):
    parent = psutil.Process(app.pid)
    used = sum(
        process.memory_info().private for process in [parent, *parent.children(recursive=True)]
    )
    print(f"private memory {when}: {used / 2**20:.0f} MB", flush=True)
    return used / 2**20


def screenshot(name):
    ImageGrab.grab().save(Path(sys.argv[2], f"{name}.png"))


def main():
    executable = sys.argv[1]
    Path(sys.argv[2]).mkdir(parents=True, exist_ok=True)

    stranger = user32.FindWindowW(None, TITLE)
    if stranger:
        print("a window with the app's title, before the app started:", describe(stranger), flush=True)

    # The first start on a computer sets up the browser component, which can take many seconds.
    app = subprocess.Popen([executable])
    wait("very first start to page in front", in_front, seconds=90)
    welcome()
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
    groups_by_hand()
    done_deleted_and_moved()
    whole_cluster()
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
    icon = (frame.right - 110, frame.top + 18)
    drag(icon, (icon[0] + 69, icon[1]), "transparency slider")
    chosen = "SELECT ifnull(max(value), 0) FROM settings WHERE key = 'transparency'"
    wait("transparency set in one drag", lambda: 48 <= int(number(chosen)) <= 52)
    app.kill()
    app.wait()
    time.sleep(2)
    app = subprocess.Popen([executable])
    wait("full start while pinned and see-through", in_front)
    pin_and_transparency()
    stop(app)
    voice(executable)

    # The model must not slow down opening the app, so compare starts with and without it.
    model = next(MODELS.glob("embedding*"))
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


if __name__ == "__main__":
    main()
