# SPDX-License-Identifier: GPL-3.0-only
"""Package the original DeviceLightsMidlet class and manifest."""
from pathlib import Path
from sys import argv
from zipfile import ZIP_STORED, ZipFile, ZipInfo

class_bytes = (Path(argv[1]) / "DeviceLightsMidlet.class").read_bytes()
assert class_bytes[:8] == b"\xca\xfe\xba\xbe\x00\x03\x00\x2d"
manifest = (
    b"Manifest-Version: 1.0\r\nMIDlet-Name: Device lights proof\r\n"
    b"MIDlet-Version: 1.0\r\nMIDlet-Vendor: Kilox\r\n"
    b"MicroEdition-Configuration: CLDC-1.1\r\nMicroEdition-Profile: MIDP-2.1\r\n"
    b"MIDlet-1: Device lights proof,,DeviceLightsMidlet\r\n\r\n"
)
output = Path(__file__).resolve().parent / "device-lights-45_3.jar"
with ZipFile(output, "w", allowZip64=False) as archive:
    for name, data in (
        ("META-INF/MANIFEST.MF", manifest),
        ("DeviceLightsMidlet.class", class_bytes),
    ):
        entry = ZipInfo(name, date_time=(1980, 1, 1, 0, 0, 0))
        entry.create_system = 0
        archive.writestr(entry, data, compress_type=ZIP_STORED)
