# SPDX-License-Identifier: GPL-3.0-only
"""Pack the original MMAPI failure fixture and synthetic audio tones."""

import sys
from pathlib import Path
from zipfile import ZIP_STORED, ZipFile, ZipInfo


def main(classes: Path, amr_tone: Path) -> None:
    fixtures = Path(__file__).resolve().parent
    tones = fixtures.parents[1] / "crates/kilox-audio/tests/fixtures"
    manifest = (
        b"Manifest-Version: 1.0\r\n"
        b"MIDlet-Name: Audio Failure\r\n"
        b"MIDlet-Version: 1.0\r\n"
        b"MIDlet-Vendor: Kilox Tests\r\n"
        b"MIDlet-1: Audio Failure, , audio.PlaybackFailureMidlet\r\n"
        b"MicroEdition-Configuration: CLDC-1.1\r\n"
        b"MicroEdition-Profile: MIDP-2.0\r\n\r\n"
    )
    entries = [("META-INF/MANIFEST.MF", manifest)]
    for name in ("audio/PlaybackFailureMidlet.class", "audio/PlaybackFailureStream.class"):
        data = (classes / name).read_bytes()
        if data[:8] != bytes.fromhex("cafebabe00000030"):
            raise ValueError(f"{name} must use class-file version 48.0")
        entries.append((name, data))
    for extension in ("mp3", "m4a"):
        entries.append((f"audio/tone.{extension}", (tones / f"sine-440.{extension}").read_bytes()))
    entries.append(("audio/amr.3gp", amr_tone.read_bytes()))
    with ZipFile(fixtures / "playback-failure-48_0.jar", "w", allowZip64=False) as output:
        for name, data in entries:
            info = ZipInfo(name, date_time=(1980, 1, 1, 0, 0, 0))
            info.create_system = 0
            output.writestr(info, data, compress_type=ZIP_STORED)


if __name__ == "__main__":
    main(Path(sys.argv[1]), Path(sys.argv[2]))
