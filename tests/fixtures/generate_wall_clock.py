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
        for name in ("WallClockMidlet.class", "WallClockCanvas.class"):
            code = (Path(output) / name).read_bytes()
            entry = ZipInfo(name)
            entry.create_system = 0
            # This fixture uses only CLDC bytecodes and constants. Select the 48.0 verifier.
            jar.writestr(entry, code[:4] + bytes([0, 0, 0, 48]) + code[8:])
