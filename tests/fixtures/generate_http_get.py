# SPDX-License-Identifier: GPL-3.0-only
"""Package the original one-class MIDP HTTP GET proof."""

from __future__ import annotations

import hashlib
import sys
import zipfile
from pathlib import Path


ROOT = Path(__file__).parent
OUTPUT = ROOT / "midp-http-get-45_3.jar"
CLASS_NAME = "HttpGetProof.class"


def main() -> None:
    if len(sys.argv) != 2:
        raise SystemExit("usage: python tests/fixtures/generate_http_get.py <compiled-class-dir>")
    class_path = Path(sys.argv[1]) / CLASS_NAME
    data = class_path.read_bytes()
    if len(data) < 8 or data[:8] != b"\xca\xfe\xba\xbe\x00\x03\x00\x2d":
        raise SystemExit("expected original HttpGetProof.class at class-file version 45.3")
    with zipfile.ZipFile(OUTPUT, "w", compression=zipfile.ZIP_STORED, allowZip64=False) as archive:
        info = zipfile.ZipInfo(CLASS_NAME, (1980, 1, 1, 0, 0, 0))
        info.compress_type = zipfile.ZIP_STORED
        info.create_system = 0
        info.external_attr = 0o100644 << 16
        archive.writestr(info, data)
    with zipfile.ZipFile(OUTPUT) as archive:
        if archive.namelist() != [CLASS_NAME]:
            raise SystemExit("HTTP fixture JAR must contain only the original guest class")
    print(f"{OUTPUT.name}: {OUTPUT.stat().st_size} bytes, {hashlib.sha256(OUTPUT.read_bytes()).hexdigest()}")
    print(f"{CLASS_NAME}: {len(data)} bytes, {hashlib.sha256(data).hexdigest()}")


if __name__ == "__main__":
    main()
