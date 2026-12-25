# SPDX-License-Identifier: GPL-3.0-only
"""Audit locally built SDK ZIPs and exercise consumers from their extracted roots."""
import argparse
import hashlib
import io
import json
import os
from pathlib import Path
import re
import subprocess
import sys
import tempfile
import zipfile

from package_sdk import ANDROID, WINDOWS, OUT, run
from sdk_contents import abi_version, sdk_version
from test_native_sdk import compiler_env, run as command


def require(condition, message):
    if not condition:
        raise ValueError(message)


def digest(data):
    return hashlib.sha256(data).hexdigest()


def audit(package, target, variant, revision):
    minimal = variant == "minimal"
    names = set(package.namelist())
    require(len(names) == len(package.namelist()), "Duplicate ZIP entries")
    sums = dict(line.split("  ", 1)[::-1] for line in package.read("SHA256SUMS").decode().splitlines())
    require(set(sums) == names - {"SHA256SUMS"}, "Incomplete checksum inventory")
    for name, expected in sums.items():
        require(digest(package.read(name)) == expected, f"Checksum mismatch: {name}")
    info = json.loads(package.read("sdk.json"))
    require(info["sdk"] == sdk_version(), "Wrong SDK version")
    require((info["target"], info["variant"], info["revision"], info["abi"], info["feature_bits"])
            == (target, variant, revision, abi_version(), 0 if minimal else 3), "Wrong package identity")
    require(("AAC" in info["codecs"]) != minimal and info["builtin_soundfont"] != minimal,
            "Feature manifest mismatch")
    for path in ["README.md", "docs/licensing.md", "docs/KILOX_CABI_RFC.md", "include/kilox.h",
                 "notices/LICENSE", "notices/LICENSES/MPL-2.0.txt", "notices/LICENSES/MIT.txt",
                 "notices/assets/fonts/unifont-17.0.05/COPYRIGHT.font",
                 "notices/assets/fonts/unifont-17.0.05/upstream/OFL-1.1.txt",
                 "notices/assets/fonts/fira-4.202/LICENSE", "notices/rust/COPYRIGHT-library.html"]:
        require(package.read(path).strip(), "Empty " + path)
    require(b"Public Release Checklist" in package.read("docs/licensing.md"), "Checklist absent")
    crates = {p["name"] for p in info["dependencies"]}
    require({"amr-nb", "nanomp3", "rustysynth"} <= crates and
            ("symphonia-codec-aac" in crates) != minimal, "Codec inventory mismatch")
    require(len(info["embedded"]) == (5 if minimal else 6), "Incomplete asset inventory")
    for dep in info["dependencies"]:
        if "sha256" not in dep:
            require(dep["license"] == "MPL-2.0", "Unexpected local dependency")
            continue
        key = dep["name"] + "-" + dep["version"]
        require(digest(package.read("sources/registry/" + key + ".crate")) == dep["sha256"], key)
        require(any(n.lower().startswith("notices/" + key.lower() + "/license") for n in names), key)
        if dep["name"] == "amr-nb":
            notice = "notices/" + key + "/NOTICE"
            require(notice in names and b"PacketVideo" in package.read(notice), "Missing AMR notice")
    for path in ["NOTICE", "LICENSE"]:
        require(("notices/assets/soundfonts/aosp-sonivox-eas-22k/" + path in names) != minimal,
                "SoundFont notice mismatch")
    require(any("symphonia-codec-aac-" in n and n.endswith("README.md") for n in names) != minimal,
            "AAC provenance mismatch")
    libs = (["libkilox_cabi.a", "libkilox_cabi.so"] if target == ANDROID else
            ["kilox_cabi.lib", "kilox_cabi.dll", "kilox_cabi.dll.lib"])
    require({n for n in names if n.startswith("lib/")} == {"lib/" + n for n in libs}, "Library set")
    with zipfile.ZipFile(io.BytesIO(package.read("sources/kilox.zip"))) as source:
        require(source.comment.decode() == revision, "Source revision mismatch")
        require(source.testzip() is None, "Broken source archive")
        require(source.read("crates/kilox-cabi/include/kilox.h") == package.read("include/kilox.h"),
                "Published header differs from source")
        for artifact in libs[:2]:
            binary = package.read("lib/" + artifact)
            for marker in [b"nanomp3", b"rustysynth", b"amr-nb"]:
                require(marker in binary, f"Missing codec marker {marker}")
            require((b"symphonia" in binary) != minimal, "Unexpected AAC marker")
            for path, expected in info["embedded"].items():
                payload = source.read(path)
                require(digest(payload) == expected and payload in binary, "Embedded " + path)


def exercise(folder, target, env, serial):
    if target == WINDOWS:
        listing = command(["dumpbin", "/exports", "lib/kilox_cabi.dll"], folder, env, capture=True)
    else:
        sdk = Path(env.get("ANDROID_HOME") or env["ANDROID_SDK_ROOT"])
        tool = sdk / "ndk/30.0.16248370/toolchains/llvm/prebuilt/windows-x86_64/bin/llvm-readelf.exe"
        listing = command([tool, "-h", "--dyn-syms", "--wide", "lib/libkilox_cabi.so"],
                          folder, env, capture=True)
        require("AArch64" in listing, "Incorrect architecture")
    exports = set(re.findall(r"\b(kilox_\w+)\s*$", listing, re.M))
    header = (folder / "include/kilox.h").read_text()
    require(exports and exports == set(re.findall(r"KILOX_CALL (kilox_\w+)\(", header)),
            "Header/export mismatch")
    if target == WINDOWS:
        for cpp in ([], ["--cpp"]):
            for linkage in ([], ["--static"]):
                command([sys.executable, "examples/native-sdk/windows.py", *cpp, *linkage], folder, env)
        # Recompile the same client against the original 1.0 declarations
        # from 92d636f7, without exposing any 1.1 symbol to its compiler.
        old_header = Path(__file__).resolve().parents[1] / "crates/kilox-cabi/native/abi_1_0.h"
        (folder / "include/kilox.h").write_bytes(old_header.read_bytes())
        command([sys.executable, "examples/native-sdk/windows.py"], folder, env)
    else:
        for link in ("static", "dynamic"):
            args = [sys.executable, "tools/test_android_native.py", "--packaged", link]
            if serial:
                args += ["--serial", serial]
            command(args, folder, env)


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--serial", help="Also run each APK on a dedicated Android emulator")
    parser.add_argument("--target", choices=[WINDOWS, ANDROID])
    args = parser.parse_args()
    env = compiler_env()
    revision = run("git", "rev-parse", "HEAD")
    for target in ([args.target] if args.target else [WINDOWS, ANDROID]):
        for variant in ("default", "minimal"):
            path = OUT / revision[:12] / f"kilox-abi1-{target}-{variant}.zip"
            print("Testing", path.name, flush=True)
            with tempfile.TemporaryDirectory(prefix="Kilox host ") as tmp:
                with zipfile.ZipFile(path) as z:
                    audit(z, target, variant, revision)
                    z.extractall(tmp)
                exercise(Path(tmp), target, env, args.serial)
            print("PASS", path.name, digest(path.read_bytes()), flush=True)


if __name__ == "__main__":
    main()
