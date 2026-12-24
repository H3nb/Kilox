# SPDX-License-Identifier: GPL-3.0-only
"""Build a local, version-matched ES module. Run from workspace root."""
import argparse
import hashlib
import os
from pathlib import Path
import subprocess

VERSION = "0.2.130"
TARGET = "wasm32-unknown-unknown"
ROOT = Path("crates/kilox-wasm")


def build(variant):
    if subprocess.check_output(["wasm-bindgen", "--version"], text=True).strip() != f"wasm-bindgen {VERSION}":
        raise SystemExit(f"Install wasm-bindgen-cli {VERSION} with --locked")
    out = Path("target/web") / variant
    out.mkdir(parents=True, exist_ok=True)
    args = ["--locked", "--target", TARGET, "-p", "kilox-wasm", "--no-default-features"]
    if variant == "standard":
        args += ["--features", "aac,default-soundfont"]
    tree = subprocess.check_output(["cargo", "tree", *args, "-e", "normal", "--prefix", "none"], text=True)
    for name in ["kilox-cabi", "wgpu", "kilox-desktop", "kilox-libretro"]:
        if name + " v" in tree:
            raise SystemExit(f"Unexpected dependency {name}")
    digest = hashlib.sha256(variant.encode())
    for path in sorted([*ROOT.rglob("*.*"), Path("Cargo.lock"), Path(__file__)]):
        digest.update(path.read_bytes())
    digest.update(subprocess.check_output(["git", "rev-parse", "HEAD"]))
    identity = digest.hexdigest()[:24]
    env = dict(os.environ, KILOX_WEB_ID=identity,
               CARGO_TARGET_WASM32_UNKNOWN_UNKNOWN_RUSTFLAGS="-C link-arg=--max-memory=536870912")
    subprocess.run(["cargo", "build", "--profile", "dist", *args], env=env, check=True)
    subprocess.run(["wasm-bindgen", "--target", "web", "--typescript", "--out-dir", out / "private",
                    Path("target") / TARGET / "dist/kilox_wasm.wasm"], check=True)
    for path in (ROOT / "web").glob("*.*"):
        source = path.read_text(encoding="utf8").replace("@BUILD@", identity).replace("@VARIANT@", variant)
        (out / path.name).write_text(source, encoding="utf8", newline="\n")


if __name__ == "__main__":
    parser = argparse.ArgumentParser()
    parser.add_argument("variant", choices=["minimal", "standard"])
    build(parser.parse_args().variant)
