# SPDX-License-Identifier: GPL-3.0-only
"""Write the original WideLocalProof class file without a Java compiler."""
from pathlib import Path
from struct import pack


def utf8(value):
    return pack(">BH", 1, len(value)) + value


constants = (
    utf8(b"WideLocalProof"), pack(">BH", 7, 1),
    utf8(b"java/lang/Object"), pack(">BH", 7, 3),
    utf8(b"answer"), utf8(b"()I"), utf8(b"Code"), utf8(b"other"),
)
instructions = bytes([
    0x10, 42,                           # bipush 42
    0xc4, 0x36, 0x01, 0x2c,             # wide istore 300
    0xc4, 0x84, 0x01, 0x2c, 0x7f, 0xff, # wide iinc 300, 32767
    0xc4, 0x84, 0x01, 0x2c, 0x80, 0x00, # wide iinc 300, -32768
    0xc4, 0x15, 0x01, 0x2c,             # wide iload 300
    0x04, 0x60, 0xac,                   # iconst_1, iadd, ireturn
])


def static_method(name_index, stack, locals_, body):
    code = pack(">HHI", stack, locals_, len(body)) + body + pack(">HH", 0, 0)
    return pack(">5HI", 0x0009, name_index, 6, 1, 7, len(code)) + code


header = pack(">IHHH", 0xcafebabe, 0, 48, len(constants) + 1)
class_header = pack(">6H", 0x0031, 2, 4, 0, 0, 2)
methods = static_method(5, 2, 301, instructions) + static_method(8, 1, 0, b"\x03\xac")
file = header + b"".join(constants) + class_header + methods + pack(">H", 0)
(Path(__file__).resolve().parent / "compiled/WideLocalProof.class").write_bytes(file)
