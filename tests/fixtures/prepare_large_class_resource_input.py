# SPDX-License-Identifier: GPL-3.0-only
"""Stage the original large-resource guest inputs with LF line endings."""

from pathlib import Path


ROOT = Path(__file__).resolve().parents[2]
FIXTURES = ROOT / "tests" / "fixtures"
OUTPUT = ROOT / "target" / "large-class-resource-input" / "tests" / "fixtures"
SOURCES = (
    Path("java/ResourceMidlet.java"),
    Path("java/LargeResourceArrayMidlet.java"),
    Path("api-lifecycle/javax/microedition/midlet/MIDlet.java"),
    Path("api-lifecycle/javax/microedition/midlet/MIDletStateChangeException.java"),
)


def main() -> None:
    for source in SOURCES:
        data = (FIXTURES / source).read_bytes().replace(b"\r\n", b"\n")
        output = OUTPUT / source
        output.parent.mkdir(parents=True, exist_ok=True)
        output.write_bytes(data)
    print(f"Staged {len(SOURCES)} LF-normalized original Java inputs under {OUTPUT}")


if __name__ == "__main__":
    main()
