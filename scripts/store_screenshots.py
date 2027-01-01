"""Takes the pictures for the app's page in the Microsoft Store, of the real app with made-up notes.

It deletes the notes on the computer it runs on, so only run it on one made for testing. The
"Store screenshots" workflow does that.

Usage: python scripts/store_screenshots.py <path to notecluster.exe> <folder for the pictures>
"""

import ctypes
import os
import shutil
import sqlite3
import struct
import subprocess
import sys
import time
from pathlib import Path

import smoke_test
from smoke_test import (
    CTRL, DATABASE, ENTER, M, MINUS, MODELS, N, by_meaning, click, in_front, notes, number, page,
    press, spread, stop, user32, wait,
)

SCREEN = (1920, 1080)
# Behind the window, so that nothing of the computer shows.
BACKDROP = "#dfe5fb"
# The pictures are shown small, so Windows shows everything larger than usual, in percent.
SIZES = [100, 125, 150, 175, 200, 225]
WANTED = 175
# What the window measures before Windows makes it larger. The canvas gets most of the screen.
PAGE = (860, 520)
CANVAS = None
ALT, LEFT = 0x12, 0x25

ENGLISH = {
    "notes": [
        "pasta with roasted tomatoes and basil",
        "lentil soup, more cumin next time",
        "try the lemon cake recipe again",
        "buy flour, eggs and butter for baking",
        "flights to Lisbon in May",
        "book a hotel near the old town in Lisbon",
        "day trip from Lisbon to Sintra",
        "packing list for Lisbon: sun cream, adapter",
        "plant the tulip bulbs in the garden before the frost",
        "prune the roses in February",
        "water the garden every evening",
        "new paint for the garden fence",
        "novel about the lighthouse keeper",
        "finish the book about Roman history",
        "return the library books on Friday",
        "pick a detective story for the book club",
        "birthday present for my sister",
    ],
    "matches": "maybe spend the holidays in Lisbon",
    "reminder": ["buy a birthday present for Anna, remind me tomorrow at 11", "", "/checkbox",
                 "wrapping paper", "candles", "balloons"],
    "voice": ("tomorrow-en.wav", "dentist"),
}
TURKISH = {
    "notes": [
        "fırında domatesli makarna",
        "mercimek çorbasına biraz daha kimyon",
        "kek için un, yumurta ve tereyağı al",
        "ekmek hamuru sıcak yerde dursun",
        "mayısta Lizbon uçuşlarına bak",
        "Lizbon'da eski şehre yakın otel",
        "Lizbon'dan trenle Sintra gezisi",
        "Lizbon için bavul listesi: güneş kremi, adaptör",
        "bahçeye lale soğanı dik",
        "bahçedeki gülleri şubatta buda",
        "bahçe çitini boya",
        "bahçeyi her akşam sula",
        "deniz feneri bekçisini anlatan roman",
        "Roma tarihi kitabını bitir",
        "kütüphane kitaplarını cuma günü geri ver",
        "kitap kulübü için yeni roman seç",
        "ablama doğum günü hediyesi",
    ],
    "matches": "belki yazın Lizbon'a giderim",
    "reminder": ["yarın 11'de Ayşe'ye doğum günü hediyesi almayı hatırlat", "", "/checkbox",
                 "hediye paketi", "mumlar", "balonlar"],
    "voice": ("monday-tr.wav", "hatırlat"),
}


class Mode(ctypes.Structure):
    _fields_ = [
        ("name", ctypes.c_wchar * 32), ("versions", ctypes.c_ushort * 2), ("size", ctypes.c_ushort),
        ("extra", ctypes.c_ushort), ("fields", ctypes.c_ulong), ("other", ctypes.c_byte * 16),
        ("printer", ctypes.c_short * 5), ("form", ctypes.c_wchar * 32), ("pixels", ctypes.c_ushort),
        ("bits", ctypes.c_ulong), ("width", ctypes.c_ulong), ("height", ctypes.c_ulong),
        ("flags", ctypes.c_ulong), ("frequency", ctypes.c_ulong), ("rest", ctypes.c_ulong * 8),
    ]


class Input(ctypes.Structure):
    class Keyboard(ctypes.Structure):
        _fields_ = [
            ("key", ctypes.c_ushort), ("scan", ctypes.c_ushort), ("flags", ctypes.c_ulong),
            ("time", ctypes.c_ulong), ("extra", ctypes.c_void_p), ("padding", ctypes.c_ulong * 2),
        ]

    _fields_ = [("kind", ctypes.c_ulong), ("keyboard", Keyboard)]


def write(text):
    """Types any letter, whether or not the keyboard layout has it."""
    for character in text:
        for flags in (4, 6):
            event = Input(1, Input.Keyboard(0, ord(character), flags, 0, None))
            user32.SendInput(1, ctypes.byref(event), ctypes.sizeof(event))
        time.sleep(0.02)


def set_screen(size):
    mode = Mode()
    mode.size = ctypes.sizeof(Mode)
    user32.EnumDisplaySettingsW(None, -1, ctypes.byref(mode))
    mode.width, mode.height = size
    mode.fields = 0x180000
    result = user32.ChangeDisplaySettingsW(ctypes.byref(mode), 0)
    print("screen:", screen(), "result:", result, flush=True)


def screen():
    return user32.GetSystemMetrics(0), user32.GetSystemMetrics(1)


def enlarge():
    """Does what the Scale setting of Windows does. Windows has no documented way to do it."""
    paths, modes = ctypes.c_uint32(), ctypes.c_uint32()
    user32.GetDisplayConfigBufferSizes(2, ctypes.byref(paths), ctypes.byref(modes))
    path = (ctypes.c_byte * (72 * paths.value))()
    mode = (ctypes.c_byte * (64 * modes.value))()
    user32.QueryDisplayConfig(2, ctypes.byref(paths), path, ctypes.byref(modes), mode, None)
    adapter_low, adapter_high, source = struct.unpack_from("<LlL", path)
    # The smallest, current and largest size, counted from the one Windows recommends.
    sizes = ctypes.create_string_buffer(struct.pack("<lLLlLlll", -3, 32, adapter_low, adapter_high, source, 0, 0, 0), 32)
    result = user32.DisplayConfigGetDeviceInfo(sizes)
    smallest, current, largest = struct.unpack_from("<lll", sizes, 20)
    print("sizes:", smallest, current, largest, "result:", result, flush=True)
    chosen = min(SIZES.index(WANTED) + smallest, largest)
    request = ctypes.create_string_buffer(struct.pack("<lLLlLl", -4, 24, adapter_low, adapter_high, source, chosen), 24)
    result = user32.DisplayConfigSetDeviceInfo(request)
    print("enlarged, result:", result, flush=True)
    if result:
        # Everything also looks larger on a small screen.
        set_screen((1366, 768))
    time.sleep(3)


def larger():
    """How many pixels of the screen one of the app's takes."""
    return user32.GetDpiForWindow(ctypes.c_void_p(page())) / 96


def start(executable, size, recording=None):
    environment = dict(os.environ)
    if recording:
        environment["NOTECLUSTER_MICROPHONE"] = str(smoke_test.RECORDINGS / recording)
    app = subprocess.Popen([executable], env=environment)
    wait("the page opens", in_front, seconds=90)
    room = [length - 80 for length in screen()]
    window = [min(round(length * larger()), most) for length, most in zip(size or room, room)]
    left, top = ((length - part) // 2 for length, part in zip(screen(), window))
    user32.SetWindowPos(ctypes.c_void_p(page()), None, left, top, *window, 0x44)
    time.sleep(1.5)
    print("window:", window, "larger:", larger(), flush=True)
    return app


def on_screen(places, x, y):
    """Where a place on the canvas is, with every note in view."""
    across = [x for _, x, _ in places.values()]
    down = [y for _, _, y in places.values()]
    left, right, top, bottom = min(across) - 120, max(across) + 120, min(down) - 80, max(down) + 80
    frame = smoke_test.place()
    width, height = (frame.right - frame.left) / larger(), (frame.bottom - frame.top) / larger()
    # The same sums as `fit` in src/scene.ts.
    scale = min((width - 80) / (right - left), (height - 150) / (bottom - top), 1) * larger()
    return (
        round((frame.left + frame.right) / 2 + (x - (left + right) / 2) * scale),
        round((frame.top + frame.bottom) / 2 + (y - (top + bottom) / 2) * scale),
    )


def take(name):
    # The mouse would show what is under it.
    user32.SetCursorPos(2, 2)
    time.sleep(0.7)
    smoke_test.screenshot(name)


def pictures(executable, language, words):
    shutil.rmtree(DATABASE.parent, ignore_errors=True)
    stop(start(executable, CANVAS))
    connection = sqlite3.connect(DATABASE)
    # The examples for someone new.
    connection.execute("DELETE FROM notes")
    connection.execute("DELETE FROM places")
    connection.execute("DELETE FROM groups")
    connection.execute("UPDATE settings SET value = 'no' WHERE key = 'welcome'")
    connection.executemany("INSERT INTO notes (content) VALUES (?)", [(note,) for note in words["notes"]])
    connection.commit()
    connection.close()

    app = start(executable, CANVAS)
    wait("notes grouped by meaning", by_meaning, seconds=300)
    press(CTRL, MINUS)
    time.sleep(3)
    places = spread()[0]
    take(f"{language} 1 all notes")
    titles = "SELECT group_concat(title || ': ' || (SELECT count(*) FROM places WHERE group_id = g.id), ', ') FROM groups g"
    print(language, "groups:", number(titles), flush=True)
    first = next(note for note, (group, _, _) in places.items() if group is not None)
    # Beside the note, but still in its group.
    x, y = on_screen(places, *places[first][1:])
    click((x + 2, y - 2))
    time.sleep(1.5)
    take(f"{language} 2 after a click on a group")
    stop(app)

    recording, last_word = words["voice"]
    app = start(executable, PAGE, recording)
    write(words["matches"])
    time.sleep(3)
    take(f"{language} 3 matching notes")

    press(CTRL, N)
    press(CTRL, M)
    time.sleep(1)
    if not any(MODELS.glob("nemotron*/encoder.onnx.data")):
        press(CTRL, M)
        wait("speech model fetched", lambda: any(MODELS.glob("nemotron*/encoder.onnx.data")), seconds=600)
        time.sleep(1)
        press(CTRL, M)
    wait("words are written down", lambda: last_word in notes()[-1], seconds=40)
    time.sleep(1.5)
    take(f"{language} 5 notes by voice")
    press(CTRL, M)
    time.sleep(1)

    press(CTRL, N)
    for index, line in enumerate(words["reminder"]):
        if index:
            press(ENTER)
            time.sleep(0.2)
        write(line)
    time.sleep(1)
    press(CTRL, N)
    time.sleep(1)
    stop(app)
    # While someone types, Windows underlines the words of languages that this computer doesn't have.
    app = start(executable, PAGE)
    press(ALT, LEFT)
    time.sleep(2)
    take(f"{language} 4 reminder and checkboxes")
    stop(app)


def main():
    executable = sys.argv[1]
    Path(sys.argv[2]).mkdir(parents=True, exist_ok=True)
    # Otherwise Windows gives this script the sizes from before it made everything larger.
    user32.SetProcessDpiAwarenessContext(ctypes.c_void_p(-4))
    set_screen(SCREEN)
    enlarge()
    user32.ShowWindow(ctypes.c_void_p(user32.FindWindowW("Shell_TrayWnd", None)), 0)
    backdrop = subprocess.Popen(
        [sys.executable, "-c", "import tkinter as t; w = t.Tk(); w.attributes('-fullscreen', True);"
         f" w.configure(bg='{BACKDROP}'); w.mainloop()"]
    )
    time.sleep(3)
    try:
        pictures(executable, "en", ENGLISH)
        pictures(executable, "tr", TURKISH)
    finally:
        backdrop.kill()


main()
