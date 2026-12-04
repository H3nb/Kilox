# SPDX-License-Identifier: GPL-3.0-only
"""Build the original CLDC 1.1 wall-clock and locale probe with javac 17."""
from pathlib import Path
from subprocess import run
from tempfile import TemporaryDirectory
from zipfile import ZipFile, ZipInfo

root = Path(__file__).resolve().parent
lcdui = Path("javax/microedition/lcdui")
sources = [
    root / "java/WallClockMidlet.java",
    root / "api-canvas" / lcdui / "Display.java",
    root / "api-canvas" / lcdui / "Displayable.java",
    root / "api-canvas-service" / lcdui / "Canvas.java",
    root / "api-graphics-drawing" / lcdui / "Graphics.java",
    *sorted((root / "api-lifecycle").rglob("*.java")),
]

with TemporaryDirectory() as output:
    run(["javac", "--release", "8", "-g:none", "-d", output, *sources], check=True)
    with ZipFile(root / "wall-clock-midlet.jar", "w", allowZip64=False) as jar:
        manifest = ZipInfo("META-INF/MANIFEST.MF")
        manifest.create_system = 0
        jar.writestr(manifest, (
            "Manifest-Version: 1.0\r\n"
            "MIDlet-Name: Wall Clock Probe\r\n"
            "MIDlet-Vendor: Kilox\r\n"
            "MIDlet-Version: 1.0\r\n"
            "MIDlet-1: Wall Clock Probe,,WallClockMidlet\r\n"
            "MicroEdition-Configuration: CLDC-1.1\r\n"
            "MicroEdition-Profile: MIDP-2.0\r\n\r\n"
        ))
        for name in ("WallClockMidlet.class", "WallClockCanvas.class"):
            code = (Path(output) / name).read_bytes()
            entry = ZipInfo(name)
            entry.create_system = 0
            # This fixture uses only CLDC bytecodes and constants. Select the 48.0 verifier.
            jar.writestr(entry, code[:4] + bytes([0, 0, 0, 48]) + code[8:])
