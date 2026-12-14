# SPDX-License-Identifier: GPL-3.0-only
"""Layered file-size guardrails for Kilox (invoked by tools/verify.py)."""

from __future__ import annotations

import difflib
import os
import re
import subprocess
import sys
from collections import Counter
from pathlib import Path

# Layered thresholds (evidence-based from Kilox's empirical distribution and AI-edit ergonomics).
ADVISORY_PROD_LINES = 500
MAX_NEW_PROD_LINES = 700
ADVISORY_FUNCTION_LINES = 120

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
    "crates/kilox-vm/src/execution/vm/interp/reg_loop.rs": (
        920,
        "Register IR hot burst dispatch (~437 MIPS compute / ~215 MIPS sync_vector); keep flat unless benchmarks stay parity-neutral",
    ),
}

# Frozen legacy ceilings for pure production Rust lines (excluding #[cfg(test)] blocks).
# Never grow these numbers; split by responsibility and lower the ceiling whenever a file shrinks.
LEGACY_PROD_CEILINGS: dict[str, int] = {
}

# Frozen legacy ceilings for inline #[cfg(test)] lines embedded in production Rust files (> 150).
LEGACY_INLINE_TEST_CEILINGS: dict[str, int] = {}

# Frozen legacy ceilings for parent/module-root Rust files (lib.rs, mod.rs, or foo.rs with prod submodules) (> 400).
LEGACY_PARENT_CEILINGS: dict[str, int] = {
}

# Frozen legacy ceilings for test Rust files (> 800).
LEGACY_TEST_CEILINGS: dict[str, int] = {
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
_RUST_FUNCTION_RE = re.compile(
    r"^\s*(?:pub(?:\([^)]*\))?\s+)?(?:const\s+)?(?:async\s+)?"
    r"(?:unsafe\s+)?(?:extern\s+)?fn\s+(\w+)\b"
)
_FLAT_DISPATCH_MARKER = "// file-size: flat dispatch table"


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


def _inline_test_spans(lines: list[str]):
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
            yield start, i
        else:
            i += 1


def _git_output(root: Path, *args: str) -> str | None:
    try:
        result = subprocess.run(
            ["git", *args], cwd=root, capture_output=True, encoding="utf-8", errors="replace"
        )
    except OSError:
        return None
    return result.stdout if result.returncode == 0 else None


def _function_baseline(root: Path) -> tuple[str | None, set[str]]:
    # Check local edits against HEAD and a clean checkout against its parent.
    changed = _git_output(root, "diff", "--name-only", "-z", "HEAD", "--", "*.rs")
    untracked = _git_output(root, "ls-files", "--others", "--exclude-standard", "-z", "--", "*.rs")
    if changed or untracked:
        return "HEAD", set((changed or "").split("\0") + (untracked or "").split("\0"))
    if _git_output(root, "rev-parse", "--verify", "HEAD^") is not None:
        committed = _git_output(root, "diff", "--name-only", "-z", "HEAD^", "HEAD", "--", "*.rs")
        return "HEAD^", set((committed or "").split("\0"))
    # With no parent available, report against the current source alone.
    return None, set()


def _new_long_functions(
    rel: str, lines: list[str], before: list[str], test_spans: list[tuple[int, int]]
):
    unchanged = {
        i
        for _, start, length in difflib.SequenceMatcher(None, before, lines, autojunk=False).get_matching_blocks()
        for i in range(start, start + length)
    }
    test_lines = {i for start, end in test_spans for i in range(start, end)}
    code = [_strip_rust_comments_and_strings(line) for line in lines]
    old_functions = Counter(
        match[1]
        for line in before
        if (match := _RUST_FUNCTION_RE.match(_strip_rust_comments_and_strings(line)))
    )
    new_functions = Counter(match[1] for line in code if (match := _RUST_FUNCTION_RE.match(line)))
    for start, header in enumerate(code):
        if start in unchanged or start in test_lines:
            continue
        function = _RUST_FUNCTION_RE.match(header)
        if function is None or new_functions[function[1]] <= old_functions[function[1]]:
            continue
        marked_dispatch = False
        for previous in reversed(lines[:start]):
            text = previous.strip()
            if not text or text.startswith(("//", "#[")):
                marked_dispatch |= text == _FLAT_DISPATCH_MARKER
            else:
                break
        if marked_dispatch:
            continue
        depth = 0
        opened = False
        for end in range(start, len(lines)):
            line = code[end]
            depth += line.count("{") - line.count("}")
            opened |= "{" in line
            if not opened and ";" in line:
                break
            if opened and depth == 0:
                length = end - start + 1
                if length > ADVISORY_FUNCTION_LINES:
                    yield (
                        f"{rel}:{start + 1} [function {function[1]}]: {length} lines "
                        f"(target <= {ADVISORY_FUNCTION_LINES})"
                    )
                break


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
    base_revision, changed_rust = _function_baseline(root)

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

            test_spans = list(_inline_test_spans(lines))
            inline_test = sum(end - start for start, end in test_spans)
            prod_lines = total - inline_test

            if rel in ARCHITECTURAL_EXCEPTIONS:
                seen_arch.add(rel)
                arch_ceil, reason = ARCHITECTURAL_EXCEPTIONS[rel]
                if prod_lines > arch_ceil:
                    violations.append(
                        f"{rel} [arch-exception]: {prod_lines} lines exceeds ceiling {arch_ceil} ({reason})"
                    )
            else:
                if base_revision is None or rel in changed_rust:
                    before = _git_output(root, "show", f"{base_revision}:{rel}") if base_revision else None
                    advisories.extend(
                        _new_long_functions(rel, lines, (before or "").splitlines(), test_spans)
                    )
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
