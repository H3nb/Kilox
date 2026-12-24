# SPDX-License-Identifier: GPL-3.0-only
"""SDK5D. One guest, one independent expected trace, public SDKs only."""
import argparse
from hashlib import sha256
import os
from pathlib import Path
import subprocess
import tempfile
from zipfile import ZipFile, ZipInfo

from build_classlib import BUNDLES, ROOT, STUBS_DIR, normalize_classfile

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
    print(f"PASS {label}: {' / '.join(actual)}", flush=True)


def rust(folder, minimal):
    flags = ["--no-default-features"] if minimal else []
    cmd = ["cargo", "run", "--quiet", "--locked", "--manifest-path", "examples/rust-sdk/Cargo.toml",
           *flags, "--example", "conformance", "--", folder]
    return subprocess.check_output(cmd, cwd=ROOT, text=True, timeout=300).splitlines()


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--only", choices=["rust"])
    parser.parse_args()
    with tempfile.TemporaryDirectory(prefix="kilox-sdk5d-") as temp:
        folder = Path(temp)
        digest = fixtures(folder)
        for minimal in (True, False):
            reference = expected(digest, minimal)
            compare("Rust", rust(folder, minimal), reference)


if __name__ == "__main__":
    main()
