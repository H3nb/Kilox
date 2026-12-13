#!/usr/bin/env python3
# SPDX-License-Identifier: GPL-3.0-only
"""Compile clean-room Java classlib sources into reproducible CLDC 1.1 (48.0) profile JARs.

Produces three disjoint, deterministic bundles under `classlib/`:
  - `kilox-classlib-cldc.jar`       (`java.*`, `org.kilox.internal.*`)
  - `kilox-classlib-midp.jar`       (`javax.*`, MIDP vendor packages)
  - `kilox-classlib-shared-3d.jar`  (`com.mascotcapsule.*`)

Usage:
    python tools/build_classlib.py          # Rebuild all classlib bundle JARs
    python tools/build_classlib.py --check  # Verify committed JARs match sources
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
LEGACY_MONOLITH_JAR = ROOT / "classlib" / "kilox-classlib.jar"

BUNDLES: tuple[tuple[str, Path], ...] = (
    ("cldc", ROOT / "classlib" / "kilox-classlib-cldc.jar"),
    ("midp", ROOT / "classlib" / "kilox-classlib-midp.jar"),
    ("shared-3d", ROOT / "classlib" / "kilox-classlib-shared-3d.jar"),
)

CLDC_PREFIXES = ("java/", "org/kilox/internal/")
SHARED_3D_PREFIXES = ("com/mascotcapsule/",)
MIDP_PREFIXES = (
    "javax/",
    "com/nokia/",
    "com/siemens/",
    "com/vodafone/",
    "com/motorola/",
    "com/samsung/",
    "com/sprintpcs/",
    "mmpp/media/",
    "com/mitsubishielectric/",
)

# Constant-pool tags supported by CLDC 1.1 / JVMS 2nd ed.
ALLOWED_CP_TAGS = {1, 3, 4, 5, 6, 7, 8, 9, 10, 11, 12}
DROP_CLASS_ATTRS = {b"SourceFile", b"InnerClasses", b"NestHost", b"NestMembers"}
DROP_CODE_ATTRS = {b"StackMapTable", b"LineNumberTable", b"LocalVariableTable"}


def classify_bundle(rel_class: str) -> str:
    """Assign each compiled class path to exactly one profile bundle."""
    if rel_class.startswith(CLDC_PREFIXES):
        return "cldc"
    if rel_class.startswith(SHARED_3D_PREFIXES):
        return "shared-3d"
    if rel_class.startswith(MIDP_PREFIXES):
        return "midp"
    raise ValueError(f"Unclassified classlib entry (update BUNDLES prefixes): {rel_class}")


def normalize_classfile(data: bytes, rel_name: str, bundle: str) -> bytes:
    """Validate CLDC-1.1 constant pool, enforce CLDC isolation, strip Java 6+ attrs, stamp 48.0."""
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
    class_name_indices: list[int] = []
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
        elif tag == 7:  # Class
            class_name_indices.append(read_u2())
        elif tag == 8:  # String
            pos += 2
        idx += 1
    cp_bytes = data[cp_start:pos]

    if bundle == "cldc":
        for name_idx in class_name_indices:
            target = utf8_pool.get(name_idx, b"").lstrip(b"[")
            if target.startswith(b"L") and target.endswith(b";"):
                target = target[1:-1]
            if target.startswith((b"javax/", b"com/")):
                raise ValueError(
                    f"{rel_name}: cldc bundle must not reference profile class {target.decode('ascii', 'replace')}"
                )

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


def build_bundle_jars() -> dict[str, tuple[bytes, int]]:
    stub_sources = sorted(STUBS_DIR.rglob("*.java"))
    real_sources = sorted(SRC_DIR.rglob("*.java"))
    if not real_sources:
        raise RuntimeError(f"No .java sources found under {SRC_DIR}")

    grouped: dict[str, list[str]] = {name: [] for name, _ in BUNDLES}
    for src in real_sources:
        rel_class = src.relative_to(SRC_DIR).with_suffix(".class").as_posix()
        grouped[classify_bundle(rel_class)].append(rel_class)

    for bundle_name, entries in grouped.items():
        if not entries:
            raise RuntimeError(f"Classlib bundle '{bundle_name}' has no classes")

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

        built: dict[str, tuple[bytes, int]] = {}
        for bundle_name, _ in BUNDLES:
            buf = BytesIO()
            entries = sorted(grouped[bundle_name])
            with ZipFile(buf, "w", allowZip64=False) as archive:
                for rel_class in entries:
                    class_path = out_dir / rel_class
                    if not class_path.exists():
                        raise RuntimeError(f"Expected compiled class missing: {rel_class}")
                    normalized = normalize_classfile(class_path.read_bytes(), rel_class, bundle_name)
                    info = ZipInfo(rel_class, date_time=(1980, 1, 1, 0, 0, 0))
                    info.create_system = 0
                    archive.writestr(info, normalized, compress_type=ZIP_STORED)
            built[bundle_name] = (buf.getvalue(), len(entries))
        return built


def main() -> int:
    check_only = "--check" in sys.argv[1:]
    built = build_bundle_jars()

    if check_only:
        if LEGACY_MONOLITH_JAR.exists():
            sys.stderr.write(
                f"Legacy monolith {LEGACY_MONOLITH_JAR} should be removed; run python tools/build_classlib.py\n"
            )
            return 1
        for bundle_name, out_jar in BUNDLES:
            jar_bytes, count = built[bundle_name]
            if not out_jar.exists():
                sys.stderr.write(f"Missing {out_jar}; run python tools/build_classlib.py\n")
                return 1
            if out_jar.read_bytes() != jar_bytes:
                sys.stderr.write(f"{out_jar} is out of date; run python tools/build_classlib.py\n")
                return 1
            print(
                f"OK: {out_jar.relative_to(ROOT)} matches classlib/src "
                f"({count} classes, {len(jar_bytes)} bytes)"
            )
        return 0

    if LEGACY_MONOLITH_JAR.exists():
        LEGACY_MONOLITH_JAR.unlink()

    for bundle_name, out_jar in BUNDLES:
        jar_bytes, count = built[bundle_name]
        out_jar.write_bytes(jar_bytes)
        print(f"Built {out_jar.relative_to(ROOT)} ({count} classes, {len(jar_bytes)} bytes)")
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
