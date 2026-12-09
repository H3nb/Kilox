# SPDX-License-Identifier: GPL-3.0-only
"""Layered file-size guardrails for Kilox (invoked by tools/verify.py)."""

from __future__ import annotations

import os
import re
import sys
from pathlib import Path

# Layered thresholds (evidence-based from Kilox's empirical distribution and AI-edit ergonomics).
ADVISORY_PROD_LINES = 500
MAX_NEW_PROD_LINES = 700

ADVISORY_INLINE_TEST_LINES = 100
MAX_NEW_INLINE_TEST_LINES = 150

ADVISORY_PARENT_LINES = 300
MAX_NEW_PARENT_LINES = 400

ADVISORY_TEST_LINES = 550
MAX_NEW_TEST_LINES = 800

ADVISORY_JAVA_LINES = 600
MAX_NEW_JAVA_LINES = 850

ADVISORY_TOOL_PY_LINES = 450
MAX_NEW_TOOL_PY_LINES = 600

# Permanent architectural exceptions justified by measured benchmarks (not legacy tech debt).
ARCHITECTURAL_EXCEPTIONS: dict[str, tuple[int, str]] = {
    "crates/kilox-vm/src/execution/vm/hot_loop.rs": (
        2288,
        "Hot bytecode burst dispatch (~298 MIPS, docs/benchmarks.md); keep flat unless benchmarks stay parity-neutral",
    ),
}

# Frozen legacy ceilings for pure production Rust lines (excluding #[cfg(test)] blocks).
# Never grow these numbers; split by responsibility and lower the ceiling whenever a file shrinks.
LEGACY_PROD_CEILINGS: dict[str, int] = {
    "crates/kilox-vm/src/execution/vm/interpreter.rs": 3772,
    "crates/kilox-vm/src/execution/midp_ui/ui.rs": 3145,
    "crates/kilox-vm/src/execution/vm/verify.rs": 2773,
    "crates/kilox-vm/src/execution/vm/bundle.rs": 2717,
    "crates/kilox-vm/src/execution/midp_media.rs": 2052,
    "crates/kilox-vm/src/execution/vm/prepare.rs": 1935,
    "crates/kilox-vm/src/execution/midp_net_rms/http_connection.rs": 1941,
    "crates/kilox-vm/src/execution/vm/scheduler.rs": 1919,
    "crates/kilox-midp/src/session.rs": 1365,
    "crates/kilox-vm/src/execution/midp_ui/lcdui.rs": 1288,
    "crates/kilox-vm/src/execution/cldc/strings.rs": 1171,
    "crates/kilox-vm/src/execution/snapshot/vm.rs": 1138,
    "crates/kilox-vm/src/execution/vm/class_env.rs": 1107,
    "crates/kilox-vm/src/execution/snapshot/objects.rs": 1101,
    "crates/kilox-vm/src/execution/midp_ui/form_items.rs": 1080,
    "crates/kilox-desktop/src/diagnose/mod.rs": 1049,
    "crates/kilox-3d/src/mascot/model.rs": 1042,
    "crates/kilox-vm/src/execution/vm/inspect.rs": 1000,
    "crates/kilox-desktop/src/ui/player_view.rs": 996,
    "crates/kilox-vm/src/execution/natives/m3g.rs": 966,
    "crates/kilox-audio/src/mixer.rs": 961,
    "crates/kilox-wgpu/src/render3d/resident.rs": 957,
    "crates/kilox-vm/src/execution/cldc/java_thread.rs": 952,
    "crates/kilox-midp/src/session/midlet.rs": 934,
    "crates/kilox-graphics/src/graphics.rs": 932,
    "crates/kilox-vm/src/execution/cldc/byte_io.rs": 931,
    "crates/kilox-desktop/src/session.rs": 784,
    "crates/kilox-vm/src/execution/natives.rs": 914,
    "crates/kilox-vm/src/execution/vm/state.rs": 903,
    "crates/kilox-ffi/src/lib.rs": 896,
    "crates/kilox-vm/src/execution/natives/vfs.rs": 866,
    "crates/kilox-wgpu/src/render3d/resident/text_atlas.rs": 862,
    "crates/kilox-host/src/render3d.rs": 829,
    "crates/kilox-desktop/src/ui/mod.rs": 816,
    "crates/kilox-vm/src/execution/midp_net_rms/rms.rs": 811,
    "crates/kilox-3d/src/mascot/primitive.rs": 802,
    "crates/kilox-vm/src/execution/vm/hot_ops.rs": 781,
    "crates/kilox-vm/src/execution/vm/checked_exception.rs": 791,
    "crates/kilox-vm/src/execution/vm/class_reflection.rs": 779,
    "crates/kilox-vm/src/execution/vm/gc.rs": 764,
    "crates/kilox-vm/src/execution/midp_ui/form_render.rs": 767,
    "crates/kilox-vm/src/execution/snapshot/media_ui.rs": 760,
    "crates/kilox-desktop/src/ui/watch_panel.rs": 759,
    "crates/kilox-3d/src/software.rs": 743,
    "crates/kilox-vm/src/execution/natives/nokia.rs": 737,
    "crates/kilox-vm/src/records.rs": 729,
    "crates/kilox-3d/src/mascot/action.rs": 722,
    "crates/kilox-wgpu/src/render3d/resident/draw2d.rs": 705,
    "crates/kilox-audio/src/decode/smaf.rs": 702,
}

# Frozen legacy ceilings for inline #[cfg(test)] lines embedded in production Rust files (> 150).
LEGACY_INLINE_TEST_CEILINGS: dict[str, int] = {
    "crates/kilox-audio/src/lib.rs": 665,
    "crates/kilox-vm/src/execution/vm/gc.rs": 610,
    "crates/kilox-3d/src/mascot/primitive.rs": 579,
    "crates/kilox-vm/src/execution/cldc/byte_io.rs": 513,
    "crates/kilox-3d/src/mascot/model.rs": 376,
    "crates/kilox-vm/src/execution/vm/bundle.rs": 305,
    "crates/kilox-desktop/src/gpu_3d.rs": 279,
    "crates/kilox-libretro/src/input.rs": 257,
    "crates/kilox-3d/src/mascot/action.rs": 256,
    "crates/kilox-desktop/src/config.rs": 248,
    "crates/kilox-desktop/src/session.rs": 226,
    "crates/kilox-vm/src/execution/vm/verify.rs": 215,
    "crates/kilox-audio/src/smf_sequencer.rs": 213,
    "crates/kilox-graphics/src/graphics.rs": 208,
    "crates/kilox-audio/src/decode/wave.rs": 197,
    "crates/kilox-classfile/src/archive.rs": 169,
    "crates/kilox-audio/src/metadata.rs": 163,
    "crates/kilox-graphics/src/graphics/image.rs": 163,
    "crates/kilox-vm/src/execution/midp_ui/form.rs": 159,
    "crates/kilox-vm/src/execution/cldc/strings.rs": 157,
    "crates/kilox-vm/src/execution/vm/stack_map.rs": 153,
}

# Frozen legacy ceilings for parent/module-root Rust files (lib.rs, mod.rs, or foo.rs with prod submodules) (> 400).
LEGACY_PARENT_CEILINGS: dict[str, int] = {
    "crates/kilox-vm/src/execution/midp_media.rs": 2052,
    "crates/kilox-midp/src/session.rs": 1365,
    "crates/kilox-vm/src/execution/midp_ui/lcdui.rs": 1288,
    "crates/kilox-desktop/src/diagnose/mod.rs": 1049,
    "crates/kilox-vm/src/execution/natives/m3g.rs": 966,
    "crates/kilox-audio/src/mixer.rs": 961,
    "crates/kilox-wgpu/src/render3d/resident.rs": 957,
    "crates/kilox-graphics/src/graphics.rs": 932,
    "crates/kilox-vm/src/execution/natives.rs": 914,
    "crates/kilox-ffi/src/lib.rs": 896,
    "crates/kilox-desktop/src/ui/mod.rs": 816,
    "crates/kilox-vm/src/execution/vm/class_reflection.rs": 779,
    "crates/kilox-graphics/src/graphics/text.rs": 640,
    "crates/kilox-desktop/src/audit/mod.rs": 624,
    "crates/kilox-desktop/src/sweep/mod.rs": 578,
    "crates/kilox-classfile/src/archive.rs": 558,
    "crates/kilox-wgpu/src/render3d/mod.rs": 556,
    "crates/kilox-host/src/vfs.rs": 541,
    "crates/kilox-vm/src/execution/natives/gles.rs": 527,
    "crates/kilox-libretro/src/lib.rs": 494,
    "crates/kilox-desktop/src/gpu_window.rs": 492,
    "crates/kilox-wgpu/src/lib.rs": 445,
}

# Frozen legacy ceilings for test Rust files (> 800).
LEGACY_TEST_CEILINGS: dict[str, int] = {
    "crates/kilox-vm/tests/unit/execution.rs": 4781,
    "tests/vm_core/execution_tests.rs": 1598,
    "crates/kilox-3d/tests/software_renderer_tests.rs": 1051,
    "crates/kilox-libretro/src/tests.rs": 857,
    "tests/lcdui/canvas_runtime_tests.rs": 849,
}

# Frozen legacy ceilings for clean-room Java classlib sources (> 850).
LEGACY_JAVA_CEILINGS: dict[str, int] = {
    "classlib/src/javax/microedition/m3g/Loader.java": 919,
    "classlib/src/javax/microedition/m3g/Graphics3D.java": 875,
}

# Frozen legacy ceilings for Python helper scripts in tools/ (> 600).
LEGACY_TOOL_PY_CEILINGS: dict[str, int] = {
    "tools/audit_midlet_audio.py": 1127,
}

_SKIP_DIRS = {".git", "target", ".idea", "node_modules", "__pycache__", ".gradle", "build"}
_CFG_TEST_RE = re.compile(r"^\s*#\[cfg\((?:test|all\([^)]*\btest\b[^)]*\))\)\]\s*$")


def _strip_rust_comments_and_strings(line: str) -> str:
    out: list[str] = []
    i = 0
    n = len(line)
    in_str = False
    in_char = False
    while i < n:
        ch = line[i]
        if in_str:
            if ch == "\\" and i + 1 < n:
                i += 2
                continue
            if ch == '"':
                in_str = False
            i += 1
            continue
        if in_char:
            if ch == "\\" and i + 1 < n:
                i += 2
                continue
            if ch == "'":
                in_char = False
            i += 1
            continue
        if ch == "/" and i + 1 < n and line[i + 1] == "/":
            break
        if ch == '"':
            in_str = True
            i += 1
            continue
        if ch == "'" and i + 2 < n and (
            line[i + 2] == "'" or (line[i + 1] == "\\" and i + 3 < n)
        ):
            in_char = True
            i += 1
            continue
        out.append(ch)
        i += 1
    return "".join(out)


def _count_inline_test_lines(lines: list[str]) -> int:
    test_lines = 0
    i = 0
    n = len(lines)
    while i < n:
        if _CFG_TEST_RE.match(lines[i]):
            start = i
            i += 1
            while i < n and (
                lines[i].strip().startswith("#[")
                or lines[i].strip().startswith("//")
                or lines[i].strip() == ""
            ):
                i += 1
            depth = 0
            found_brace = False
            while i < n:
                code = _strip_rust_comments_and_strings(lines[i])
                for ch in code:
                    if ch == "{":
                        depth += 1
                        found_brace = True
                    elif ch == "}":
                        depth -= 1
                i += 1
                if found_brace and depth <= 0:
                    break
                if not found_brace and ";" in code:
                    break
            test_lines += i - start
        else:
            i += 1
    return test_lines


def _is_test_rs(rel: str) -> bool:
    return "/tests/" in rel or rel.endswith("_tests.rs") or rel.endswith("/tests.rs")


def _has_prod_submodules(path: Path) -> bool:
    if path.name in ("lib.rs", "mod.rs"):
        return True
    sibling_dir = path.with_suffix("")
    if not sibling_dir.is_dir():
        return False
    for dp, dns, fns in os.walk(sibling_dir):
        dns[:] = [d for d in dns if d not in _SKIP_DIRS]
        for fn in fns:
            if not fn.endswith(".rs"):
                continue
            sub_rel = (Path(dp) / fn).as_posix()
            if not _is_test_rs(sub_rel):
                return True
    return False


def _walk_files(base: Path, suffix: str) -> list[Path]:
    if not base.exists():
        return []
    found: list[Path] = []
    for dp, dns, fns in os.walk(base):
        dns[:] = sorted(d for d in dns if d not in _SKIP_DIRS)
        for fn in sorted(fns):
            if fn.endswith(suffix):
                found.append(Path(dp) / fn)
    return found


def _check_metric(
    rel: str,
    actual: int,
    label: str,
    limit: int,
    advisory: int,
    ceilings: dict[str, int],
    seen: set[str],
    violations: list[str],
    advisories: list[str],
    ratchets: list[str],
) -> None:
    if rel in ceilings:
        seen.add(rel)
        ceiling = ceilings[rel]
        if actual > ceiling:
            violations.append(
                f"{rel} [{label}]: {actual} lines exceeds frozen legacy ceiling {ceiling} "
                f"(+{actual - ceiling}); split by responsibility instead"
            )
        elif actual <= limit:
            ratchets.append(
                f"{rel} [{label}]: now {actual} <= {limit}; remove from frozen legacy list"
            )
        elif actual < ceiling:
            ratchets.append(
                f"{rel} [{label}]: shrank {ceiling} -> {actual}; lower ceiling in tools/file_size_guard.py"
            )
    elif actual > limit:
        violations.append(
            f"{rel} [{label}]: {actual} lines exceeds {limit}-line limit; split into focused modules"
        )
    elif actual > advisory:
        advisories.append(f"{rel} [{label}]: {actual} lines (target <= {advisory})")


def check_file_sizes(root: Path) -> None:
    violations: list[str] = []
    advisories: list[str] = []
    ratchets: list[str] = []

    seen_prod: set[str] = set()
    seen_inline: set[str] = set()
    seen_parent: set[str] = set()
    seen_test: set[str] = set()
    seen_java: set[str] = set()
    seen_py: set[str] = set()
    seen_arch: set[str] = set()

    for base in (root / "crates", root / "src"):
        for path in _walk_files(base, ".rs"):
            rel = path.relative_to(root).as_posix()
            if "/examples/" in rel or "/benches/" in rel:
                continue
            lines = path.read_text(encoding="utf-8", errors="replace").splitlines()
            total = len(lines)
            if _is_test_rs(rel):
                _check_metric(
                    rel, total, "test", MAX_NEW_TEST_LINES, ADVISORY_TEST_LINES,
                    LEGACY_TEST_CEILINGS, seen_test, violations, advisories, ratchets,
                )
                continue

            inline_test = _count_inline_test_lines(lines)
            prod_lines = total - inline_test

            if rel in ARCHITECTURAL_EXCEPTIONS:
                seen_arch.add(rel)
                arch_ceil, reason = ARCHITECTURAL_EXCEPTIONS[rel]
                if prod_lines > arch_ceil:
                    violations.append(
                        f"{rel} [arch-exception]: {prod_lines} lines exceeds ceiling {arch_ceil} ({reason})"
                    )
            else:
                _check_metric(
                    rel, prod_lines, "prod", MAX_NEW_PROD_LINES, ADVISORY_PROD_LINES,
                    LEGACY_PROD_CEILINGS, seen_prod, violations, advisories, ratchets,
                )

            _check_metric(
                rel, inline_test, "inline-test", MAX_NEW_INLINE_TEST_LINES, ADVISORY_INLINE_TEST_LINES,
                LEGACY_INLINE_TEST_CEILINGS, seen_inline, violations, advisories, ratchets,
            )

            if _has_prod_submodules(path):
                _check_metric(
                    rel, prod_lines, "parent", MAX_NEW_PARENT_LINES, ADVISORY_PARENT_LINES,
                    LEGACY_PARENT_CEILINGS, seen_parent, violations, advisories, ratchets,
                )

    for path in _walk_files(root / "tests", ".rs"):
        rel = path.relative_to(root).as_posix()
        if "/fixtures/" in f"/{rel}":
            continue
        total = len(path.read_text(encoding="utf-8", errors="replace").splitlines())
        _check_metric(
            rel, total, "test", MAX_NEW_TEST_LINES, ADVISORY_TEST_LINES,
            LEGACY_TEST_CEILINGS, seen_test, violations, advisories, ratchets,
        )

    for path in _walk_files(root / "classlib" / "src", ".java"):
        rel = path.relative_to(root).as_posix()
        total = len(path.read_text(encoding="utf-8", errors="replace").splitlines())
        _check_metric(
            rel, total, "java", MAX_NEW_JAVA_LINES, ADVISORY_JAVA_LINES,
            LEGACY_JAVA_CEILINGS, seen_java, violations, advisories, ratchets,
        )

    for path in sorted((root / "tools").glob("*.py")):
        rel = path.relative_to(root).as_posix()
        total = len(path.read_text(encoding="utf-8", errors="replace").splitlines())
        _check_metric(
            rel, total, "tool-py", MAX_NEW_TOOL_PY_LINES, ADVISORY_TOOL_PY_LINES,
            LEGACY_TOOL_PY_CEILINGS, seen_py, violations, advisories, ratchets,
        )

    if advisories:
        print(f"  Advisory ({len(advisories)} items above soft target):")
        for item in advisories:
            print(f"    - {item}")

    if ratchets:
        print(f"  Ratchet available ({len(ratchets)} frozen ceiling(s) can be lowered/removed):")
        for item in ratchets:
            print(f"    - {item}")

    stale: list[str] = []
    for label, table, seen in (
        ("prod", LEGACY_PROD_CEILINGS, seen_prod),
        ("inline-test", LEGACY_INLINE_TEST_CEILINGS, seen_inline),
        ("parent", LEGACY_PARENT_CEILINGS, seen_parent),
        ("test", LEGACY_TEST_CEILINGS, seen_test),
        ("java", LEGACY_JAVA_CEILINGS, seen_java),
        ("tool-py", LEGACY_TOOL_PY_CEILINGS, seen_py),
        ("arch-exception", ARCHITECTURAL_EXCEPTIONS, seen_arch),
    ):
        for item in sorted(set(table) - seen):
            stale.append(f"{item} [{label}]")
    if stale:
        print("  Note: legacy ceiling entries no longer apply (remove from tools/file_size_guard.py):")
        for item in stale:
            print(f"    - {item}")

    if violations:
        for v in violations:
            print(f"  ERROR: {v}", file=sys.stderr)
        raise RuntimeError(f"{len(violations)} file-size guardrail violation(s)")

    print(
        f"  OK: 0 file-size violations "
        f"(caps: prod<={MAX_NEW_PROD_LINES}, inline-test<={MAX_NEW_INLINE_TEST_LINES}, "
        f"parent<={MAX_NEW_PARENT_LINES}, test<={MAX_NEW_TEST_LINES}, "
        f"java<={MAX_NEW_JAVA_LINES}, tool-py<={MAX_NEW_TOOL_PY_LINES}; "
        f"legacy debt: {len(seen_prod)} prod, {len(seen_inline)} inline-test, "
        f"{len(seen_parent)} parent, {len(seen_test)} test, {len(seen_java)} java, "
        f"{len(seen_py)} tool-py; {len(seen_arch)} arch exception)"
    )
