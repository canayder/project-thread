"""Tries the package for the Microsoft Store on Windows, once it is installed.

The directly installed app must have been there first, with notes in it. This uninstalls the package
at the end, so only run it on a computer made for testing.

Usage: python scripts/package_test.py <folder for screenshots>
"""

import os
import sqlite3
import subprocess
import sys
import time
import winreg
from pathlib import Path

import psutil

import smoke_test
from smoke_test import (
    CTRL, ESCAPE, M, N, SHIFT, SPACE, hold, in_front, notes, number, press, reminders, screenshot,
    visible, wait, write,
)

FAMILY = "CanMakes.Notecluster_c8vb2p98mx78t"
APP_ID = f"{FAMILY}!App"
# Where Windows really puts what the app writes to its folders.
PRIVATE = Path(os.environ["LOCALAPPDATA"], "Packages", FAMILY)
IDENTIFIER = "com.canmakes.notecluster"
INSTALLED = smoke_test.DATABASE
INSTALLED_MODELS = smoke_test.MODELS


def processes():
    return [process for process in psutil.process_iter(["name"]) if process.info["name"] == "notecluster.exe"]


def launch():
    """What the Start menu does."""
    subprocess.run(["explorer.exe", rf"shell:AppsFolder\{APP_ID}"], check=False)


def stop():
    for process in processes():
        process.kill()
        process.wait()
    time.sleep(2)


def everything(database):
    connection = sqlite3.connect(database)
    try:
        return [
            connection.execute(f"SELECT * FROM {table} ORDER BY 1").fetchall()
            for table in ("notes", "settings", "places", "groups")
        ]
    finally:
        connection.close()


def set_microphone(recording):
    """For apps that Windows itself starts, a variable has to be the user's."""
    with winreg.OpenKey(winreg.HKEY_CURRENT_USER, "Environment", 0, winreg.KEY_SET_VALUE) as key:
        name = "NOTECLUSTER_MICROPHONE"
        if recording:
            winreg.SetValueEx(key, name, 0, winreg.REG_SZ, str(smoke_test.RECORDINGS / recording))
        else:
            winreg.DeleteValue(key, name)
    # Tells Windows to read it again.
    answer = smoke_test.ctypes.c_ulong()
    smoke_test.user32.SendMessageTimeoutW(0xFFFF, 0x1A, 0, "Environment", 2, 5000, smoke_test.ctypes.byref(answer))


def startup():
    """Whether Windows starts the app at sign-in. 2 stands for yes."""
    path = (
        r"Software\Classes\Local Settings\Software\Microsoft\Windows\CurrentVersion\AppModel"
        rf"\SystemAppData\{FAMILY}\Notecluster"
    )
    with winreg.OpenKey(winreg.HKEY_CURRENT_USER, path) as key:
        return winreg.QueryValueEx(key, "State")[0]


def main():
    Path(sys.argv[1]).mkdir(parents=True, exist_ok=True)
    # The helpers save screenshots in the folder that is the second argument of their own test.
    sys.argv.insert(1, "")
    kept = everything(INSTALLED)
    written = notes()
    if not written:
        sys.exit("FAILED: the directly installed app has no notes to bring over")

    set_microphone("tomorrow-en.wav")
    smoke_test.DATABASE = PRIVATE / "LocalCache" / "Roaming" / IDENTIFIER / "project-thread.sqlite"
    smoke_test.MODELS = PRIVATE / "LocalCache" / "Local" / IDENTIFIER
    smoke_test.APP_ID, smoke_test.SCHEME = APP_ID, "notecluster"

    launch()
    wait("very first start of the package", in_front, seconds=90)
    screenshot("package, first start")
    if notes() != written:
        sys.exit(f"FAILED: the notes that came over are {notes()}")
    if everything(smoke_test.DATABASE)[2:] != kept[2:]:
        sys.exit("FAILED: the notes that came over have other places")
    print("starts with Windows:", startup(), flush=True)
    if startup() != 2:
        sys.exit("FAILED: Windows will not start the app at sign-in")

    speech = "nemotron*/encoder.onnx.data"
    wait("the models came over", lambda: any(smoke_test.MODELS.glob(speech)), seconds=60)
    copies = {path.name: path.stat().st_nlink for path in smoke_test.MODELS.glob("*/*.onnx*")}
    print("files of the models, and how many names each has:", copies, flush=True)

    press(CTRL, N)
    write("only in the package")
    wait("typing saved by itself", lambda: notes() == [*written, "only in the package"])
    press(ESCAPE)
    wait("Esc hides the page", lambda: not visible())
    press(CTRL, SHIFT, SPACE)
    wait("shortcut to page in front", in_front)
    press(ESCAPE)
    wait("Esc hides the page again", lambda: not visible())
    launch()
    wait("the Start menu shows the running app", in_front)
    # The second one may show the window of the first before it is gone itself.
    wait("only one app keeps running", lambda: len(processes()) == 1)

    press(CTRL, N)
    reminders()

    count = number("SELECT count(*) FROM reminders")
    press(CTRL, N)
    hold(5, CTRL, M)
    said = "Remind me tomorrow at eleven to call the dentist"
    wait("speech written down", lambda: notes()[-1].rstrip(".") == said, seconds=40)
    wait("spoken reminder set", lambda: number("SELECT count(*) FROM reminders") == count + 1)
    time.sleep(1)
    screenshot("package, a note by voice")

    for _ in range(3):
        stop()
        launch()
        wait("full start of the package", in_front)
    before = notes()
    stop()

    if everything(INSTALLED) != kept:
        sys.exit("FAILED: the package changed the notes of the directly installed app")
    if not any(INSTALLED_MODELS.glob(speech)):
        sys.exit("FAILED: the package took the models away from the directly installed app")
    set_microphone(None)
    remove = f"Get-AppxPackage {FAMILY.split('_')[0]} | Remove-AppxPackage"
    subprocess.run(["powershell", "-NoProfile", "-Command", remove], check=True)
    wait("uninstalling takes its files along", lambda: not smoke_test.DATABASE.exists())
    if everything(INSTALLED) != kept or not any(INSTALLED_MODELS.glob(speech)):
        sys.exit("FAILED: uninstalling the package touched the directly installed app")
    print(f"{len(before)} notes were in the package", flush=True)


main()
