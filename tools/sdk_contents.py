# SPDX-License-Identifier: GPL-3.0-only
"""Target-specific source, attribution and binary checks for the native SDK."""
import hashlib
import re
import json
from pathlib import Path
import shutil
import subprocess
import tomllib

ROOT = Path(__file__).resolve().parents[1]
BANK = "assets/soundfonts/aosp-sonivox-eas-22k"
FONT = "assets/fonts/unifont-17.0.05"
FIRA = "assets/fonts/fira-4.202"
ASSETS = [FONT + "/bitmap.bin.zlib", FIRA + "/bitmap.bin.zlib",
          *sorted(p.relative_to(ROOT).as_posix() for p in (ROOT / "classlib").glob("kilox-classlib-*.jar"))]


def sdk_version(name="kilox-ffi"):
    manifest = ROOT / "crates" / name / "Cargo.toml"
    return tomllib.loads(manifest.read_text(encoding="utf8"))["package"]["version"]


def abi_version():
    header = (ROOT / "crates/kilox-cabi/include/kilox.h").read_text(encoding="utf8")
    match = re.search(r"^#define KILOX_ABI_VERSION (0x[0-9a-fA-F]+)u$", header, re.M)
    if not match:
        raise ValueError("Missing ABI version")
    return int(match[1], 16)


def clean_revision(expected=None):
    def git(*args):
        return subprocess.check_output(["git", *args], cwd=ROOT, text=True).strip()
    revision = git("rev-parse", "HEAD")
    if (expected and expected != revision) or git("status", "--porcelain"):
        raise ValueError("Release packaging requires one unchanged, clean revision")
    return revision


def sha(data):
    return hashlib.sha256(data).hexdigest()


def cargo(*args):
    return subprocess.check_output(["cargo", *args], cwd=ROOT, encoding="utf-8")


def dependencies(flags):
    # Cargo metadata alone unifies unrelated workspace features. Get the actual
    # target closure from tree and join by locked package name and version.
    tree = cargo("tree", *flags, "--edges", "normal,build", "--prefix", "none",
                 "--format", "{p}|{f}")
    active = {}
    for line in tree.splitlines():
        package, features = line.removesuffix(" (*)").split("|")
        name, version = package.split()[:2]
        active.setdefault((name, version.removeprefix("v")), set()).update(
            filter(None, features.split(",")))
    meta = json.loads(cargo("metadata", "--locked", "--offline", "--format-version=1"))
    packages = [p for p in meta["packages"] if (p["name"], p["version"]) in active]
    if len(packages) != len(active):
        raise ValueError("Ambiguous or missing SDK dependency")
    minimal = "--no-default-features" in flags
    names = {name for name, _ in active}
    if not {"amr-nb", "nanomp3", "rustysynth"} <= names or names & {"kilox-desktop", "kilox-libretro"}:
        raise ValueError("Unexpected codec or frontend dependency")
    if ("symphonia-codec-aac" in names) == minimal:
        raise ValueError("Unexpected AAC graph")
    for p in packages:
        features = active[p["name"], p["version"]]
        if p["name"] in {"kilox-cabi", "kilox-ffi", "kilox-audio"}:
            expected = set() if minimal else {"aac", "default-soundfont"}
            if (features & {"aac", "default-soundfont", "workbench", "std-fs"}) != expected:
                raise ValueError(f"Unexpected features for {p['name']}: {features}")
        p["enabled"] = sorted(features)
    return packages


def copy_file(src, dest):
    dest.parent.mkdir(parents=True, exist_ok=True)
    shutil.copyfile(src, dest)


def notices(folder, flags):
    dest = folder / "notices"
    for path in ["LICENSE", "LICENSES/MIT.txt", "LICENSES/MPL-2.0.txt",
                 FIRA + "/LICENSE", FONT + "/COPYRIGHT.font", FONT + "/upstream/OFL-1.1.txt"]:
        copy_file(ROOT / path, dest / path)
    if "--no-default-features" not in flags:
        for name in ["LICENSE", "NOTICE"]:
            copy_file(ROOT / BANK / name, dest / BANK / name)
    rust = Path(subprocess.check_output(["rustc", "--print", "sysroot"], text=True).strip())
    rust /= "share/doc/rust"
    copy_file(rust / "COPYRIGHT-library.html", dest / "rust/COPYRIGHT-library.html")
    shutil.copytree(rust / "licenses", dest / "rust/licenses")
    lock = tomllib.loads((ROOT / "Cargo.lock").read_text())["package"]
    checksums = {(p["name"], p["version"]): p.get("checksum") for p in lock}
    inventory = []
    for pkg in dependencies(flags):
        name, version = pkg["name"], pkg["version"]
        item = {k: pkg[k] for k in ("name", "version", "license", "enabled")}
        inventory.append(item)
        if not pkg["source"]:
            if pkg["license"] != "MPL-2.0":
                raise ValueError("Unexpected workspace license")
            continue
        base = Path(pkg["manifest_path"]).parent
        archive = base.parents[2] / "cache" / base.parent.name / (base.name + ".crate")
        item["sha256"] = sha(archive.read_bytes())
        if item["sha256"] != checksums[name, version]:
            raise ValueError(f"Registry checksum mismatch for {name}")
        copy_file(archive, folder / "sources/registry" / archive.name)
        output = dest / base.name
        for file in base.iterdir():
            if file.is_file() and file.name.lower().startswith(("license", "notice", "copyright")):
                copy_file(file, output / file.name)
        if name == "rustysynth" and version == "1.3.8":
            copy_file(ROOT / "LICENSES/RustySynth-1.3.8.txt", output / "LICENSE.txt")
        if name.startswith("symphonia"):
            copy_file(ROOT / "LICENSES/MPL-2.0.txt", output / "LICENSE")
            if name == "symphonia-codec-aac":
                copy_file(base / "README.md", output / "README.md")
        if not output.exists() or not any(p.name.lower().startswith("license") for p in output.iterdir()):
            raise ValueError(f"Missing license for {name}")
        if name == "amr-nb" and not (output / "NOTICE").is_file():
            raise ValueError("Missing AMR attribution")
    return inventory


def source(folder, revision, minimal):
    paths = ["Cargo.toml", "Cargo.lock", "src", "classlib", "crates", "assets/fonts",
             "tools", "LICENSE", "LICENSES", "examples", "docs/licensing.md",
             "docs/native-sdk.md", "docs/KILOX_CABI_RFC.md", "tests/fixtures/android-embedding.jar",
             "tests/fixtures/java/AndroidEmbeddingMidlet.java", "tests/web",
             "tests/fixtures/embedding-budget-48_0.jar", "tests/fixtures/lcdui-widgets-48_0.jar",
             "tests/fixtures/live-midi-burst-48_0.jar", "tests/fixtures/lcdui-form-command-48_0.jar",
             "tests/fixtures/platform-request-48_0.jar", "tests/fixtures/java/SdkConformance.java",
             "docs/sdk-compatibility.md"]
    if not minimal:
        paths.append("assets/soundfonts")
    output = folder / "sources/kilox.zip"
    output.parent.mkdir(exist_ok=True)
    subprocess.run(["git", "-c", "core.autocrlf=false", "archive", "--format=zip", "-o", output, revision, "--", *paths],
                   cwd=ROOT, check=True)


def inspect_assets(binary, minimal):
    data = binary.read_bytes()
    for local in (ROOT, Path.home()):
        if str(local).encode() in data or str(local).encode("utf-16le") in data:
            raise ValueError(f"Local path in {binary.name}")
    assets = {}
    for path in ASSETS + [BANK + "/bank.bin"]:
        asset = (ROOT / path).read_bytes()
        expected = not (minimal and path.endswith("/bank.bin"))
        if (asset in data) != expected:
            raise ValueError(f"Asset mismatch in {binary.name}: {path}")
        if expected:
            assets[path] = sha(asset)
    return assets
