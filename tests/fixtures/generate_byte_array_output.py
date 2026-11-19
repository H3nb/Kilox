# SPDX-License-Identifier: GPL-3.0-only
"""Package the original byte-array OutputStream proof as a stored JAR."""

from pathlib import Path
from sys import argv
from zipfile import ZIP_STORED, ZipFile, ZipInfo


APPLICATION_CLASSES = (
    "ByteArrayOutputProof.class",
    "ExposedByteArrayOutput.class",
    "CountingOutput.class",
    "BulkCountingOutput.class",
)


def class_info(data: bytes) -> tuple[str, int, int]:
    offset = 0

    def take(length: int) -> bytes:
        nonlocal offset
        end = offset + length
        if length < 0 or end > len(data):
            raise ValueError("truncated class file")
        result = data[offset:end]
        offset = end
        return result

    def u1() -> int:
        return take(1)[0]

    def u2() -> int:
        return int.from_bytes(take(2), "big")

    def u4() -> int:
        return int.from_bytes(take(4), "big")

    if u4() != 0xCAFEBABE:
        raise ValueError("bad class-file magic")
    minor, major = u2(), u2()
    count = u2()
    pool = [None] * count
    index = 1
    while index < count:
        tag = u1()
        if tag == 1:
            pool[index] = (tag, take(u2()))
        elif tag in (3, 4):
            take(4)
        elif tag in (5, 6):
            take(8)
            index += 1
        elif tag in (7, 8, 16, 19, 20):
            pool[index] = (tag, u2())
        elif tag in (9, 10, 11, 12, 17, 18):
            pool[index] = (tag, u2(), u2())
        elif tag == 15:
            pool[index] = (tag, u1(), u2())
        else:
            raise ValueError(f"unsupported constant-pool tag {tag}")
        index += 1

    u2()  # access flags
    this_class = pool[u2()]
    if this_class is None or this_class[0] != 7:
        raise ValueError("invalid this_class reference")
    name = pool[this_class[1]]
    if name is None or name[0] != 1:
        raise ValueError("invalid class-name reference")
    return name[1].decode("ascii"), major, minor


if len(argv) != 2:
    raise SystemExit("usage: generate_byte_array_output.py CLASS_DIRECTORY")

classes = Path(argv[1])
payloads = []
for filename in APPLICATION_CLASSES:
    path = classes / filename
    payload = path.read_bytes()
    name, major, minor = class_info(payload)
    if name != filename.removesuffix(".class"):
        raise ValueError(f"unexpected class name {name} in {filename}")
    if (major, minor) != (45, 3):
        raise ValueError(f"expected class-file version 45.3, got {major}.{minor}")
    payloads.append((filename, payload))

root = Path(__file__).resolve().parent
archive_path = root / "byte-array-output-45_3.jar"
with ZipFile(archive_path, "w", allowZip64=False) as archive:
    for name, payload in payloads:
        entry = ZipInfo(name, date_time=(1980, 1, 1, 0, 0, 0))
        entry.create_system = 0
        entry.external_attr = 0
        entry.extra = b""
        entry.comment = b""
        archive.writestr(entry, payload, compress_type=ZIP_STORED)

with ZipFile(archive_path) as archive:
    if archive.namelist() != list(APPLICATION_CLASSES):
        raise ValueError("JAR does not match the four-class application allowlist")

print(
    f"{archive_path.name}: {archive_path.stat().st_size} bytes; "
    "four original application classes only"
)
