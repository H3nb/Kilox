# SPDX-License-Identifier: GPL-3.0-only
"""Local candidate qualification. No signing, tagging or network publication."""
import json
import os
import platform
from pathlib import Path
import subprocess
import sys
import tempfile
import zipfile

from package_sdk import WINDOWS, OUT, ROOT, build, run
from test_native_sdk import compiler_env
from test_sdk_package import exercise
from sdk_contents import abi_version, clean_revision, sha, sdk_version


def rebuild(archive, revision, minimal, scratch):
    # Consume the shipped source in isolation, without workspace-relative paths.
    with zipfile.ZipFile(archive) as z:
        payload = z.read("sources/kilox.zip")
    with tempfile.TemporaryDirectory(prefix="kilox-source-") as tmp:
        folder = Path(tmp)
        snapshot = folder / "source.zip"
        snapshot.write_bytes(payload)
        with zipfile.ZipFile(snapshot) as z:
            if z.comment.decode() != revision:
                raise ValueError("Source revision mismatch")
            z.extractall(folder)
        env = dict(os.environ, CARGO_TARGET_DIR=str(scratch))
        flags = ["--no-default-features"] if minimal else []
        subprocess.run(["cargo", "test", "--locked", "--manifest-path",
                        "examples/rust-sdk/Cargo.toml", *flags, "--test", "embedding"],
                       cwd=folder, check=True, env=env)
        host = folder / "rebuilt"
        with zipfile.ZipFile(archive) as original:
            for path in ("sdk.json", "include/kilox.h", "examples/native-sdk/main.c",
                         "examples/native-sdk/windows.py", "tests/fixtures/android-embedding.jar"):
                original.extract(path, host)
            _, libs = build(WINDOWS, "minimal" if minimal else "default", host / "lib",
                            root=folder, cache=scratch)
            if libs != json.loads(original.read("sdk.json"))["static_link"]:
                raise ValueError("Rebuilt static link requirements changed")
            identical = {p.name: sha(p.read_bytes()) == sha(original.read("lib/" + p.name))
                         for p in (host / "lib").iterdir()}
        print("Rebuild byte identity:", identical)
        exercise(host, WINDOWS, compiler_env(), None)
    return sha(payload), identical


def validate_versions():
    guide = (ROOT / "docs/sdk-compatibility.md").read_text(encoding="utf8")
    for name in ["kilox-ffi", "kilox-cabi", "kilox-wasm"]:
        if f"`{name}` {sdk_version(name)}," not in guide:
            raise ValueError(f"Stale compatibility guide: {name}")
    if f"0x{abi_version():08X}" not in guide:
        raise ValueError("Stale ABI in compatibility guide")


def qualify(revision):
    clean_revision(revision)
    validate_versions()
    packages = OUT / revision[:12]
    out = packages / "qualification.json"
    out.unlink(missing_ok=True)
    report = dict(host=platform.platform(), rebuild_byte_identity={}, revision=revision,
                  command="python tools/verify.py --release", rustc=run("rustc", "-V"), abi=abi_version(),
                  sdk=sdk_version("kilox-ffi"), artifacts={}, scope=["Rust", WINDOWS])

    def execute(script, *args):
        subprocess.run([sys.executable, "tools/" + script + ".py", *args], cwd=ROOT, check=True)

    execute("package_sdk", "--target", WINDOWS)
    execute("test_sdk_integrity")
    execute("test_sdk_package", "--target", WINDOWS)
    execute("test_sdk_hosts", "--packages", packages)
    with tempfile.TemporaryDirectory(prefix="kilox-consumer-") as tmp:
        for variant in ("minimal", "default"):
            archive = packages / f"kilox-abi1-{WINDOWS}-{variant}.zip"
            digest, identical = rebuild(archive, revision, variant == "minimal", Path(tmp) / variant)
            report["rebuild_byte_identity"][variant] = identical
            report["artifacts"][archive.name] = sha(archive.read_bytes())
            source = packages / f"kilox-ffi-{sdk_version()}-{variant}.zip"
            with zipfile.ZipFile(archive) as z:
                payload = z.read("sources/kilox.zip")
            if digest != sha(payload):
                raise ValueError("Tested source differs from final artifact")
            staged = source.with_suffix(".tmp")
            staged.write_bytes(payload)
            staged.replace(source)
            report["artifacts"][source.name] = digest
    clean_revision(revision)
    out.write_text(json.dumps(report, indent=2) + "\n", encoding="utf8")
    print(out, report)
