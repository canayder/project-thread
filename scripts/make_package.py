"""Puts the built app in a package for the Microsoft Store. Run it on Windows after the build.

The Store signs the package itself, so this one is not signed. Windows only installs it from the
Store, or signed with a certificate that the computer trusts.

Usage: python scripts/make_package.py <the .msix file to make>
"""

import json
import os
import shutil
import subprocess
import sys
from pathlib import Path

SOURCE = Path(__file__).parent.parent / "src-tauri"
RELEASE = SOURCE / "target" / "release"


def tool(name):
    kits = Path(os.environ["ProgramFiles(x86)"], "Windows Kits", "10", "bin")
    found = kits.glob(f"10.*/x64/{name}.exe")
    newest = max(found, key=lambda path: [int(part) for part in path.parts[-3].split(".")], default=None)
    if not newest:
        sys.exit(f"{name} was not found. Install the Windows SDK.")
    return newest


def main():
    target = Path(sys.argv[1]).resolve()
    target.parent.mkdir(parents=True, exist_ok=True)
    folder = RELEASE / "package"
    shutil.rmtree(folder, ignore_errors=True)
    assets = folder / "Assets"
    assets.mkdir(parents=True)

    shutil.copy(RELEASE / "notecluster.exe", folder)
    resources = json.loads((SOURCE / "tauri.windows.conf.json").read_text())["bundle"]["resources"]
    for source, name in resources.items():
        shutil.copy(SOURCE / source, folder / name)
    for icon in (SOURCE / "icons" / "store").iterdir():
        shutil.copy(icon, assets)
        if "targetsize" in icon.name:
            # Without these, Windows puts the icon on a plate of its own in the taskbar.
            for theme in ("unplated", "lightunplated"):
                shutil.copy(icon, assets / f"{icon.stem}_altform-{theme}.png")

    version = json.loads((SOURCE / "tauri.conf.json").read_text(encoding="utf-8"))["version"]
    manifest = (SOURCE / "store" / "AppxManifest.xml").read_text(encoding="utf-8")
    if manifest.count('Version="0.0.0.0"') != 1:
        sys.exit("The manifest has no place for the version")
    # The Store keeps the last number for itself.
    manifest = manifest.replace('Version="0.0.0.0"', f'Version="{version}.0"')
    (folder / "AppxManifest.xml").write_text(manifest, encoding="utf-8")

    makepri = tool("makepri")
    config = RELEASE / "priconfig.xml"
    subprocess.run([makepri, "createconfig", "/cf", config, "/dq", "en-us", "/o"], check=True)
    # Otherwise the icons for other screens end up in packages of their own, which are not there.
    text = config.read_text(encoding="utf-8")
    start, end = text.find("<packaging>"), text.find("</packaging>")
    if start >= 0:
        config.write_text(text[:start] + text[end + len("</packaging>"):], encoding="utf-8")
    index = folder / "resources.pri"
    subprocess.run([makepri, "new", "/pr", folder, "/cf", config, "/of", index, "/o"], check=True)
    subprocess.run([tool("makeappx"), "pack", "/d", folder, "/p", target, "/o"], check=True)
    print(f"{target}: {target.stat().st_size / 2**20:.1f} MB")


main()
