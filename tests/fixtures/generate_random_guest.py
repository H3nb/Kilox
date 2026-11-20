# SPDX-License-Identifier: GPL-3.0-only
"""Package the original CLDC-version Random guest proof classes."""

from __future__ import annotations

import hashlib
import sys
import zipfile
from pathlib import Path


ROOT = Path(__file__).parent
OUTPUT = ROOT / "random-guest-48_0.jar"
CLASS_FILES = (
    "RandomGuestProof.class",
    "RandomGuestProof$ScriptedRandom.class",
)
EXPECTED_MAJOR = 48


def main() -> None:
    if len(sys.argv) != 2:
        raise SystemExit("usage: python tests/fixtures/generate_random_guest.py <compiled-class-dir>")
    compiled = Path(sys.argv[1])
    entries: list[tuple[str, bytes]] = []
    for name in CLASS_FILES:
        data = (compiled / name).read_bytes()
        if len(data) < 8 or data[:4] != b"\xca\xfe\xba\xbe":
            raise SystemExit(f"invalid class-file header: {name}")
        minor = int.from_bytes(data[4:6], "big")
        major = int.from_bytes(data[6:8], "big")
        if (major, minor) != (EXPECTED_MAJOR, 0):
            raise SystemExit(f"expected class version {EXPECTED_MAJOR}.0, got {major}.{minor}: {name}")
        entries.append((name, data))

    with zipfile.ZipFile(OUTPUT, "w", compression=zipfile.ZIP_STORED) as archive:
        for name, data in entries:
            info = zipfile.ZipInfo(name, (1980, 1, 1, 0, 0, 0))
            info.compress_type = zipfile.ZIP_STORED
            info.create_system = 0
            info.external_attr = 0o100644 << 16
            archive.writestr(info, data)

    print(f"Wrote {OUTPUT} ({OUTPUT.stat().st_size} bytes, {hashlib.sha256(OUTPUT.read_bytes()).hexdigest()})")
    for name, data in entries:
        print(f"{name}: {len(data)} bytes, {hashlib.sha256(data).hexdigest()}")


if __name__ == "__main__":
    main()
