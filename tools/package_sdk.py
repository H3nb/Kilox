# SPDX-License-Identifier: GPL-3.0-only
"""Assemble local native SDK archives. Never publish or sign a release."""
import argparse
import json
import os
from pathlib import Path
import re
import shutil
import subprocess
import sys
import tempfile
import zipfile

from sdk_contents import abi_version, inspect_assets, notices, sdk_version, sha, source

ROOT = Path(__file__).resolve().parents[1]
ANDROID = "aarch64-linux-android"
WINDOWS = "x86_64-pc-windows-msvc"
OUT = ROOT / "target/sdk5a"


def run(*args, env=None):
    return subprocess.check_output(args, cwd=ROOT, env=env, text=True).strip()


def build(target, variant, folder, root=ROOT, cache=OUT):
    host = run("rustc", "-vV").split("host: ")[1].splitlines()[0]
    if host != WINDOWS:
        raise RuntimeError("SDK5A packages require the qualified Windows x64 MSVC host")
    env = os.environ.copy()
    build_root = cache / "build" / variant
    env["CARGO_TARGET_DIR"] = str(build_root)
    maps = [(root, "kilox"), (Path.home(), "home")]
    if "CARGO_HOME" in env:
        maps.insert(0, (Path(env["CARGO_HOME"]), "cargo"))
    rustflags = [f"--remap-path-prefix={path}={alias}" for path, alias in maps]
    env["CARGO_ENCODED_RUSTFLAGS"] = "\x1f".join(rustflags)
    if target == ANDROID:
        sdk = Path(env.get("ANDROID_HOME") or env["ANDROID_SDK_ROOT"])
        ndk = sdk / "ndk/30.0.16248370/toolchains/llvm/prebuilt/windows-x86_64/bin"
        env["CARGO_TARGET_AARCH64_LINUX_ANDROID_LINKER"] = str(ndk / (ANDROID + "26-clang.cmd"))
        names = ["libkilox_cabi.a", "libkilox_cabi.so"]
    else:
        names = ["kilox_cabi.lib", "kilox_cabi.dll", "kilox_cabi.dll.lib"]
    flags = ["--locked", "-p", "kilox-cabi", "--target", target]
    if variant == "minimal":
        flags.append("--no-default-features")
    print("Building", target, variant, flush=True)
    result = subprocess.run(["cargo", "rustc", *flags, "--profile", "dist", "--",
                             "--print", "native-static-libs"], cwd=root, env=env,
                            stdout=subprocess.PIPE, stderr=subprocess.STDOUT, text=True)
    libs = re.search(r"native-static-libs: (.*)", result.stdout)
    if result.returncode or not libs:
        raise RuntimeError(result.stdout)
    folder.mkdir(parents=True, exist_ok=True)
    for name in names:
        shutil.copyfile(build_root / target / "dist" / name, folder / name)
    return flags, libs.group(1).split()


def assemble(folder, target, variant, revision):
    flags, libs = build(target, variant, folder / "lib")
    minimal = variant == "minimal"
    files = ["docs/licensing.md", "docs/KILOX_CABI_RFC.md", "tests/fixtures/android-embedding.jar"]
    if target == ANDROID:
        files += ["examples/android-native/AndroidManifest.xml", "examples/android-native/probe.c",
                  "tools/test_android_native.py"]
    else:
        files += ["examples/native-sdk/main.c", "examples/native-sdk/windows.py"]
    inventory = notices(folder, flags)
    source(folder, revision, minimal)
    with zipfile.ZipFile(folder / "sources/kilox.zip") as snapshot:
        entries = {name: name for name in files}
        entries["include/kilox.h"] = "crates/kilox-cabi/include/kilox.h"
        entries["README.md"] = "docs/native-sdk.md"
        for dest, original in entries.items():
            path = folder / dest
            path.parent.mkdir(parents=True, exist_ok=True)
            path.write_bytes(snapshot.read(original))
    binary = "libkilox_cabi.so" if target == ANDROID else "kilox_cabi.dll"
    archive = "libkilox_cabi.a" if target == ANDROID else "kilox_cabi.lib"
    assets = inspect_assets(folder / "lib" / binary, minimal)
    if inspect_assets(folder / "lib" / archive, minimal) != assets:
        raise RuntimeError("Static and shared assets differ")
    info = dict(revision=revision, target=target, variant=variant, abi=abi_version(), sdk=sdk_version(), profile="dist",
                rustc=run("rustc", "-V"), feature_bits=0 if minimal else 3, static_link=libs,
                codecs=["AMR-NB", "MPEG audio I/II/III", "WAV", "MIDI"] +
                       ([] if minimal else ["AAC"]), builtin_soundfont=not minimal,
                embedded=assets, dependencies=inventory)
    (folder / "sdk.json").write_text(json.dumps(info, indent=2) + "\n", encoding="utf8")
    paths = sorted(p for p in folder.rglob("*") if p.is_file())
    sums = "".join(f"{sha(p.read_bytes())}  {p.relative_to(folder).as_posix()}\n" for p in paths)
    (folder / "SHA256SUMS").write_text(sums, encoding="utf8", newline="\n")


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--target", choices=[WINDOWS, ANDROID])
    parser.add_argument("--variant", choices=["default", "minimal"])
    args = parser.parse_args()
    revision = run("git", "rev-parse", "HEAD")
    if run("git", "status", "--porcelain"):
        raise RuntimeError("Use a clean checkout to bind the archives to a source revision")
    subprocess.run([sys.executable, "tools/verify.py", "--only", "licenses"], cwd=ROOT, check=True)
    output = OUT / revision[:12]
    output.mkdir(parents=True, exist_ok=True)
    for target in ([args.target] if args.target else [WINDOWS, ANDROID]):
        for variant in ([args.variant] if args.variant else ["default", "minimal"]):
            name = f"kilox-abi1-{target}-{variant}.zip"
            with tempfile.TemporaryDirectory(dir=OUT) as temp:
                folder = Path(temp) / "sdk"
                assemble(folder, target, variant, revision)
                if run("git", "status", "--porcelain") or run("git", "rev-parse", "HEAD") != revision:
                    raise RuntimeError("Checkout changed while building")
                path = Path(temp) / name
                with zipfile.ZipFile(path, "w", zipfile.ZIP_DEFLATED, compresslevel=5) as package:
                    for entry in sorted(folder.rglob("*")):
                        if entry.is_file():
                            item = zipfile.ZipInfo(entry.relative_to(folder).as_posix())
                            package.writestr(item, entry.read_bytes(), zipfile.ZIP_DEFLATED, compresslevel=5)
                path.replace(output / name)
                print(output / name)


if __name__ == "__main__":
    main()
