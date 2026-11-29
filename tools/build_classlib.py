#!/usr/bin/env python3
# SPDX-License-Identifier: GPL-3.0-only
"""Compile clean-room Java classlib sources into reproducible CLDC 1.1 (48.0) JAR.

Usage:
    python tools/build_classlib.py          # Rebuild classlib/kilox-classlib.jar
    python tools/build_classlib.py --check  # Verify committed JAR matches sources
"""

from io import BytesIO
from pathlib import Path
import struct
import subprocess
import sys
import tempfile
from zipfile import ZIP_STORED, ZipFile, ZipInfo

ROOT = Path(__file__).resolve().parent.parent
STUBS_DIR = ROOT / "classlib" / "stubs"
SRC_DIR = ROOT / "classlib" / "src"
OUT_JAR = ROOT / "classlib" / "kilox-classlib.jar"

# Constant-pool tags supported by CLDC 1.1 / JVMS 2nd ed.
ALLOWED_CP_TAGS = {1, 3, 4, 5, 6, 7, 8, 9, 10, 11, 12}
DROP_CLASS_ATTRS = {b"SourceFile", b"InnerClasses", b"NestHost", b"NestMembers"}
DROP_CODE_ATTRS = {b"StackMapTable", b"LineNumberTable", b"LocalVariableTable"}


def normalize_classfile(data: bytes, rel_name: str) -> bytes:
    """Validate CLDC-1.1 constant pool, strip Java 6+ StackMapTable, and stamp 48.0."""
    pos = 0

    def read_u1() -> int:
        nonlocal pos
        val = data[pos]
        pos += 1
        return val

    def read_u2() -> int:
        nonlocal pos
        val = struct.unpack_from(">H", data, pos)[0]
        pos += 2
        return val

    def read_u4() -> int:
        nonlocal pos
        val = struct.unpack_from(">I", data, pos)[0]
        pos += 4
        return val

    magic = read_u4()
    if magic != 0xCAFEBABE:
        raise ValueError(f"{rel_name}: bad class magic")
    _minor = read_u2()
    _major = read_u2()

    cp_start = pos
    cp_count = read_u2()
    utf8_pool: dict[int, bytes] = {}
    idx = 1
    while idx < cp_count:
        tag = read_u1()
        if tag not in ALLOWED_CP_TAGS:
            raise ValueError(f"{rel_name}: unsupported constant-pool tag {tag} (Java 7+ feature?)")
        if tag == 1:  # Utf8
            length = read_u2()
            utf8_pool[idx] = data[pos : pos + length]
            pos += length
        elif tag in (3, 4, 9, 10, 11, 12):
            pos += 4
        elif tag in (5, 6):
            pos += 8
            idx += 1  # Long / Double occupy two slots
        elif tag in (7, 8):
            pos += 2
        idx += 1
    cp_bytes = data[cp_start:pos]

    # access_flags, this_class, super_class, interfaces
    header_start = pos
    pos += 6
    interfaces_count = read_u2()
    pos += interfaces_count * 2
    header_bytes = data[header_start:pos]

    def read_attributes(drop_names: set[bytes], rewrite_code: bool) -> bytes:
        nonlocal pos
        count = read_u2()
        kept: list[bytes] = []
        for _ in range(count):
            name_idx = read_u2()
            attr_len = read_u4()
            body = data[pos : pos + attr_len]
            pos += attr_len
            attr_name = utf8_pool.get(name_idx, b"")
            if attr_name in drop_names:
                continue
            if rewrite_code and attr_name == b"Code":
                body = strip_code_attributes(body, utf8_pool)
            kept.append(struct.pack(">HI", name_idx, len(body)) + body)
        return struct.pack(">H", len(kept)) + b"".join(kept)

    def read_members(rewrite_code: bool) -> bytes:
        nonlocal pos
        count = read_u2()
        out = [struct.pack(">H", count)]
        for _ in range(count):
            out.append(data[pos : pos + 6])  # flags, name_index, descriptor_index
            pos += 6
            out.append(read_attributes(set(), rewrite_code=rewrite_code))
        return b"".join(out)

    fields_bytes = read_members(rewrite_code=False)
    methods_bytes = read_members(rewrite_code=True)
    class_attrs = read_attributes(DROP_CLASS_ATTRS, rewrite_code=False)

    if pos != len(data):
        raise ValueError(f"{rel_name}: trailing bytes ({len(data) - pos})")

    # Stamp Java 1.4 / CLDC 1.1 version 48.0 (minor=0, major=48)
    return (
        struct.pack(">IHH", 0xCAFEBABE, 0, 48)
        + cp_bytes
        + header_bytes
        + fields_bytes
        + methods_bytes
        + class_attrs
    )


def strip_code_attributes(body: bytes, utf8_pool: dict[int, bytes]) -> bytes:
    """Remove Java 6+ StackMapTable / debug sub-attributes from a Code attribute."""
    pos = 0
    _max_stack, _max_locals, code_len = struct.unpack_from(">HHI", body, pos)
    pos += 8 + code_len
    exc_count = struct.unpack_from(">H", body, pos)[0]
    pos += 2 + exc_count * 8
    prefix = body[:pos]

    attr_count = struct.unpack_from(">H", body, pos)[0]
    pos += 2
    kept: list[bytes] = []
    for _ in range(attr_count):
        name_idx, attr_len = struct.unpack_from(">HI", body, pos)
        pos += 6
        sub_body = body[pos : pos + attr_len]
        pos += attr_len
        if utf8_pool.get(name_idx, b"") in DROP_CODE_ATTRS:
            continue
        kept.append(struct.pack(">HI", name_idx, len(sub_body)) + sub_body)
    return prefix + struct.pack(">H", len(kept)) + b"".join(kept)


def build_jar_bytes() -> bytes:
    stub_sources = sorted(STUBS_DIR.rglob("*.java"))
    real_sources = sorted(SRC_DIR.rglob("*.java"))
    if not real_sources:
        raise RuntimeError(f"No .java sources found under {SRC_DIR}")

    real_rel_classes = {
        src.relative_to(SRC_DIR).with_suffix(".class").as_posix() for src in real_sources
    }

    with tempfile.TemporaryDirectory(prefix="kilox-classlib-") as tmp:
        out_dir = Path(tmp) / "classes"
        out_dir.mkdir()
        # Compile clean-room stubs + real classlib sources isolated from host JDK rt.jar.
        cmd = [
            "javac",
            "-source",
            "8",
            "-target",
            "8",
            "-g:none",
            "-Xlint:-options",
            "-bootclasspath",
            str(out_dir),
            "-d",
            str(out_dir),
            *(str(p) for p in stub_sources),
            *(str(p) for p in real_sources),
        ]
        proc = subprocess.run(cmd, capture_output=True, text=True)
        if proc.returncode != 0:
            sys.stderr.write(proc.stdout)
            sys.stderr.write(proc.stderr)
            raise RuntimeError(f"javac failed with exit code {proc.returncode}")

        buf = BytesIO()
        with ZipFile(buf, "w", allowZip64=False) as archive:
            for rel_class in sorted(real_rel_classes):
                class_path = out_dir / rel_class
                if not class_path.exists():
                    raise RuntimeError(f"Expected compiled class missing: {rel_class}")
                normalized = normalize_classfile(class_path.read_bytes(), rel_class)
                info = ZipInfo(rel_class, date_time=(1980, 1, 1, 0, 0, 0))
                info.create_system = 0
                archive.writestr(info, normalized, compress_type=ZIP_STORED)
        return buf.getvalue()


def main() -> int:
    check_only = "--check" in sys.argv[1:]
    jar_bytes = build_jar_bytes()
    if check_only:
        if not OUT_JAR.exists():
            sys.stderr.write(f"Missing {OUT_JAR}; run python tools/build_classlib.py\n")
            return 1
        if OUT_JAR.read_bytes() != jar_bytes:
            sys.stderr.write(f"{OUT_JAR} is out of date; run python tools/build_classlib.py\n")
            return 1
        print(f"OK: {OUT_JAR.relative_to(ROOT)} matches classlib/src ({len(jar_bytes)} bytes)")
        return 0

    OUT_JAR.write_bytes(jar_bytes)
    print(f"Built {OUT_JAR.relative_to(ROOT)} ({len(jar_bytes)} bytes)")
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
