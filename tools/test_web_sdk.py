# SPDX-License-Identifier: GPL-3.0-only
"""Release-profile web SDK tests. The consumer only sees extracted SDK assets."""
import argparse
import json
from pathlib import Path
import platform
import shutil
import subprocess
import tempfile
import zipfile

from build_web_sdk import build, sha, TARGET


def run(*args):
    print(*args, flush=True)
    subprocess.run(args, check=True, timeout=360)


def extract(archive, variant, base):
    with zipfile.ZipFile(archive) as z:
        info = json.loads(z.read("manifest.json"))
        hashes = info["sha256"]
        if info["variant"] != variant or sorted(z.namelist()) != sorted([*hashes, "manifest.json"]):
            raise ValueError("Wrong SDK contents")
        for path, expected in hashes.items():
            if sha(z.read(path)) != expected:
                raise ValueError(f"Invalid checksum for {path}")
        z.extractall(base)


def test(variant):
    flags = [] if variant == "minimal" else ["--features", "aac,default-soundfont"]
    run("cargo", "clippy", "--locked", "-p", "kilox-wasm", "--target", TARGET, *flags, "--", "-Dwarnings")
    archive = build(variant)
    run("node", "tests/web/binding.mjs", variant)
    with tempfile.TemporaryDirectory(dir="target/web") as tmp:
        base = Path(tmp)
        extract(archive, variant, base)
        shutil.copyfile("tests/web/consumer.ts", base / "consumer.ts")
        run("node", "tests/web/node_modules/typescript/bin/tsc", "--noEmit", "--strict",
            "--target", "es2022", "--module", "esnext", "--moduleResolution", "bundler", base / "consumer.ts")
        for browser in ("chromium", "firefox"):
            run("node", "tests/web/run.mjs", variant, browser, base / "sdk", base / browser)


if __name__ == "__main__":
    parser = argparse.ArgumentParser()
    parser.add_argument("--variant", choices=["minimal", "standard"])
    args = parser.parse_args()
    print(platform.platform())
    for name in ("android-embedding", "embedding-budget-48_0", "lcdui-form-command-48_0",
                 "lcdui-widgets-48_0", "live-midi-burst-48_0"):
        print(name, sha(Path(f"tests/fixtures/{name}.jar").read_bytes()))
    run("node", "tests/web/audio.mjs")
    run("node", "tests/web/protocol.mjs")
    for selected in ([args.variant] if args.variant else ["minimal", "standard"]):
        test(selected)
