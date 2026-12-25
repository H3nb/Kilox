# SPDX-License-Identifier: GPL-3.0-only
"""SDK5D. One guest, one independent expected trace, public SDKs only."""
import argparse
from hashlib import sha256
import json
import os
from pathlib import Path
import shutil
import subprocess
import tempfile
from zipfile import ZipFile, ZipInfo

from build_classlib import BUNDLES, ROOT, STUBS_DIR, normalize_classfile
from build_web_sdk import build
import test_native_sdk
from test_web_sdk import extract

MANIFEST = b"""Manifest-Version: 1.0
MIDlet-Name: Order
MIDlet-Vendor: Kilox
MIDlet-Version: 1.0
MIDlet-1: Probe,,SdkConformance
MicroEdition-Configuration: CLDC-1.1
MicroEdition-Profile: MIDP-2.0

"""


def fixtures(folder):
    classes = folder / "classes"
    classes.mkdir()
    subprocess.run(["javac", "-source", "8", "-target", "8", "-g:none", "-Xlint:-options",
                    "-bootclasspath", os.pathsep.join(str(path) for _, path in BUNDLES),
                    "-d", classes, *sorted(STUBS_DIR.rglob("*.java")),
                    ROOT / "tests/fixtures/java/SdkConformance.java"], check=True, timeout=60)
    entries = {"META-INF/MANIFEST.MF": MANIFEST}
    for name in ("SdkConformance.class", "OrderCanvas.class"):
        entries[name] = normalize_classfile((classes / name).read_bytes(), name, "midp")
    for name, count in (("guest", len(entries)), ("boundary", 4096), ("overflow", 4097)):
        with ZipFile(folder / (name + ".jar"), "w") as jar:
            for key, value in entries.items():
                jar.writestr(ZipInfo(key), value)
            for i in range(len(entries), count):
                jar.writestr(ZipInfo(f"resource/{i}"), b"x")
    guest = (folder / "guest.jar").read_bytes()
    (folder / "broken.jar").write_bytes(guest[:3])
    return sha256(guest).hexdigest()


def expected(digest, minimal):
    # The guest encodes every press and release as one nibble in the low 16 bits.
    return [f"Order 1 SdkConformance {digest}", "InvalidInput", "Order", "Limit",
            "minimal" if minimal else "standard", "pending", "ffa10000", "pcm",
            "ffa11234", "ffa13456", "Snapshot", "ffa13456", "ffa10000", "ffa13412",
            "closed", "closed"]


def compare(label, actual, reference):
    if actual != reference:
        raise ValueError(f"{label} trace mismatch\nexpected {reference}\nobserved {actual}")
    print(f"PASS {label} ({actual[4]})", flush=True)


def rust(folder, minimal, *inputs):
    flags = ["--no-default-features"] if minimal else []
    cmd = ["cargo", "run", "--quiet", "--locked", "--manifest-path", "examples/rust-sdk/Cargo.toml",
           *flags, "--example", "conformance", "--", folder, *inputs]
    return subprocess.check_output(cmd, cwd=ROOT, text=True, timeout=300).splitlines()


def native(folder, minimal, reference, exchange):
    env = test_native_sdk.compiler_env()
    _, local, archive, dynamic, libs = test_native_sdk.build_libraries(folder, env, minimal, False)
    local.pop("KILOX_EXCHANGE", None)
    if exchange:
        local["KILOX_EXCHANGE"] = "1"
    source = ROOT / "examples/native-sdk/conformance.c"
    trace = folder / "trace.txt"
    for cpp in (False, True):
        shutil.copyfile(source, folder / ("main.cpp" if cpp else "main.c"))
        for static in (False, True):
            trace.unlink(missing_ok=True)
            test_native_sdk.consume(folder, local, minimal, static, cpp, archive if static else dynamic,
                                    libs if static else [])
            label = ("C++17" if cpp else "C11") + (" static" if static else " shared")
            compare(label, trace.read_text(encoding="ascii").splitlines(), reference)


def web(folder, minimal, reference, exchange, reuse_web=False):
    variant = "minimal" if minimal else "standard"
    archive = ROOT / "target/web" / f"kilox-web-{variant}.zip"
    if not (reuse_web and archive.is_file()):
        archive = build(variant)
    base = folder / variant
    extract(archive, variant, base)
    for browser in ("chromium", "firefox"):
        cmd = ["node", "tests/web/conformance.mjs", variant, browser, base / "sdk", folder]
        if exchange:
            cmd.append("--exchange")
        observed = subprocess.check_output(cmd, cwd=ROOT, text=True, timeout=120)
        compare(browser, json.loads(observed), reference)


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--only", choices=["rust", "native", "web"])
    parser.add_argument("--reuse-web", action="store_true",
                        help="Reuse freshly built target/web ZIPs when present")
    args = parser.parse_args()
    reuse_web = args.reuse_web or os.environ.get("KILOX_REUSE_WEB_SDK") == "1"
    with tempfile.TemporaryDirectory(prefix="kilox-sdk5d-") as temp:
        folder = Path(temp)
        digest = fixtures(folder)
        for minimal in (True, False):
            reference = expected(digest, minimal)
            print('Reference:', ' / '.join(reference), flush=True)
            if args.only in (None, "rust"):
                compare("Rust", rust(folder, minimal), reference)
            if args.only in (None, "native"):
                native(folder, minimal, reference, args.only is None)
            if args.only in (None, "web"):
                web(folder, minimal, reference, args.only is None, reuse_web=reuse_web)
            if args.only is None:
                compare("Web -> Rust", rust(folder, minimal, "chromium.bin", "firefox.bin"), reference)
                if minimal:
                    shutil.copyfile(folder / "chromium.bin", folder / "lean.bin")
                else:
                    compare("minimal -> standard", rust(folder, False, "lean.bin"), reference)
                    compare("standard -> minimal", rust(folder, True, "firefox.bin"), expected(digest, True))


if __name__ == "__main__":
    main()
