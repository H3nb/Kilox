# SPDX-License-Identifier: GPL-3.0-only
"""Copy the original access-control classes with the admitted class header."""
from pathlib import Path
from sys import argv

classes = Path(argv[1])
root = Path(__file__).resolve().parent
names = (
    "access/external/AccessCaller.class",
    "access/internal/HiddenBase.class",
    "access/internal/VisibleChild.class",
)
for name in names:
    data = bytearray((classes / name).read_bytes())
    if data[:4] != b"\xca\xfe\xba\xbe" or data[4:8] != b"\x00\x00\x00\x33":
        raise ValueError(f"{name} must be a 51.0 class file")
    data[6:8] = b"\x00\x30"
    target = root / "compiled" / name
    target.parent.mkdir(parents=True, exist_ok=True)
    target.write_bytes(data)
