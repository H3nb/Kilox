# SPDX-License-Identifier: GPL-3.0-only
"""Run SDK5B consumers in isolated directories with real SDK binaries."""
import argparse
import os
import re
import sys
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
    target = ROOT / os.environ.get("CARGO_TARGET_DIR", "target")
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
    flags = ["-D", "KILOX_V11"] if "kilox_engine_ui(" in (folder / "kilox.h").read_text() else []
    subprocess.run(["swiftc", *flags, "-I", ".", "main.swift", "kilox_cabi.dll.lib", "-o", exe],
                   env=env, cwd=folder, check=True, timeout=180)
    return exe


def check_archive(archive, header, simulator, llvm):
    suffix = ".exe" if os.name == "nt" else ""
    nm = llvm / ("llvm-nm" + suffix)
    objdump = llvm / ("llvm-objdump" + suffix)
    listing = subprocess.check_output([nm, "-g", "--defined-only", archive], text=True)
    expected = set(re.findall(r"KILOX_CALL (kilox_\w+)\(", header.read_text()))
    actual = re.findall(r" T _(kilox_\w+)$", listing, re.M)
    if not expected or sorted(actual) != sorted(expected):
        raise RuntimeError(f"Wrong or duplicate SDK exports in {archive}")
    objects = subprocess.check_output([objdump, "--macho", "--private-headers", archive], text=True)
    validate_platform(objects, simulator)
    print("ARM64 archive verified", archive, len(actual), "exports", flush=True)


def validate_platform(objects, simulator):
    cpus = set(re.findall(r"^MH_MAGIC(?:_64)?\s+(\S+)", objects, re.M))
    is_sim = bool(re.search(r"platform\s+iossimulator\b", objects, re.I))
    is_device = "LC_VERSION_MIN_IPHONEOS" in objects or bool(re.search(r"platform\s+ios\b", objects, re.I))
    if cpus != {"ARM64"} or is_sim != simulator or is_device == simulator:
        raise RuntimeError("Unexpected Mach-O CPU or device/simulator platform")


def ios(folder, variant, features, llvm, udid):
    swift_sources(folder)
    header = folder / "kilox.h"
    shutil.copyfile(ROOT / "crates/kilox-cabi/include/kilox.h", header)
    shutil.copyfile(ROOT / "tests/fixtures/android-embedding.jar", folder / "fixture.jar")
    for simulator in (False, True):
        triple = "aarch64-apple-ios-sim" if simulator else "aarch64-apple-ios"
        sdk = "iphonesimulator" if simulator else "iphoneos"
        args = ["cargo", "rustc", "--locked", "--release", "-p", "kilox-cabi",
                "--lib", "--crate-type", "staticlib", "--target", triple]
        if variant == "minimal":
            args.append("--no-default-features")
        subprocess.run(args, cwd=ROOT, check=True)
        target = ROOT / os.environ.get("CARGO_TARGET_DIR", "target")
        archive = target / triple / "release/libkilox_cabi.a"
        if llvm:
            check_archive(archive, header, simulator, llvm)
        if sys.platform != "darwin":
            print(triple, variant, "archive only, Swift/iOS link and runtime unverified")
            continue
        dest = folder / sdk
        swift_target = "arm64-apple-ios16.0" + ("-simulator" if simulator else "")
        sdk_path = subprocess.check_output(["xcrun", "--sdk", sdk, "--show-sdk-path"], text=True).strip()
        subprocess.run(["xcrun", "--sdk", sdk, "swiftc", "-sdk", sdk_path, "-target", swift_target,
                        "-D", "KILOX_V11", "-I", ".", "main.swift", archive, "-o", dest], cwd=folder, check=True)
        print("Linked", sdk, variant)
        if simulator and udid:
            for launch in (1, 2, 3):
                result = subprocess.check_output(["xcrun", "simctl", "spawn", udid, dest, folder,
                                                  str(features), str(launch)], text=True, timeout=60)
                if f"PASS Swift features={features} launch={launch}" not in result:
                    raise RuntimeError(result)
                print(result.strip())
        else:
            print(sdk, "runtime unverified")


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--packages", type=Path, help="directory of trusted local SDK5A ZIPs")
    parser.add_argument("--host", choices=["csharp", "swift", "both", "ios"], default="both")
    parser.add_argument("--llvm-bin", type=Path, help="check Apple archive exports and Mach-O platform")
    parser.add_argument("--simulator", help="UDID of a booted ARM64 iOS Simulator on macOS")
    args = parser.parse_args()
    if args.simulator and (args.host != "ios" or sys.platform != "darwin"):
        parser.error("--simulator requires --host ios on macOS")
    if args.host == "ios" and args.packages:
        parser.error("SDK5A archives do not include Apple libraries")
    if args.llvm_bin and args.host != "ios":
        parser.error("--llvm-bin checks Apple archives only")
    if args.host != "ios" and os.name != "nt":
        parser.error("Windows DLL probes require Windows")
    env = compiler_env() if args.host in ("swift", "both") else os.environ
    for variant, features in [("default", 3), ("minimal", 0)]:
        with tempfile.TemporaryDirectory(prefix="kilox host ") as tmp:
            folder = Path(tmp)
            if args.host == "ios":
                ios(folder, variant, features, args.llvm_bin, args.simulator)
                continue
            stage(folder, variant, args.packages)
            hosts = []
            if args.host != "swift":
                hosts.append([csharp(folder)])
            if args.host != "csharp":
                hosts.append([swift_windows(folder, env), folder])
            for launch, host in enumerate(hosts * (2 if len(hosts) == 2 else 3), start=1):
                result = subprocess.check_output([*host, str(features), str(launch)], cwd=folder,
                                                 env=env, text=True, timeout=30)
                language = "Swift" if host[0].stem == "SwiftHost" else "C#"
                if result.strip() != f"PASS {language} features={features} launch={launch}":
                    raise RuntimeError(f"Missing host completion evidence: {result}")
                print(result.strip())


if __name__ == "__main__":
    main()
