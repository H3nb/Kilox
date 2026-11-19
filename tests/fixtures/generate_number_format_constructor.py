# SPDX-License-Identifier: GPL-3.0-only
"""Build the original Java 48.0 NumberFormatException constructor fixture."""

from pathlib import Path
import subprocess
import sys
import tempfile


ROOT = Path(__file__).resolve().parent
SOURCE = ROOT / "java" / "NumberFormatConstructorProof.java"
OUTPUT = ROOT / "compiled" / "NumberFormatConstructorProof.class"


def main() -> None:
    if len(sys.argv) != 2:
        raise SystemExit("usage: generate_number_format_constructor.py ECJ_JAR")

    compiler = Path(sys.argv[1])
    with tempfile.TemporaryDirectory(prefix="kilox-number-format-fixture-") as temporary:
        classes = Path(temporary) / "classes"
        classes.mkdir()
        subprocess.run(
            [
                "java",
                "-jar",
                str(compiler),
                "-source",
                "1.4",
                "-target",
                "1.4",
                "-g:none",
                "-warn:-unused",
                "-warn:-serial",
                "-d",
                str(classes),
                str(SOURCE),
            ],
            check=True,
        )
        payload = (classes / "NumberFormatConstructorProof.class").read_bytes()
        if payload[:8] != b"\xca\xfe\xba\xbe\x00\x00\x00\x30":
            raise SystemExit("expected ECJ Java 1.4 class-file version 48.0")
        OUTPUT.write_bytes(payload)


if __name__ == "__main__":
    main()
