# SPDX-License-Identifier: GPL-3.0-only
"""Package the original drawing applications and private clock declaration."""
from pathlib import Path
from sys import argv
from zipfile import ZIP_STORED, ZipFile, ZipInfo

classes = Path(argv[1])
root = Path(__file__).resolve().parent
packages = {
    "graphics-drawing-45_3.jar": ("GraphicsDrawingProof.class",),
    "graphics-drawing-canvas-45_3.jar": (
        "GraphicsDrawingProof.class", "GraphicsDrawingCanvas.class",
        "GraphicsDrawingMidlet.class", "org/j2mevm/probe/SessionClock.class",
    ),
}
for name, entries in packages.items():
    with ZipFile(root / name, "w", allowZip64=False) as archive:
        for entry in entries:
            info = ZipInfo(entry, date_time=(1980, 1, 1, 0, 0, 0))
            info.create_system = 0
            archive.writestr(info, (classes / entry).read_bytes(), compress_type=ZIP_STORED)
