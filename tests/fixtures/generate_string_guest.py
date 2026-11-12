# SPDX-License-Identifier: GPL-3.0-only
"""Package the original String guest proof as a deterministic stored JAR."""

from pathlib import Path
from sys import argv
from zipfile import ZIP_STORED, ZipFile, ZipInfo


def read_class(data: bytes, expected_class: str):
    offset = 0

    def u1() -> int:
        nonlocal offset
        value = data[offset]
        offset += 1
        return value

    def u2() -> int:
        return (u1() << 8) | u1()

    def u4() -> int:
        return (u2() << 16) | u2()

    def skip(length: int) -> None:
        nonlocal offset
        if length < 0 or offset + length > len(data):
            raise ValueError("truncated class file")
        offset += length

    def attributes():
        count = u2()
        for _ in range(count):
            u2()
            skip(u4())

    if u4() != 0xCAFEBABE:
        raise ValueError("bad class-file magic")
    minor = u2()
    major = u2()
    count = u2()
    pool = [None] * count
    index = 1
    while index < count:
        tag = u1()
        if tag == 1:
            length = u2()
            value = data[offset : offset + length]
            skip(length)
            pool[index] = ("utf8", value)
        elif tag in (3, 4):
            skip(4)
        elif tag in (5, 6):
            skip(8)
            index += 1
        elif tag in (7, 8, 16, 19, 20):
            pool[index] = ("index", u2())
        elif tag in (9, 10, 11, 12, 17, 18):
            pool[index] = ("pair", u2(), u2())
        elif tag == 15:
            pool[index] = ("handle", u1(), u2())
        else:
            raise ValueError(f"unsupported constant-pool tag {tag}")
        index += 1

    def utf8_at(constant_index: int) -> bytes:
        entry = pool[constant_index]
        if entry is None or entry[0] != "utf8":
            raise ValueError("invalid UTF-8 constant-pool reference")
        return entry[1]

    u2()
    this_class = u2()
    u2()
    interfaces = u2()
    skip(2 * interfaces)

    def skip_members():
        count = u2()
        for _ in range(count):
            u2()
            u2()
            u2()
            attributes()

    skip_members()
    methods = {}
    method_count = u2()
    for _ in range(method_count):
        u2()
        name = utf8_at(u2()).decode("ascii")
        descriptor = utf8_at(u2()).decode("ascii")
        code_bytes = None
        attr_count = u2()
        for _ in range(attr_count):
            attr_name = utf8_at(u2())
            attr_length = u4()
            end = offset + attr_length
            if attr_name == b"Code":
                u2()
                u2()
                code_length = u4()
                code_bytes = data[offset : offset + code_length]
                skip(code_length)
                skip(8 * u2())
                attributes()
            else:
                skip(attr_length)
            if offset != end:
                raise ValueError("malformed method attribute")
        methods[(name, descriptor)] = code_bytes
    attributes()

    if offset != len(data):
        raise ValueError("trailing class-file bytes")
    if minor != 3 or major != 45:
        raise ValueError(f"expected class-file version 45.3, got {major}.{minor}")
    if pool[this_class] is None or pool[this_class][0] != "index":
        raise ValueError("invalid this_class")
    class_name = utf8_at(pool[this_class][1]).decode("ascii")
    if class_name != expected_class:
        raise ValueError(f"unexpected class name {class_name}")

    def literal_index(method: str, expected: bytes, require_wide: bool) -> int:
        code = methods.get((method, "()Ljava/lang/String;"))
        if code is None or not code or code[-1] != 0xB0:
            raise ValueError(f"{method} must load one literal and return it")
        if code[0] == 0x12 and len(code) == 3:
            constant_index = code[1]
            wide = False
        elif code[0] == 0x13 and len(code) == 4:
            constant_index = (code[1] << 8) | code[2]
            wide = True
        else:
            raise ValueError(f"{method} must begin with ldc or ldc_w")
        entry = pool[constant_index]
        if entry is None or entry[0] != "index":
            raise ValueError(f"{method} does not reference a CONSTANT_String")
        if utf8_at(entry[1]) != expected:
            raise ValueError(f"{method} loaded an unexpected modified UTF-8 literal")
        if require_wide and (not wide or constant_index <= 255):
            raise ValueError(f"{method} must use ldc_w with an index above 255")
        return constant_index

    if expected_class == "StringGuestProof":
        constant_index = literal_index(
            "wideLiteral", b"WIDE_MARKER", require_wide=True
        )
    elif expected_class == "StringLiteralPeer":
        literal_index("sameValue", b"WIDE_MARKER", require_wide=False)
        literal_index("launchValue", b"BOOT", require_wide=False)
        literal_index(
            "utf16Literal",
            b"A\xc0\x80\xed\xa0\x80B\xed\xb0\x80Z",
            require_wide=False,
        )
        constant_index = 0
    else:
        raise ValueError(f"unexpected fixture class {expected_class}")
    return major, minor, constant_index


if len(argv) != 2:
    raise SystemExit("usage: generate_string_guest.py CLASS_DIRECTORY")

classes = Path(argv[1])
class_path = classes / "StringGuestProof.class"
class_bytes = class_path.read_bytes()
_, _, constant_index = read_class(class_bytes, "StringGuestProof")
peer_bytes = (classes / "StringLiteralPeer.class").read_bytes()
read_class(peer_bytes, "StringLiteralPeer")

root = Path(__file__).resolve().parent
archive_path = root / "guest-strings-45_3.jar"
with ZipFile(archive_path, "w", allowZip64=False) as archive:
    for name, payload in (
        ("StringGuestProof.class", class_bytes),
        ("StringLiteralPeer.class", peer_bytes),
    ):
        entry = ZipInfo(name, date_time=(1980, 1, 1, 0, 0, 0))
        entry.create_system = 0
        entry.external_attr = 0
        entry.extra = b""
        entry.comment = b""
        archive.writestr(entry, payload, compress_type=ZIP_STORED)

print(
    f"{archive_path.name}: {archive_path.stat().st_size} bytes, "
    f"wideLiteral uses ldc_w constant-pool index {constant_index}; "
    "peer literals use shared WIDE_MARKER and modified UTF-8 code units"
)

