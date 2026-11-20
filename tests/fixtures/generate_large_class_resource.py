# SPDX-License-Identifier: GPL-3.0-only
"""Package the original large MIDP Class resource-stream fixture."""

from hashlib import sha256
from pathlib import Path
from sys import argv
from zipfile import ZIP_DEFLATED, ZIP_STORED, ZipFile, ZipInfo


ROOT = Path(__file__).resolve().parent
LARGE_LENGTH = 1_738_360
MANIFEST = (
    b"Manifest-Version: 1.0\n"
    b"MIDlet-Name: Large Resource Test\n"
    b"MIDlet-Version: 1.0\n"
    b"MIDlet-Vendor: Kilox Tests\n"
    b"MicroEdition-Configuration: CLDC-1.1\n"
    b"MicroEdition-Profile: MIDP-2.1\n"
    b"MIDlet-1: Resources, , assets.ResourceMidlet\n"
    b"MIDlet-2: Large Resource Array, , assets.LargeResourceArrayMidlet\n\n"
)


def large_resource() -> bytes:
    return bytes(
        (index * 73 + (index >> 8) * 11 + (index >> 16) * 37) & 255
        for index in range(LARGE_LENGTH)
    )


def add_entry(archive: ZipFile, name: str, data: bytes, method: int) -> None:
    entry = ZipInfo(name, (1980, 1, 1, 0, 0, 0))
    entry.compress_type = method
    entry.create_system = 0
    entry.external_attr = 0o100644 << 16
    archive.writestr(entry, data, compress_type=method, compresslevel=6)


def main() -> None:
    if len(argv) != 2:
        raise SystemExit(
            "usage: python tests/fixtures/generate_large_class_resource.py "
            "<compiled-class-dir>"
        )
    classes = {}
    for name in ("ResourceMidlet.class", "LargeResourceArrayMidlet.class"):
        class_file = Path(argv[1]) / "assets" / name
        class_bytes = class_file.read_bytes()
        if len(class_bytes) < 8 or class_bytes[:4] != b"\xca\xfe\xba\xbe":
            raise SystemExit(f"invalid {name} class file")
        version = (
            int.from_bytes(class_bytes[4:6], "big"),
            int.from_bytes(class_bytes[6:8], "big"),
        )
        if version != (0, 48):
            raise SystemExit(f"expected class version 48.0, got {version[1]}.{version[0]}: {name}")
        classes[name] = class_bytes

    resource = large_resource()
    output = ROOT / "large-class-resource.jar"
    with ZipFile(output, "w", allowZip64=False) as archive:
        add_entry(archive, "META-INF/MANIFEST.MF", MANIFEST, ZIP_STORED)
        add_entry(archive, "assets/ResourceMidlet.class", classes["ResourceMidlet.class"], ZIP_STORED)
        add_entry(
            archive,
            "assets/LargeResourceArrayMidlet.class",
            classes["LargeResourceArrayMidlet.class"],
            ZIP_STORED,
        )
        add_entry(archive, "assets/data.bin", bytes((2, 5, 7)), ZIP_STORED)
        add_entry(archive, "root.bin", bytes((41,)), ZIP_STORED)
        add_entry(archive, "assets/large.bin", resource, ZIP_DEFLATED)

    print(f"Resource: {len(resource)} bytes, sha256={sha256(resource).hexdigest()}")
    for name, class_bytes in classes.items():
        print(f"{name}: {len(class_bytes)} bytes, sha256={sha256(class_bytes).hexdigest()}")
    data = output.read_bytes()
    print(f"JAR: {len(data)} bytes, sha256={sha256(data).hexdigest()}")


if __name__ == "__main__":
    main()
