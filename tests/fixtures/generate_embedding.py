# SPDX-License-Identifier: GPL-3.0-only
"""Pack original embedding MIDlets and the synthetic MIDI/SoundFont test tone."""

import math
import struct
import sys
from pathlib import Path
from zipfile import ZIP_STORED, ZipFile, ZipInfo


def riff_chunk(tag, payload):
    return tag + struct.pack("<I", len(payload)) + payload + bytes(len(payload) % 2)


def soundfont():
    # One looping 440 Hz sine, one instrument, one General MIDI preset.
    wave = [round(10000 * math.sin(i * math.tau / 100)) for i in range(400)]
    samples = struct.pack("<446h", *wave, *([0] * 46))
    info = riff_chunk(b"ifil", struct.pack("<HH", 2, 1))
    info += riff_chunk(b"isng", b"EMU8000\0") + riff_chunk(b"INAM", b"Kilox sine\0\0")
    params = {
        b"phdr": struct.pack("<20sHHHIII", b"Sine", 0, 0, 0, 0, 0, 0)
        + struct.pack("<20sHHHIII", b"EOP", 0, 0, 1, 0, 0, 0),
        b"pbag": struct.pack("<4H", 0, 0, 1, 0),
        b"pmod": bytes(10),
        b"pgen": struct.pack("<4H", 41, 0, 0, 0),
        b"inst": struct.pack("<20sH20sH", b"Sine", 0, b"EOI", 1),
        b"ibag": struct.pack("<4H", 0, 0, 2, 0),
        b"imod": bytes(10),
        b"igen": struct.pack("<6H", 54, 1, 53, 0, 0, 0),
        b"shdr": struct.pack("<20s5IBbHH", b"Sine", 0, 400, 100, 300, 44000, 69, 0, 0, 1)
        + struct.pack("<20s5IBbHH", b"EOS", 400, 400, 400, 400, 44000, 0, 0, 0, 1),
    }
    return riff_chunk(
        b"RIFF",
        b"sfbk"
        + riff_chunk(b"LIST", b"INFO" + info)
        + riff_chunk(b"LIST", b"sdta" + riff_chunk(b"smpl", samples))
        + riff_chunk(b"LIST", b"pdta" + b"".join(riff_chunk(k, v) for k, v in params.items())),
    )


def pack(fixtures, classes, stem, names, resources=(), support=()):
    manifest = [
        "Manifest-Version: 1.0",
        "MIDlet-Name: Embedding Tests",
        "MIDlet-Version: 1.0",
        "MIDlet-Vendor: Kilox Tests",
        "MicroEdition-Configuration: CLDC-1.1",
        "MicroEdition-Profile: MIDP-2.0",
        *(f"MIDlet-{index}: {name}, , {name}" for index, name in enumerate(names, 1)),
        "",
        "",
    ]
    with ZipFile(fixtures / f"{stem}-48_0.jar", "w", allowZip64=False) as jar:
        entries = [("META-INF/MANIFEST.MF", "\r\n".join(manifest).encode("ascii"))]
        for name in [*names, *support]:
            data = (classes / f"{name}.class").read_bytes()
            if data[:8] != bytes.fromhex("cafebabe00000030"):
                raise ValueError(f"{name} must use class-file version 48.0")
            entries.append((f"{name}.class", data))
        for name, data in [*entries, *resources]:
            entry = ZipInfo(name, date_time=(1980, 1, 1, 0, 0, 0))
            entry.create_system = 0
            jar.writestr(entry, data, compress_type=ZIP_STORED)


if __name__ == "__main__":
    fixtures = Path(__file__).resolve().parent
    classes = Path(sys.argv[1])
    # Format 0, 96 ticks per quarter, A4 on, off after a quarter, then end.
    midi = bytes.fromhex("4d546864000000060000000100604d54726b0000000c009045606080450000ff2f00")
    pack(fixtures, classes, "embedding-config", ["EmbeddingConfigMidlet"], [("note.mid", midi)])
    pack(
        fixtures, classes, "embedding-budget",
        ["EmbeddingBudgetMidlet", "EmbeddingBudgetFaultMidlet"], support=["EmbeddingBudgetCanvas"],
    )
    (fixtures / "embedding-sine.sf2").write_bytes(soundfont())
