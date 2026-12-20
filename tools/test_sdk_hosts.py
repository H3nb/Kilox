# SPDX-License-Identifier: GPL-3.0-only
"""Run SDK5B consumers in isolated directories with real SDK binaries."""
import argparse
import os
from pathlib import Path
import shutil
import subprocess
import tempfile
import zipfile

from test_native_sdk import compiler_env

ROOT = Path(__file__).resolve().parents[1]
EXAMPLE = ROOT / "examples/native-sdk"
WINDOWS = "x86_64-pc-windows-msvc"


def stage(folder, variant, packages):
    files = {"lib/kilox_cabi.dll": "kilox_cabi.dll",
             "lib/kilox_cabi.dll.lib": "kilox_cabi.dll.lib",
             "include/kilox.h": "kilox.h",
             "tests/fixtures/android-embedding.jar": "fixture.jar"}
    if packages:
        with zipfile.ZipFile(packages / f"kilox-abi1-{WINDOWS}-{variant}.zip") as archive:
            for source, dest in files.items():
                (folder / dest).write_bytes(archive.read(source))
        return
    args = ["cargo", "build", "--locked", "--release", "-p", "kilox-cabi", "--target", WINDOWS]
    if variant == "minimal":
        args.append("--no-default-features")
    subprocess.run(args, cwd=ROOT, check=True)
    target = Path(os.environ.get("CARGO_TARGET_DIR", ROOT / "target"))
    for source, dest in files.items():
        if source.startswith("lib/"):
            path = target / WINDOWS / "release" / dest
        elif source.startswith("include/"):
            path = ROOT / "crates/kilox-cabi" / source
        else:
            path = ROOT / source
        shutil.copyfile(path, folder / dest)


def csharp(folder):
    compiler = Path(os.environ["WINDIR"]) / "Microsoft.NET/Framework64/v4.0.30319/csc.exe"
    shutil.copyfile(EXAMPLE / "KiloxHost.cs", folder / "KiloxHost.cs")
    subprocess.run([compiler, "/platform:x64", "/warnaserror", "KiloxHost.cs"], cwd=folder, check=True)
    return folder / "KiloxHost.exe"


def swift_sources(folder):
    for name in ["module.modulemap", "main.swift"]:
        shutil.copyfile(EXAMPLE / name, folder / name)


def swift_windows(folder, env):
    swift_sources(folder)
    exe = folder / "SwiftHost.exe"
    subprocess.run(["swiftc", "-I", ".", "main.swift", "kilox_cabi.dll.lib", "-o", exe],
                   env=env, cwd=folder, check=True, timeout=180)
    return exe


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--packages", type=Path, help="directory of trusted local SDK5A ZIPs")
    parser.add_argument("--host", choices=["csharp", "swift", "both"], default="both")
    args = parser.parse_args()
    env = compiler_env() if args.host != "csharp" else os.environ
    for variant, features in [("default", 3), ("minimal", 0)]:
        with tempfile.TemporaryDirectory(prefix="kilox host ") as tmp:
            folder = Path(tmp)
            stage(folder, variant, args.packages)
            hosts = []
            if args.host != "swift":
                hosts.append([csharp(folder)])
            if args.host != "csharp":
                hosts.append([swift_windows(folder, env), folder])
            for launch, host in enumerate(hosts * 2, start=1):
                subprocess.run([*host, str(features), str(launch)], cwd=folder, env=env,
                               check=True, timeout=30)


if __name__ == "__main__":
    main()
