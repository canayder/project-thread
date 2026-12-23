"""Puts the files that run the language model in src-tauri/windows, for the installers to include.

Run it once on Windows before building. It needs the Microsoft C++ Build Tools, which the build
needs too.
"""

import hashlib
import io
import os
import shutil
import urllib.request
import zipfile
from pathlib import Path

VERSION = "1.31.1"
SHA256 = "6871ccbc97f3d5bdb4095a1dcec33aa78d56f6ed8de5980ef5fa1d9f2e7c679a"
PACKAGE = "microsoft.ml.onnxruntime"
URL = f"https://api.nuget.org/v3-flatcontainer/{PACKAGE}/{VERSION}/{PACKAGE}.{VERSION}.nupkg"
FILES = {
    "runtimes/win-x64/native/onnxruntime.dll": "onnxruntime.dll",
    "LICENSE": "onnxruntime-license.txt",
}
# ONNX Runtime needs these, and not every computer has them.
RUNTIME = ["msvcp140.dll", "msvcp140_1.dll", "vcruntime140.dll", "vcruntime140_1.dll"]

target = Path(__file__).parent.parent / "src-tauri" / "windows"
target.mkdir(exist_ok=True)

package = urllib.request.urlopen(URL, timeout=300).read()
if hashlib.sha256(package).hexdigest() != SHA256:
    raise SystemExit(f"{URL} is not the expected file")
with zipfile.ZipFile(io.BytesIO(package)) as archive:
    for source, name in FILES.items():
        (target / name).write_bytes(archive.read(source))

studio = Path(os.environ["ProgramFiles"], "Microsoft Visual Studio")
studios = [studio, Path(os.environ["ProgramFiles(x86)"], "Microsoft Visual Studio")]
folders = [
    folder
    for studio in studios
    for folder in studio.glob("*/*/VC/Redist/MSVC/*/x64/Microsoft.VC*.CRT")
    if all((folder / name).is_file() for name in RUNTIME)
]
if not folders:
    raise SystemExit("The C++ runtime files were not found. Install the Microsoft C++ Build Tools.")
newest = max(folders, key=lambda folder: folder.parent.parent.name)
for name in RUNTIME:
    shutil.copyfile(newest / name, target / name)
print(f"ONNX Runtime {VERSION} and the C++ runtime from {newest} are in {target}")
