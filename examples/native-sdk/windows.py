# SPDX-License-Identifier: MIT
"""Run in an x64 MSVC developer prompt from the extracted SDK root."""
import argparse
import json
from pathlib import Path
import subprocess
import tempfile


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--cpp", action="store_true")
    parser.add_argument("--static", action="store_true")
    args = parser.parse_args()
    sdk = json.loads(Path("sdk.json").read_text())
    with tempfile.TemporaryDirectory(dir=".") as tmp:
        exe = Path(tmp) / "host.exe"
        flags = ["/TP", "/std:c++17", "/EHsc"] if args.cpp else ["/TC", "/std:c11"]
        flags.append("/DEXPECTED_FEATURES=" + str(sdk["feature_bits"]))
        if args.static:
            flags.append("/DKILOX_STATIC")
            libs = ["/link", "lib/kilox_cabi.lib", *sdk["static_link"]]
        else:
            (exe.parent / "kilox_cabi.dll").write_bytes(Path("lib/kilox_cabi.dll").read_bytes())
            libs = ["/link", "lib/kilox_cabi.dll.lib"]
        subprocess.run(["cl", "/nologo", "/MD", "/W4", "/WX", "/D_CRT_SECURE_NO_WARNINGS",
                        *flags, "/Iinclude", "examples/native-sdk/main.c", "/Fe:" + str(exe),
                        "/Fo:" + str(exe.with_suffix(".obj")), *libs], check=True)
        imports = subprocess.check_output(["dumpbin", "/dependents", exe], text=True)
        if ("kilox_cabi.dll" in imports.lower()) == args.static:
            raise RuntimeError("Unexpected library linkage")
        subprocess.run([exe.resolve()], check=True)


if __name__ == "__main__":
    main()
