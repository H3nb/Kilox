#!/usr/bin/env python3
# SPDX-License-Identifier: GPL-3.0-only
"""Single-door verification gate for Kilox (local development and GitHub Actions CI).

Usage:
    python tools/verify.py --fast          # Quick daily checks
    python tools/verify.py --core          # Complete core Rust/VM/MIDP/Desktop/Libretro gate
    python tools/verify.py --sdk           # SDK & cross-adapter conformance checks
    python tools/verify.py --full          # Complete CI-equivalent gate (default)
    python tools/verify.py --release       # Full gate plus local qualification on Windows x64
    python tools/verify.py --only a,b,c    # Run specific checks by name

Available checks:
    classlib, file-sizes, licenses, links, fmt, clippy, isolated, cross, doc, tests, sdk1, sdk2, native, web, sdk5d
"""

from __future__ import annotations

import argparse
import json
import os
import re
import subprocess
import sys
import time
from pathlib import Path

from file_size_guard import check_file_sizes as _check_file_sizes

ROOT = Path(__file__).resolve().parent.parent

# Approved GPL-3.0-only-compatible SPDX license identifiers for Rust dependencies.
ALLOWED_SPDX_IDS: set[str] = {
    "0BSD",
    "Apache-2.0",
    "Apache-2.0 WITH LLVM-exception",
    "BSD-2-Clause",
    "BSD-3-Clause",
    "BSL-1.0",
    "CC0-1.0",
    "ISC",
    "MIT",
    "Unicode-3.0",
    "Unicode-DFS-2016",
    "Unlicense",
    "Zlib",
}

# Explicitly audited MPL-2.0 crates (Secondary License path to GPL-3.0-only; excluded from kilox-vm).
APPROVED_MPL2_CRATES: set[str] = {
    "symphonia",
    "symphonia-codec-aac",
    "symphonia-core",
    "symphonia-format-isomp4",
    "symphonia-metadata",
    "symphonia-utils-xiph",
}

ACTIVE_MARKDOWN_DOCS: tuple[str, ...] = (
    "AGENTS.md", "README.md", "CONTRIBUTING.md", "SECURITY.md",
    "crates/kilox-libretro/README.md", "crates/kilox-cabi/README.md",
    "crates/kilox-wasm/README.md", "examples/rust-sdk/README.md",
    "examples/android-native/README.md", "examples/native-sdk/README.md",
    "assets/fonts/fira-4.202/README.md", "assets/fonts/unifont-17.0.05/README.md",
    "assets/soundfonts/aosp-sonivox-eas-22k/README.md",
)


def run_cmd(cmd: list[str], *, env_extra: dict[str, str] | None = None) -> None:
    env = os.environ.copy()
    if env_extra:
        env.update(env_extra)
    print(f"  $ {' '.join(cmd)}", flush=True)
    proc = subprocess.run(cmd, cwd=ROOT, env=env)
    if proc.returncode != 0:
        raise RuntimeError(f"Command failed (exit {proc.returncode}): {' '.join(cmd)}")


def check_classlib() -> None:
    run_cmd([sys.executable, str(ROOT / "tools" / "build_classlib.py"), "--check"])


def check_file_sizes() -> None:
    _check_file_sizes(ROOT)


def _tokenize_spdx(expr: str) -> list[str]:
    # Normalize legacy slash separator ("MIT/Apache-2.0") to SPDX OR.
    normalized = re.sub(r"\s*/\s*", " OR ", expr.strip())
    tokens: list[str] = []
    i = 0
    n = len(normalized)
    while i < n:
        if normalized[i].isspace():
            i += 1
            continue
        if normalized[i] in "()":
            tokens.append(normalized[i])
            i += 1
            continue
        j = i
        while j < n and not normalized[j].isspace() and normalized[j] not in "()":
            j += 1
        word = normalized[i:j]
        # Combine "<id> WITH <exception>" as a single license token.
        if word == "WITH" and tokens:
            prev = tokens.pop()
            i = j
            while i < n and normalized[i].isspace():
                i += 1
            k = i
            while k < n and not normalized[k].isspace() and normalized[k] not in "()":
                k += 1
            exc = normalized[i:k]
            tokens.append(f"{prev} WITH {exc}")
            i = k
            continue
        tokens.append(word)
        i = j
    return tokens


def _spdx_is_compatible(expr: str, allowed: set[str]) -> bool:
    tokens = _tokenize_spdx(expr)
    pos = 0

    def parse_or() -> bool:
        nonlocal pos
        val = parse_and()
        while pos < len(tokens) and tokens[pos] == "OR":
            pos += 1
            rhs = parse_and()
            val = val or rhs
        return val

    def parse_and() -> bool:
        nonlocal pos
        val = parse_atom()
        while pos < len(tokens) and tokens[pos] == "AND":
            pos += 1
            rhs = parse_atom()
            val = val and rhs
        return val

    def parse_atom() -> bool:
        nonlocal pos
        if pos >= len(tokens):
            return False
        tok = tokens[pos]
        if tok == "(":
            pos += 1
            val = parse_or()
            if pos < len(tokens) and tokens[pos] == ")":
                pos += 1
            return val
        pos += 1
        return tok in allowed

    result = parse_or()
    return result and pos == len(tokens)


def release_dependencies(meta: dict, roots: list[str]) -> set[str]:
    nodes = {node["id"]: node for node in meta["resolve"]["nodes"]}
    visited = set()
    stack = roots.copy()
    while stack:
        current = stack.pop()
        if current in visited:
            continue
        visited.add(current)
        for dep in nodes[current]["deps"]:
            if any(edge["kind"] in (None, "build") for edge in dep["dep_kinds"]):
                stack.append(dep["pkg"])
    return visited


def project_license_errors(meta: dict) -> list[str]:
    errors = []
    members = set(meta["workspace_members"])
    for pkg in meta["packages"]:
        if pkg["id"] not in members:
            continue
        desktop = pkg["name"] == "kilox-desktop"
        expected = "GPL-3.0-only" if desktop else "MPL-2.0"
        if pkg["license"] != expected:
            errors.append(f"{pkg['name']} must declare {expected}")

    packages = {pkg["id"]: pkg for pkg in meta["packages"]}
    sdk = [pid for pid in members if packages[pid]["name"] != "kilox-desktop"]
    for pid in sorted(release_dependencies(meta, sdk)):
        pkg = packages[pid]
        if pid in members:
            if pid not in sdk:
                errors.append("SDK depends on GPL Player code")
        elif pkg["source"] is None:
            license_id = pkg.get("license") or ""
            if not _spdx_is_compatible(license_id, ALLOWED_SPDX_IDS):
                errors.append(f"SDK path dependency {pkg['name']} has unapproved license {license_id!r}")

    mpl, gpl = "MPL-2.0", "GPL-3.0-only"
    sources = {
        "src/**/*.rs": mpl, "classlib/**/*.java": mpl,
        **{f"examples/**/*.{ext}": "MIT" for ext in ("rs", "c", "py", "cs", "swift", "modulemap")},
        "tools/**/*.py": gpl,
        "tests/**/*.py": gpl, "tests/**/*.rs": gpl,
        "crates/kilox-wasm/web/*.js": mpl, "crates/kilox-wasm/web/*.d.ts": mpl,
        "tests/web/*.mjs": gpl, "tests/web/*.ts": gpl, "examples/web-sdk/*.js": "MIT",
        "crates/kilox-cabi/include/*.h": mpl,
        "crates/kilox-cabi/native/*": mpl,
        "crates/kilox-libretro/overlays/**/*.cfg": mpl,
        "crates/kilox-libretro/kilox_libretro.info": mpl,
    }
    exceptions = {
        "crates/kilox-ffi/examples/bench_baseline.rs": gpl,
    }
    for crate in (ROOT / "crates").glob("*"):
        if crate.is_dir():
            for pattern in ("src/**/*.rs", "src/**/*.wgsl", "tests/**/*.rs",
                            "tests/**/*.py", "examples/**/*.rs", "build.rs"):
                sources[f"crates/{crate.name}/{pattern}"] = gpl if crate.name == "kilox-desktop" else mpl
    for pattern, license_id in sources.items():
        for path in ROOT.glob(pattern):
            relative = path.relative_to(ROOT).as_posix()
            expected = exceptions.get(relative, license_id)
            prefix = "#" if path.suffix in (".py", ".cfg", ".info") else "//"
            with path.open(encoding="utf-8") as source:
                header = source.readline().strip()
                if path.suffix == ".py" and header.startswith("#!"):
                    header = source.readline().strip()
                if path.suffix == ".info":
                    licenses = [line.strip() for line in source if re.match(r"^\s*license\s*=", line)]
                    if licenses != [f'license = "{expected}"']:
                        errors.append(f"{relative} must advertise {expected}")
            if header != f"{prefix} SPDX-License-Identifier: {expected}":
                errors.append(f"{relative} must declare {expected}")
    return errors


def check_licenses() -> None:
    run_cmd([sys.executable, str(ROOT / "tools/test_licenses.py")])
    run_cmd([sys.executable, str(ROOT / "tools/test_unifont.py")])
    run_cmd([sys.executable, str(ROOT / "tools/convert_unifont.py"), "--check"])
    run_cmd([sys.executable, str(ROOT / "tools/build_soundfont.py"), "--check"])
    raw = subprocess.check_output(
        ["cargo", "metadata", "--locked", "--all-features", "--format-version", "1"],
        cwd=ROOT,
        text=True,
    )
    meta = json.loads(raw)
    packages_by_id = {pkg["id"]: pkg for pkg in meta["packages"]}

    external = [pkg for pkg in meta["packages"] if pkg.get("source") is not None]
    errors = project_license_errors(meta)

    for pkg in external:
        name = pkg["name"]
        version = pkg["version"]
        lic = pkg.get("license")
        if not lic:
            errors.append(f"{name} {version}: missing SPDX 'license' field in Cargo metadata")
            continue
        allowed = set(ALLOWED_SPDX_IDS)
        if name in APPROVED_MPL2_CRATES:
            allowed.add("MPL-2.0")
        if not _spdx_is_compatible(lic, allowed):
            errors.append(
                f"{name} {version}: unapproved or GPL-3.0-only-incompatible license '{lic}'"
            )

    # Verify kilox-vm does not transitively pull in any MPL-2.0 crate.
    members = set(meta["workspace_members"])
    vm = [pid for pid in members if packages_by_id[pid]["name"] == "kilox-vm"]
    for pid in sorted(release_dependencies(meta, vm) - members):
        dep_pkg = packages_by_id[pid]
        lic = dep_pkg.get("license") or ""
        if not _spdx_is_compatible(lic, ALLOWED_SPDX_IDS):
            errors.append(
                f"kilox-vm transitively depends on non-permissive crate "
                f"{dep_pkg['name']} {dep_pkg['version']} ({lic})"
            )

    if errors:
        for err in errors:
            print(f"  ERROR: {err}", file=sys.stderr)
        raise RuntimeError(f"{len(errors)} license compliance error(s)")

    print(
        f"  OK: {len(external)} external registry crates verified GPL-3.0-only-compatible "
        "(kilox-vm external dependencies permissively licensed)"
    )


def _github_heading_slug(heading: str) -> str:
    text = heading.strip()
    # Unwrap inline markdown links [label](url) -> label.
    text = re.sub(r"\[([^\]]+)\]\([^)]+\)", r"\1", text)
    # Strip backticks and emphasis markers while keeping identifier underscores intact.
    text = text.replace("`", "")
    text = re.sub(r"(\*\*|__|\*|~~)", "", text)
    text = text.lower()
    # Keep alphanumeric, underscore, spaces, and hyphens; drop punctuation.
    cleaned = []
    for ch in text:
        if ch.isalnum() or ch in ("_", " ", "-"):
            cleaned.append(ch)
    return "".join(cleaned).replace(" ", "-")


def _collect_anchors(path: Path) -> set[str]:
    slugs: set[str] = set()
    counts: dict[str, int] = {}
    in_fence = False
    for line in path.read_text(encoding="utf-8").splitlines():
        if line.strip().startswith("```"):
            in_fence = not in_fence
            continue
        if in_fence:
            continue
        m = re.match(r"^#{1,6}\s+(.+?)\s*#*$", line)
        if not m:
            continue
        base = _github_heading_slug(m.group(1))
        if base in counts:
            counts[base] += 1
            slugs.add(f"{base}-{counts[base]}")
        else:
            counts[base] = 0
            slugs.add(base)
    return slugs


def check_links() -> None:
    docs = [ROOT / rel for rel in ACTIVE_MARKDOWN_DOCS if (ROOT / rel).exists()]
    docs.extend(sorted((ROOT / "docs").glob("*.md")))

    anchor_cache: dict[Path, set[str]] = {}
    errors: list[str] = []

    for doc in docs:
        try:
            text = doc.read_text(encoding="utf-8")
        except UnicodeDecodeError as exc:
            errors.append(f"{doc.relative_to(ROOT).as_posix()}: invalid UTF-8 ({exc})")
            continue
        in_fence = False
        for lineno, line in enumerate(text.splitlines(), 1):
            if line.strip().startswith("```"):
                in_fence = not in_fence
                continue
            if in_fence:
                continue
            # Strip inline code spans so literal markdown syntax inside backticks is ignored.
            scan = re.sub(r"`[^`]*`", "", line)
            for link in re.findall(r"(?<!\!)\[[^\]]+\]\(([^)]+)\)", scan):
                if link.startswith(("http://", "https://", "mailto:")):
                    continue
                path_part, _, anchor = link.partition("#")
                target = (doc.parent / path_part).resolve() if path_part else doc.resolve()
                if not target.exists():
                    errors.append(
                        f"{doc.relative_to(ROOT).as_posix()}:{lineno}: broken path ({link})"
                    )
                    continue
                if anchor and target.is_file() and target.suffix.lower() == ".md":
                    if target not in anchor_cache:
                        anchor_cache[target] = _collect_anchors(target)
                    if anchor not in anchor_cache[target]:
                        errors.append(
                            f"{doc.relative_to(ROOT).as_posix()}:{lineno}: broken anchor ({link})"
                        )

    if errors:
        for err in errors:
            print(f"  ERROR: {err}", file=sys.stderr)
        raise RuntimeError(f"{len(errors)} broken internal documentation link(s)")

    print(f"  OK: {len(docs)} active Markdown documents checked with 0 broken links/anchors")


def check_fmt() -> None:
    run_cmd(["cargo", "fmt", "--all", "--", "--check"])


def check_clippy() -> None:
    run_cmd(["cargo", "clippy", "--locked", "--workspace", "--all-targets", "--", "-D", "warnings"])


def check_isolated() -> None:
    commands = [
        ["cargo", "check", "--locked", "-p", "kilox", "--no-default-features", "--lib"],
        ["cargo", "check", "--locked", "-p", "kilox", "--lib"],
        ["cargo", "check", "--locked", "-p", "kilox-ffi", "--lib"],
        ["cargo", "test", "--locked", "-p", "kilox-ffi"],
        ["cargo", "test", "--locked", "-p", "kilox-ffi", "--no-default-features"],
        ["cargo", "test", "--locked", "-p", "kilox-audio", "--no-default-features"],
        ["cargo", "test", "--locked", "-p", "kilox-audio", "--no-default-features", "--features", "aac"],
        ["cargo", "clippy", "--locked", "-p", "kilox-desktop", "--no-default-features", "--all-targets", "--", "-D", "warnings"],
        ["cargo", "test", "--locked", "-p", "kilox-desktop", "--no-default-features"],
        ["cargo", "clippy", "--locked", "-p", "kilox-desktop", "--features", "tls", "--all-targets", "--", "-D", "warnings"],
        ["cargo", "test", "--locked", "-p", "kilox-desktop", "--features", "tls"],
    ]
    for cmd in commands:
        run_cmd(cmd)


def check_cross() -> None:
    check = ["cargo", "check", "--locked", "--target"]
    run_cmd([*check, "wasm32-unknown-unknown", "-p", "kilox-ffi", "--no-default-features"])
    run_cmd([*check, "aarch64-linux-android", "-p", "kilox-ffi", "-p", "kilox-libretro"])


def check_doc() -> None:
    encoded = os.environ.get("CARGO_ENCODED_RUSTDOCFLAGS")
    if encoded is not None:
        sep = "\x1f"
        extra = f"-D{sep}rustdoc::broken_intra_doc_links"
        env_extra = {
            "CARGO_ENCODED_RUSTDOCFLAGS": f"{encoded}{sep}{extra}" if encoded else extra
        }
    else:
        existing = os.environ.get("RUSTDOCFLAGS", "").strip()
        flag = "-D rustdoc::broken_intra_doc_links"
        env_extra = {"RUSTDOCFLAGS": f"{existing} {flag}".strip()}
    run_cmd(["cargo", "doc", "--locked", "--workspace", "--no-deps"], env_extra=env_extra)


def check_tests() -> None:
    run_cmd(["cargo", "test", "--locked", "--workspace", "--no-fail-fast"])


def check_sdk1() -> None:
    run_cmd([sys.executable, str(ROOT / "tools" / "test_snapshot_exchange.py")])
    audio = ["--locked", "-p", "kilox-audio", "--features", "std-fs,default-soundfont"]
    run_cmd(["cargo", "test", *audio, "--lib", "soundfont_entry_points_agree"])
    for strategy in ("unwind", "abort"):
        run_cmd(["cargo", "run", *audio, "--example", "sf2_probe"],
                env_extra={"CARGO_PROFILE_DEV_PANIC": strategy,
                           "KILOX_PROBE_PANIC": strategy})


def check_sdk2() -> None:
    run_cmd([sys.executable, str(ROOT / "tools/check_sdk_api.py")])
    run_cmd([sys.executable, str(ROOT / "tools/test_release_contract.py")])
    manifest = ["--manifest-path", "examples/rust-sdk/Cargo.toml"]
    run_cmd(["cargo", "fmt", *manifest, "--", "--check"])
    for features in ([], ["--no-default-features"]):
        run_cmd(["cargo", "test", "--locked", *manifest, *features, "--test", "embedding"])


def check_sdk5d() -> None:
    run_cmd([sys.executable, str(ROOT / "tools/test_sdk_conformance.py")])


def check_web() -> None:
    run_cmd([sys.executable, str(ROOT / "tools" / "test_web_sdk.py")])


def check_native() -> None:
    run_cmd([sys.executable, str(ROOT / "tools" / "test_apple_archive.py")])
    run_cmd([sys.executable, str(ROOT / "tools" / "test_native_sdk.py")])


def check_fast_tests() -> None:
    pkgs = (
        "kilox-classfile", "kilox-host", "kilox-graphics", "kilox-3d",
        "kilox-audio", "kilox-vm", "kilox-midp", "kilox-ffi",
        "kilox-cabi", "kilox-libretro", "kilox-desktop",
    )
    run_cmd(["cargo", "test", "--locked", *[a for p in pkgs for a in ("-p", p)], "--no-fail-fast"])


CHECKS = {
    "classlib": check_classlib,
    "file-sizes": check_file_sizes,
    "licenses": check_licenses,
    "links": check_links,
    "fmt": check_fmt,
    "clippy": check_clippy,
    "isolated": check_isolated,
    "cross": check_cross,
    "doc": check_doc,
    "tests": check_tests,
    "sdk1": check_sdk1,
    "sdk2": check_sdk2,
    "native": check_native,
    "web": check_web,
    "sdk5d": check_sdk5d,
    "fast-tests": check_fast_tests,
}

FAST_SEQUENCE = ("file-sizes", "licenses", "links", "fmt", "clippy", "fast-tests")
CORE_SEQUENCE = (
    "classlib", "file-sizes", "licenses", "links", "fmt", "clippy", "isolated",
    "cross", "doc", "tests",
)
SDK_SEQUENCE = ("sdk1", "sdk2", "native", "web", "sdk5d")
FULL_SEQUENCE = (*CORE_SEQUENCE, *SDK_SEQUENCE)


def main() -> int:
    parser = argparse.ArgumentParser(description="Kilox single-door verification gate")
    mode = parser.add_mutually_exclusive_group()
    mode.add_argument("--fast", action="store_true", help="Quick daily gate (guardrails, fmt, clippy, crate unit tests)")
    mode.add_argument("--core", action="store_true", help="Complete core Rust/VM/MIDP/Desktop/Libretro gate")
    mode.add_argument("--sdk", action="store_true", help="SDK & cross-adapter conformance checks")
    mode.add_argument("--full", action="store_true", help="Complete CI-equivalent gate (default)")
    mode.add_argument("--only", type=str, help="Comma-separated list of specific checks to run")
    mode.add_argument("--release", action="store_true", help="Qualify clean local release archives")
    args = parser.parse_args()
    if args.release:
        from sdk_contents import clean_revision
        from qualify_sdk import qualify
        revision = clean_revision()

    if args.only:
        selected = [item.strip() for item in args.only.split(",") if item.strip()]
        unknown = [name for name in selected if name not in CHECKS]
        if unknown:
            print(f"Unknown check(s): {', '.join(unknown)}. Valid: {', '.join(CHECKS)}", file=sys.stderr)
            return 2
    elif args.fast:
        selected = list(FAST_SEQUENCE)
    elif args.core:
        selected = list(CORE_SEQUENCE)
    elif args.sdk:
        selected = list(SDK_SEQUENCE)
    else:
        selected = list(FULL_SEQUENCE)

    t_total = time.monotonic()
    ran_web = False
    for name in selected:
        print(f"\n==> [{name}]", flush=True)
        t0 = time.monotonic()
        try:
            if name == "sdk5d" and ran_web:
                run_cmd(
                    [sys.executable, str(ROOT / "tools/test_sdk_conformance.py"), "--reuse-web"]
                )
            else:
                CHECKS[name]()
        except Exception as exc:
            print(f"FAILED [{name}] ({time.monotonic() - t0:.2f}s): {exc}", file=sys.stderr)
            return 1
        if name == "web":
            ran_web = True
        print(f"<== [{name}] PASS ({time.monotonic() - t0:.2f}s)", flush=True)

    if args.release:
        qualify(revision)
    print(f"\nALL CHECKS PASSED ({len(selected)} checks in {time.monotonic() - t_total:.2f}s)")
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
