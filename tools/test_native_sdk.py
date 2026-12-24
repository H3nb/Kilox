# SPDX-License-Identifier: GPL-3.0-only
"""Build native artifacts in isolation and consume copies outside the workspace."""
import argparse
import os
from pathlib import Path
import re
import shutil
import subprocess
import sys
import tempfile

ROOT = Path(__file__).resolve().parents[1]
CRATE = ROOT / "crates/kilox-cabi"
WIN = sys.platform == "win32"
MAC = sys.platform == "darwin"


def run(args, cwd=ROOT, env=None, capture=False):
    if WIN and env and args[0] in ('cl', 'dumpbin'):
        args[0] = shutil.which(args[0], path=env['PATH']) or args[0]
    result = subprocess.run(args, cwd=cwd, env=env, text=True, timeout=600,
                            stdout=subprocess.PIPE if capture else None,
                            stderr=subprocess.STDOUT if capture else None)
    if result.returncode and capture:
        print(result.stdout)
    result.check_returncode()
    return result.stdout


def compiler_env():
    env = os.environ.copy()
    if WIN and not shutil.which("cl"):
        vswhere = Path(os.environ["ProgramFiles(x86)"]) / "Microsoft Visual Studio/Installer/vswhere.exe"
        base = run([vswhere, "-latest", "-products", "*", "-requires",
                    "Microsoft.VisualStudio.Component.VC.Tools.x86.x64",
                    "-property", "installationPath"], capture=True).strip()
        setup = Path(base) / "VC/Auxiliary/Build/vcvars64.bat"
        if not setup.is_file():
            raise RuntimeError("Install Visual Studio C++ x64 build tools")
        lines = run(["cmd.exe", "/d", "/c", "call vcvars64.bat >nul && set"], setup.parent, capture=True)
        env = {k.upper(): v for k, v in env.items()}
        for line in lines.splitlines():
            key, sep, value = line.partition("=")
            if sep and key:
                env[key.upper()] = value
    return env


def oracle(folder, flags, read=False):
    env = dict(os.environ, KILOX_NATIVE_TEST_DIR=str(folder))
    env.pop("KILOX_NATIVE_READ", None)
    if read:
        env["KILOX_NATIVE_READ"] = "1"
    log = run(["cargo", "test", *flags, "tests::native_package_oracle", "--", "--exact"],
              env=env, capture=True)
    if "1 passed" not in log:
        raise RuntimeError(log)


def symbols(folder, shared, env):
    args = (["dumpbin", "/exports", shared] if WIN else
            ["nm", "-gU", shared] if MAC else ["nm", "-D", "--defined-only", shared])
    listing = run(args, folder, env, capture=True)
    names = set(re.findall(r"\b_?(kilox_\w+)\s*$", listing, re.M))
    expected = set(re.findall(r"KILOX_CALL (kilox_\w+)\(", (folder / "kilox.h").read_text()))
    if not expected or names != expected:
        raise RuntimeError(f"Header/export mismatch {expected ^ names}")


def consume(folder, env, minimal, static, cpp, library, libs):
    suffix = "cpp" if cpp else "c"
    name = ("static" if static else "dynamic") + "-" + suffix
    print("minimal" if minimal else "default", name, flush=True)
    defines = ["EXPECTED_FEATURES=" + ("0" if minimal else "3")]
    defines.append("EXPECTED_LAUNCHES=" + str(2 + int(cpp) + 2 * int(not static)))
    if static:
        defines.append("KILOX_STATIC")
    source = "main." + suffix
    if WIN:
        name += ".exe"
        args = ["cl", "/nologo", "/MD", "/EHsc", "/W4", "/WX", "/D_CRT_SECURE_NO_WARNINGS",
                "/std:c++17" if cpp else "/std:c11", *["/D"+d for d in defines],
                source, library, "/Fe:"+name, "/link", *libs]
    else:
        args = [env.get("CXX", "c++") if cpp else env.get("CC", "cc"),
                "-std=c++17" if cpp else "-std=c11", "-Wall", "-Wextra", "-Werror",
                *["-D"+d for d in defines], source, library, "-pthread", *libs, "-o", name]
    run(args, folder, env)
    if WIN:
        imports = run(["dumpbin", "/dependents", name], folder, env, capture=True)
        if ("kilox_cabi.dll" in imports.lower()) == static:
            raise RuntimeError("Unexpected linkage for " + name)
    run([folder / name], folder, env)


def build_libraries(folder, env, minimal, release):
    flags = ["--locked", "-p", "kilox-cabi"]
    if minimal:
        flags.append("--no-default-features")
    tree = run(["cargo", "tree", *flags, "-e", "features"], capture=True)
    if 'feature "workbench"' in tree:
        raise RuntimeError("Workbench leaked into adapter")
    if release:
        flags.append("--release")
    log = run(["cargo", "rustc", *flags, "--", "--print", "native-static-libs"], capture=True)
    libs = re.search(r"native-static-libs: (.*)", log)
    if not libs:
        raise RuntimeError(log)
    artifacts = Path(os.environ.get("CARGO_TARGET_DIR", ROOT / "target")) / ("release" if release else "debug")
    shared = "kilox_cabi.dll" if WIN else "libkilox_cabi." + ("dylib" if MAC else "so")
    archive = "kilox_cabi.lib" if WIN else "libkilox_cabi.a"
    dynamic = "kilox_cabi.dll.lib" if WIN else shared
    for name in {archive, shared, dynamic}:
        shutil.copyfile(artifacts / name, folder / name)
    shutil.copyfile(CRATE / "include/kilox.h", folder / "kilox.h")
    local = dict(env, LD_LIBRARY_PATH=str(folder), DYLD_LIBRARY_PATH=str(folder))
    symbols(folder, shared, local)
    return flags, local, archive, dynamic, libs.group(1).split()


def verify(folder, env, minimal, release):
    flags, local, archive, dynamic, libs = build_libraries(folder, env, minimal, release)
    for source in (CRATE / "native").iterdir():
        shutil.copyfile(source, folder / source.name)
    shutil.copyfile(ROOT / "tests/fixtures/embedding-budget-48_0.jar", folder / "fixture.jar")
    shutil.copyfile(ROOT / "tests/fixtures/android-embedding.jar", folder / "records.jar")
    for fixture in ("lcdui-form-command-48_0.jar", "lcdui-widgets-48_0.jar", "embedding-sine.sf2"):
        shutil.copyfile(ROOT / "tests/fixtures" / fixture, folder / fixture)
    oracle(folder, flags)
    for static in (True, False):
        for cpp in (False, True):
            consume(folder, local, minimal, static, cpp, archive if static else dynamic,
                    libs if static else [])
    oracle(folder, flags, read=True)


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--release", action="store_true", help="exercise optimized artifacts")
    options = parser.parse_args()
    environment = compiler_env()
    for lean in (False, True):
        with tempfile.TemporaryDirectory(prefix="kilox-native-") as directory:
            verify(Path(directory), environment, lean, options.release)
