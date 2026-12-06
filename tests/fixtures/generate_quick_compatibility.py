# SPDX-License-Identifier: GPL-3.0-only
"""Build the clean-room charset, profile, repeat and vendor MIDlet probe."""

import os
from pathlib import Path
from subprocess import run
from tempfile import TemporaryDirectory
from zipfile import ZipFile, ZipInfo

root = Path(__file__).resolve().parent
classlib = root.parents[1] / "classlib"
classpath = os.pathsep.join(
    str(classlib / name)
    for name in (
        "kilox-classlib-cldc.jar",
        "kilox-classlib-midp.jar",
        "kilox-classlib-shared-3d.jar",
    )
)
lcdui = Path("javax/microedition/lcdui")
sources = [
    root / "java/QuickCompatibilityMidlet.java",
    root / "api-canvas" / lcdui / "Display.java",
    root / "api-canvas" / lcdui / "Displayable.java",
    classlib / "stubs" / lcdui / "Canvas.java",
    classlib / "stubs" / lcdui / "Graphics.java",
    classlib / "stubs" / lcdui / "Image.java",
    classlib / "stubs" / "javax/microedition/midlet/MIDlet.java",
]
manifest = (
    "Manifest-Version: 1.0\r\n"
    "MIDlet-Name: Quick Compatibility Probe\r\n"
    "MIDlet-Version: 1.0\r\n"
    "MIDlet-Vendor: Kilox\r\n"
    "MicroEdition-Configuration: CLDC-1.1\r\n"
    "MicroEdition-Profile: MIDP-2.0\r\n"
    "MIDlet-1: Quick Compatibility Probe,,QuickCompatibilityMidlet\r\n\r\n"
)

with TemporaryDirectory() as output:
    run(["javac", "--release", "8", "-g:none", "-classpath", classpath,
         "-d", output, *sources], check=True)
    with ZipFile(root / "quick-compatibility.jar", "w", allowZip64=False) as jar:
        jar.writestr(ZipInfo("META-INF/MANIFEST.MF"), manifest)
        for file in sorted(Path(output).glob("QuickCompatibilityMidlet*.class")):
            code = file.read_bytes()
            jar.writestr(ZipInfo(file.name), code[:4] + b"\x00\x00\x00\x30" + code[8:])
