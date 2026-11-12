# SPDX-License-Identifier: GPL-3.0-only
"""Package the original String guest proof as a deterministic stored JAR."""

from pathlib import Path
from sys import argv
from zipfile import ZIP_STORED, ZipFile, ZipInfo


def decode_instructions(code: bytes):
    instructions = []
    offset = 0
    while offset < len(code):
        opcode = code[offset]
        offset += 1
        if (
            opcode in (0x10, 0x12)
            or 0x15 <= opcode <= 0x19
            or 0x36 <= opcode <= 0x3A
            or opcode == 0xA9
        ):
            width = 1
        elif (
            opcode in (0x11, 0x13, 0x14, 0x84, 0xBB, 0xBD, 0xC0, 0xC1, 0xC6, 0xC7)
            or 0x99 <= opcode <= 0xA8
            or 0xB2 <= opcode <= 0xB8
        ):
            width = 2
        elif opcode in (0xB9, 0xBA, 0xC8, 0xC9):
            width = 4
        elif opcode == 0xC5:
            width = 3
        elif opcode in (0xAA, 0xAB, 0xC4):
            raise ValueError("arrayThroughObject must not use switch or wide instructions")
        elif (
            opcode <= 0x0F
            or 0x1A <= opcode <= 0x35
            or 0x3B <= opcode <= 0x83
            or 0x85 <= opcode <= 0x98
            or 0xAC <= opcode <= 0xB1
            or 0xBE <= opcode <= 0xC3
        ):
            width = 0
        else:
            raise ValueError(f"unsupported arrayThroughObject opcode 0x{opcode:02x}")
        end = offset + width
        if end > len(code):
            raise ValueError("truncated arrayThroughObject instruction")
        instructions.append((opcode, code[offset:end]))
        offset = end
    return instructions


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
            pool[index] = (tag, u2(), u2())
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

    def read_members(read_code: bool):
        count = u2()
        result = []
        for _ in range(count):
            access = u2()
            name = utf8_at(u2())
            descriptor = utf8_at(u2())
            code_bytes = None
            attr_count = u2()
            for _ in range(attr_count):
                attr_name = utf8_at(u2())
                attr_length = u4()
                end = offset + attr_length
                if read_code and attr_name == b"Code":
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
                    raise ValueError("malformed member attribute")
            result.append((access, name, descriptor, code_bytes))
        return result

    fields = read_members(read_code=False)
    method_members = read_members(read_code=True)
    methods = {
        (name.decode("ascii"), descriptor.decode("ascii")): (access, code)
        for access, name, descriptor, code in method_members
    }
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
        _, code = methods.get((method, "()Ljava/lang/String;"), (0, None))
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
        array_method = methods.get(("arrayThroughObject", "()I"))
        if (
            array_method is None
            or array_method[1] is None
            or array_method[0] & 0x0009 != 0x0009
        ):
            raise ValueError("arrayThroughObject must be a public static int entry")
        instructions = decode_instructions(array_method[1])
        opcodes = [opcode for opcode, _ in instructions]
        forbidden = (
            set(range(0x2E, 0x36))
            | set(range(0x4F, 0x57))
            | set(range(0x85, 0x94))
            | {
                0xBB,  # new
                0xBC,  # newarray
                0xBD,  # anewarray
                0xC0,  # checkcast
                0xC1,  # instanceof
                0xC5,  # multianewarray
            }
        )
        if forbidden.intersection(opcodes) or opcodes.count(0xBE) != 1:
            raise ValueError(
                "arrayThroughObject must use only arraylength on the char[] value"
            )
        calls = []
        for opcode, operands in instructions:
            if opcode in (0xB6, 0xB7, 0xB8, 0xB9, 0xBA):
                constant = (operands[0] << 8) | operands[1]
                reference = pool[constant]
                if reference is None or reference[0] not in (10, 11):
                    raise ValueError("arrayThroughObject call is not a method reference")
                owner = pool[reference[1]]
                name_and_type = pool[reference[2]]
                if (
                    owner is None
                    or owner[0] != "index"
                    or name_and_type is None
                    or name_and_type[0] != 12
                ):
                    raise ValueError("arrayThroughObject has malformed method reference")
                calls.append(
                    (
                        utf8_at(owner[1]),
                        utf8_at(name_and_type[1]),
                        utf8_at(name_and_type[2]),
                    )
                )
        if calls != [(b"java/lang/String", b"toCharArray", b"()[C")]:
            raise ValueError("arrayThroughObject must call only String.toCharArray()")
        if any(b"[C" in descriptor for _, _, descriptor, _ in fields + method_members):
            raise ValueError("guest fields and method signatures must not expose char[]")
        if not any(
            name == b"objectArray"
            and descriptor == b"Ljava/lang/Object;"
            and access & 0x000A == 0x000A
            for access, name, descriptor, _ in fields
        ):
            raise ValueError(
                "arrayThroughObject must retain its result in a private static Object field"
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

