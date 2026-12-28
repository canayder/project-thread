"""Takes the pictures for the app's page in the Microsoft Store, of the real app with made-up notes.

It deletes the notes on the computer it runs on, so only run it on one made for testing. The
"Store screenshots" workflow does that.

Usage: python scripts/store_screenshots.py <path to notecluster.exe> <folder for the pictures>
"""

import ctypes
import os
import shutil
import sqlite3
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
# The pictures are shown small, so everything in the window is larger than usual. Each has the size
# of the window, and how much larger.
CANVAS = (1760, 980), 1.5
PAGE = (1500, 920), 2.25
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
    "matches": "a warm place for the holidays, maybe Lisbon",
    "reminder": ["call the dentist, remind me tomorrow at 11", "", "/checkbox", "book the train",
                 "send the photos to Anna", "pick up the parcel"],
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
    "matches": "tatil için sıcak bir yer, belki Lizbon",
    "reminder": ["yarın 11'de dişçiyi aramayı hatırlat", "", "/checkbox", "tren biletini al",
                 "fotoğrafları Ayşe'ye gönder", "kargoyu teslim al"],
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


def set_screen():
    mode = Mode()
    mode.size = ctypes.sizeof(Mode)
    user32.EnumDisplaySettingsW(None, -1, ctypes.byref(mode))
    mode.width, mode.height = SCREEN
    mode.fields = 0x180000
    result = user32.ChangeDisplaySettingsW(ctypes.byref(mode), 0)
    size = user32.GetSystemMetrics(0), user32.GetSystemMetrics(1)
    print("screen:", size, "result:", result, flush=True)


def start(executable, look, recording=None):
    window, zoom = look
    environment = dict(os.environ)
    environment["WEBVIEW2_ADDITIONAL_BROWSER_ARGUMENTS"] = f"--force-device-scale-factor={zoom}"
    if recording:
        environment["NOTECLUSTER_MICROPHONE"] = str(smoke_test.RECORDINGS / recording)
    app = subprocess.Popen([executable], env=environment)
    wait("the page opens", in_front, seconds=90)
    left, top = ((screen - size) // 2 for screen, size in zip(SCREEN, window))
    user32.SetWindowPos(ctypes.c_void_p(page()), None, left, top, *window, 0x44)
    time.sleep(1.5)
    return app


def take(name):
    # The mouse would show what is under it.
    user32.SetCursorPos(2, 2)
    time.sleep(0.7)
    smoke_test.screenshot(name)


def pictures(executable, language, words):
    shutil.rmtree(DATABASE.parent, ignore_errors=True)
    stop(start(executable, CANVAS))
    connection = sqlite3.connect(DATABASE)
    connection.executemany("INSERT INTO notes (content) VALUES (?)", [(note,) for note in words["notes"]])
    connection.commit()
    connection.close()

    app = start(executable, CANVAS)
    wait("notes grouped by meaning", by_meaning, seconds=300)
    press(CTRL, MINUS)
    time.sleep(3)
    places, on_screen = spread()
    take(f"{language} 1 all notes")
    titles = "SELECT group_concat(title || ': ' || (SELECT count(*) FROM places WHERE group_id = g.id), ', ') FROM groups g"
    print(language, "groups:", number(titles), flush=True)
    first = next(note for note, (group, _, _) in places.items() if group is not None)
    x, y = on_screen(*places[first][1:])
    # Beside the note, but still in its group.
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
    set_screen()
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
