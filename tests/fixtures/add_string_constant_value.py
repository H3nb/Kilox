#!/usr/bin/env python3
# SPDX-License-Identifier: GPL-3.0-only
"""Add one valid ConstantValue attribute without changing compiled code."""

from pathlib import Path
import sys


FIELD_NAME = b"VALUE"
FIELD_DESCRIPTOR = b"Ljava/lang/String;"
LITERAL = b"constant-value"
CONSTANT_VALUE = b"ConstantValue"
ACC_STATIC = 0x0008
ACC_FINAL = 0x0010


def u2(data, offset):
    return int.from_bytes(data[offset : offset + 2], "big")


def u4(data, offset):
    return int.from_bytes(data[offset : offset + 4], "big")


def parse_constant_pool(data):
    if data[:4] != b"\xca\xfe\xba\xbe":
        raise ValueError("not a class file")
    count = u2(data, 8)
    entries = {}
    utf8 = {}
    position = 10
    index = 1
    while index < count:
        tag = data[position]
        position += 1
        if tag == 1:
            length = u2(data, position)
            value = data[position + 2 : position + 2 + length]
            entries[index] = (tag, value)
            utf8[index] = value
            position += 2 + length
        elif tag in (3, 4):
            entries[index] = (tag, data[position : position + 4])
            position += 4
        elif tag in (5, 6):
            entries[index] = (tag, data[position : position + 8])
            position += 8
            index += 1
        elif tag in (7, 8, 16, 19, 20):
            entries[index] = (tag, data[position : position + 2])
            position += 2
        elif tag in (9, 10, 11, 12, 17, 18):
            entries[index] = (tag, data[position : position + 4])
            position += 4
        elif tag == 15:
            entries[index] = (tag, data[position : position + 3])
            position += 3
        else:
            raise ValueError(f"unsupported constant-pool tag {tag}")
        index += 1
    return count, entries, utf8, position


def add_utf8(data, count, position, entries, utf8, value):
    existing = next((index for index, text in utf8.items() if text == value), None)
    if existing is not None:
        return data, count, existing
    if count == 0xFFFF:
        raise ValueError("constant pool is full")
    if len(value) > 0xFFFF:
        raise ValueError("UTF-8 constant is too long")
    entry = b"\x01" + len(value).to_bytes(2, "big") + value
    data = data[:8] + (count + 1).to_bytes(2, "big") + data[10:position] + entry + data[position:]
    return data, count + 1, count


def field_end(data, position):
    access = u2(data, position)
    name_index = u2(data, position + 2)
    descriptor_index = u2(data, position + 4)
    count_offset = position + 6
    attribute_count = u2(data, count_offset)
    position = count_offset + 2
    names = []
    for _ in range(attribute_count):
        name = u2(data, position)
        length = u4(data, position + 2)
        names.append(name)
        position += 6 + length
    return access, name_index, descriptor_index, count_offset, names, position


def find_target_field(data, utf8):
    _, _, _, position = parse_constant_pool(data)
    position += 6
    interface_count = u2(data, position)
    position += 2 + interface_count * 2
    field_count = u2(data, position)
    position += 2
    for _ in range(field_count):
        access, name, descriptor, count_offset, attributes, end = field_end(data, position)
        if utf8.get(name) == FIELD_NAME and utf8.get(descriptor) == FIELD_DESCRIPTOR:
            return access, count_offset, attributes, end
        position = end
    raise ValueError("static String VALUE field was not found")


def main():
    if len(sys.argv) != 3:
        raise SystemExit("usage: add_string_constant_value.py INPUT.class OUTPUT.class")
    source = Path(sys.argv[1]).read_bytes()
    output = Path(sys.argv[2])
    count, entries, utf8, position = parse_constant_pool(source)
    literal_index = next(
        (
            index
            for index, (tag, payload) in entries.items()
            if tag == 8 and utf8.get(int.from_bytes(payload, "big")) == LITERAL
        ),
        None,
    )
    if literal_index is None:
        raise ValueError("compiled literal is missing from the constant pool")
    source, count, attribute_name = add_utf8(
        source, count, position, entries, utf8, CONSTANT_VALUE
    )
    _, _, utf8, _ = parse_constant_pool(source)
    access, count_offset, attributes, end = find_target_field(source, utf8)
    if access & ACC_STATIC == 0 or access & ACC_FINAL != 0:
        raise ValueError("fixture field must remain static and non-final")
    if attribute_name in attributes:
        raise ValueError("field already has a ConstantValue attribute")
    if len(attributes) == 0xFFFF:
        raise ValueError("field attribute table is full")
    attribute = (
        attribute_name.to_bytes(2, "big")
        + (2).to_bytes(4, "big")
        + literal_index.to_bytes(2, "big")
    )
    result = (
        source[:count_offset]
        + (len(attributes) + 1).to_bytes(2, "big")
        + source[count_offset + 2 : end]
        + attribute
        + source[end:]
    )
    output.parent.mkdir(parents=True, exist_ok=True)
    output.write_bytes(result)


if __name__ == "__main__":
    main()
