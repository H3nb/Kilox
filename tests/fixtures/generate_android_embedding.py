# SPDX-License-Identifier: GPL-3.0-only
"""Compile and package the original Android embedding MIDlet using javac 17+."""
from pathlib import Path
from subprocess import run
from tempfile import TemporaryDirectory
from zipfile import ZIP_STORED, ZipFile, ZipInfo

root = Path(__file__).resolve().parent
lcdui = Path("javax/microedition/lcdui")
sources = [
    root / "java" / "AndroidEmbeddingMidlet.java",
    root / "api-canvas" / lcdui / "Display.java",
    root / "api-canvas" / lcdui / "Displayable.java",
    root / "api-canvas-service" / lcdui / "Canvas.java",
    root / "api-graphics-drawing" / lcdui / "Graphics.java",
    *(source for folder in ["api-lifecycle", "api-media", "api-rms"]
      for source in sorted((root / folder).rglob("*.java"))),
]
manifest = (
    b"Manifest-Version: 1.0\r\n"
    b"MIDlet-Name: Android Embedding Probe\r\n"
    b"MIDlet-Version: 1.0.0\r\n"
    b"MIDlet-Vendor: Kilox\r\n"
    b"MIDlet-1: Android Embedding Probe,,AndroidEmbeddingMidlet\r\n"
    b"MicroEdition-Profile: MIDP-2.0\r\n"
    b"MicroEdition-Configuration: CLDC-1.1\r\n\r\n"
)


def add(archive, name, data):
    entry = ZipInfo(name)
    entry.create_system = 0
    archive.writestr(entry, data, compress_type=ZIP_STORED)


with TemporaryDirectory() as output:
    run(
        ["javac", "--release", "8", "-g:none", "-d", output, *sources],
        check=True,
    )
    with ZipFile(root / "android-embedding.jar", "w", allowZip64=False) as archive:
        add(archive, "META-INF/MANIFEST.MF", manifest)
        for name in ("AndroidEmbeddingMidlet.class", "ProofCanvas.class"):
            code = (Path(output) / name).read_bytes()
            # javac 8 bytecode for this source uses only CLDC 1.1 instructions
            # and constant tags. The 48.0 header selects the supported verifier.
            add(archive, name, code[:4] + bytes([0, 0, 0, 48]) + code[8:])
