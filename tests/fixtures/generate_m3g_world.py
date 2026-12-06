# SPDX-License-Identifier: GPL-3.0-only
"""Package the original retained M3G and Canvas preview as a MIDlet suite."""

import os
from pathlib import Path
from subprocess import run
from tempfile import TemporaryDirectory
from zipfile import ZipFile, ZipInfo

root = Path(__file__).resolve().parent
classlib_dir = root.parents[1] / "classlib"
classpath = os.pathsep.join(
    str(classlib_dir / name)
    for name in (
        "kilox-classlib-cldc.jar",
        "kilox-classlib-midp.jar",
        "kilox-classlib-shared-3d.jar",
    )
)
source = root / "m3g-world/m3gprobe/M3gWorldProof.java"
lcdui = Path("javax/microedition/lcdui")
stubs = classlib_dir / "stubs"
api = [
    root / "api-canvas" / lcdui / "Display.java",
    root / "api-canvas" / lcdui / "Displayable.java",
    root / "api-canvas-service" / lcdui / "Canvas.java",
    stubs / lcdui / "Graphics.java",
    stubs / lcdui / "Image.java",
    stubs / "javax/microedition/midlet/MIDlet.java",
]
manifest = (
    "Manifest-Version: 1.0\r\n"
    "MIDlet-Name: M3G World Probe\r\n"
    "MIDlet-Vendor: Kilox\r\n"
    "MIDlet-Version: 1.0\r\n"
    "MicroEdition-Configuration: CLDC-1.1\r\n"
    "MicroEdition-Profile: MIDP-2.0\r\n"
    "MIDlet-1: M3G World Probe,,m3gprobe.M3gWorldProof\r\n\r\n"
)

with TemporaryDirectory() as output:
    run(["javac", "--release", "8", "-g:none", "-classpath", classpath, "-d", output, source, *api], check=True)
    with ZipFile(root / "m3g-world.jar", "w", allowZip64=False) as jar:
        jar.writestr(ZipInfo("META-INF/MANIFEST.MF"), manifest)
        for compiled in sorted((Path(output) / "m3gprobe").glob("*.class")):
            code = compiled.read_bytes()
            # The probe uses only CLDC bytecodes and constants.
            jar.writestr(ZipInfo(compiled.relative_to(output).as_posix()), code[:4] + b"\x00\x00\x00\x30" + code[8:])
