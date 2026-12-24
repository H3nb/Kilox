# SPDX-License-Identifier: GPL-3.0-only
"""Build a local, version-matched ES module. Run from workspace root."""
import argparse
import hashlib
import gzip
import json
import tempfile
import zipfile
from sdk_contents import inspect_assets, notices, source, sha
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
    flags = ["-Clink-arg=--max-memory=536870912", f"--remap-path-prefix={Path.home()}=home",
             f"--remap-path-prefix={Path.cwd()}=kilox"]
    if "CARGO_HOME" in os.environ:
        flags.append(f"--remap-path-prefix={os.environ['CARGO_HOME']}=cargo")
    env = dict(os.environ, KILOX_WEB_ID=identity, CARGO_PROFILE_DIST_STRIP="none",
               CARGO_ENCODED_RUSTFLAGS="\x1f".join(flags))
    subprocess.run(["cargo", "build", "--profile", "dist", *args], env=env, check=True)
    subprocess.run(["wasm-bindgen", "--target", "web", "--typescript", "--out-dir", out / "private",
                    Path("target") / TARGET / "dist/kilox_wasm.wasm"], check=True)
    with (out / "private/kilox_wasm.js").open("a", encoding="utf8", newline="\n") as glue:
        glue.write(f"\nexport const glueBuild = '{identity}'\n")
    (out / "example").mkdir(exist_ok=True)
    paths = [*(ROOT / "web").glob("*.js"), ROOT / "web/index.d.ts", ROOT / "README.md",
             *(Path("examples/web-sdk") / name for name in ("index.html", "style.css", "main.js"))]
    runtime = []
    for path in paths:
        source = path.read_text(encoding="utf8").replace("@BUILD@", identity).replace("@VARIANT@", variant)
        dest = out / "example" if path.parent.name == "web-sdk" else out
        runtime.append(dest / path.name)
        (dest / path.name).write_text(source, encoding="utf8", newline="\n")

    return package(out, variant, identity, args, runtime)


def package(out, variant, identity, args, runtime):
    binary = out / "private/kilox_wasm_bg.wasm"
    minimal = variant == "minimal"
    assets = inspect_assets(binary, minimal)
    revision = subprocess.check_output(["git", "rev-parse", "HEAD"], text=True).strip()
    archive = out.parent / f"kilox-web-{variant}.zip"
    with tempfile.TemporaryDirectory(dir=out.parent) as tmp:
        root = Path(tmp)
        # sdk_contents distinguishes the minimal graph by --no-default-features.
        # The adapter itself has empty defaults.
        inventory = notices(root, args if minimal else [x for x in args if x != "--no-default-features"])
        source(root, revision, minimal)
        info = dict(build=identity, revision=revision, variant=variant, assets=assets,
                    rustc=subprocess.check_output(["rustc", "-V"], text=True).strip(),
                    bindgen=VERSION, dependencies=inventory, raw=binary.stat().st_size,
                    gzip=len(gzip.compress(binary.read_bytes(), mtime=0)))
        paths = {p.relative_to(root).as_posix(): p for p in root.rglob("*") if p.is_file()}
        for path in [*runtime, binary, binary.parent / "kilox_wasm.js"]:
            paths["sdk/" + path.relative_to(out).as_posix()] = path
        info["sha256"] = {k: sha(v.read_bytes()) for k, v in paths.items()}
        with zipfile.ZipFile(root / archive.name, "w", zipfile.ZIP_DEFLATED) as z:
            for name, path in sorted(paths.items()):
                z.writestr(zipfile.ZipInfo(name), path.read_bytes(), zipfile.ZIP_DEFLATED)
            z.writestr(zipfile.ZipInfo("manifest.json"), json.dumps(info, sort_keys=True, indent=2))
        (root / archive.name).replace(archive)
    print(archive, info["raw"], info["gzip"])
    return archive


if __name__ == "__main__":
    parser = argparse.ArgumentParser()
    parser.add_argument("variant", choices=["minimal", "standard"])
    build(parser.parse_args().variant)
