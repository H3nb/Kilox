#!/usr/bin/env python3
# SPDX-License-Identifier: GPL-3.0-only
"""Inventory MIDlet JAR audio assets and bytecode API references without extraction."""

from __future__ import annotations

import argparse
import collections
import concurrent.futures
import csv
import json
import os
import re
import struct
import sys
import time
import zipfile
from pathlib import Path


AUDIO_EXTENSIONS = {
    ".3gp": "3GPP", ".aac": "AAC", ".aif": "AIFF", ".aiff": "AIFF",
    ".amr": "AMR", ".au": "AU", ".gmid": "MIDI", ".imy": "iMelody",
    ".ma3": "SMAF/MMF", ".ma5": "SMAF/MMF", ".ma7": "SMAF/MMF",
    ".mid": "MIDI", ".midi": "MIDI", ".m4a": "M4A", ".mld": "MFi melody",
    ".mmf": "SMAF/MMF",
    ".mp3": "MP3", ".mp4": "MP4/3GPP", ".mxmf": "MXMF", ".ogg": "Ogg",
    ".ota": "OTA ringtone", ".pmd": "PMD melody", ".rmi": "MIDI/RMI", ".rng": "Ringtone",
    ".rtttl": "RTTTL ringtone", ".sf2": "SoundFont SF2", ".smaf": "SMAF/MMF", ".smf": "MIDI",
    ".spmidi": "SP-MIDI", ".wav": "WAVE",
}
GENERIC_BINARY_EXTENSIONS = {"", ".bin", ".dat", ".raw", ".res", ".rsc", ".snd", ".seq"}
NON_AUDIO_NAME_ONLY_EXTENSIONS = {
    ".bmp", ".gif", ".ico", ".jpeg", ".jpg", ".png", ".svg", ".tif", ".tiff", ".webp",
    ".html", ".htm", ".json", ".properties", ".txt", ".xml",
}
AUDIO_NAME_RE = re.compile(r"(?:audio|sound|music|midi|tone|ringtone)", re.IGNORECASE)
RESOURCE_EXT_RE = re.compile(r"\.([a-z0-9]{1,8})(?:$|[?#])", re.IGNORECASE)
MAX_CLASS_BYTES = 64 * 1024 * 1024
DETAIL_FIELDS = [
    "candidate_confidence",
    "codec_detail", "sample_rate_hz", "channels", "bits_per_sample", "bitrate_kbps",
    "midi_format", "midi_tracks", "midi_division", "audio_data_bytes", "kilox_status", "detail_status",
]

API_MARKERS = (
    ("JSR-135 MMAPI", ("javax/microedition/media/", "javax.microedition.media.")),
    ("ToneControl", ("tonecontrol",)),
    ("MIDIControl", ("midicontrol",)),
    ("VolumeControl", ("volumecontrol",)),
    ("PlayerListener", ("playerlistener",)),
    ("Record/capture control", ("recordcontrol", "capturecontrol")),
    ("VideoControl", ("videocontrol",)),
    ("Nokia Sound", ("com/nokia/mid/sound", "com.nokia.mid.sound")),
    ("Samsung AudioClip", ("com/samsung/util/audioclip", "com.samsung.util.audioclip")),
    ("MIDP AlertType (sound/vibration)", ("javax/microedition/lcdui/alerttype", "javax.microedition.lcdui.alerttype")),
    ("Java Sound", ("javax/sound/", "javax.sound.")),
)


class ClassFileError(ValueError):
    pass


def class_utf8_constants(data: bytes) -> list[str]:
    """Read only CONSTANT_Utf8 values from a class file constant pool."""
    if len(data) < 10 or data[:4] != b"\xca\xfe\xba\xbe":
        raise ClassFileError("invalid class-file header")
    count = struct.unpack_from(">H", data, 8)[0]
    pos = 10
    values: list[str] = []

    def take(size: int) -> bytes:
        nonlocal pos
        end = pos + size
        if end > len(data):
            raise ClassFileError("truncated constant pool")
        chunk = data[pos:end]
        pos = end
        return chunk

    index = 1
    while index < count:
        tag = take(1)[0]
        if tag == 1:
            size = struct.unpack(">H", take(2))[0]
            values.append(take(size).decode("utf-8", errors="replace"))
        elif tag in (3, 4):
            take(4)
        elif tag in (5, 6):
            take(8)
            index += 1
        elif tag in (7, 8, 16, 19, 20):
            take(2)
        elif tag in (9, 10, 11, 12, 17, 18):
            take(4)
        elif tag == 15:
            take(3)
        else:
            raise ClassFileError(f"unknown constant-pool tag {tag}")
        index += 1
    return values


def parse_properties(raw: bytes) -> dict[str, str]:
    """Parse manifest/JAD key-value lines, including folded manifest values."""
    text = raw.decode("utf-8", errors="replace").lstrip("\ufeff")
    lines: list[str] = []
    for line in text.splitlines():
        if line.startswith(" ") and lines:
            lines[-1] += line[1:]
        else:
            lines.append(line)
    result: dict[str, str] = {}
    for line in lines:
        if ":" not in line:
            continue
        key, value = line.split(":", 1)
        result[key.strip().casefold()] = value.strip()
    return result


def jad_index(root: Path) -> dict[tuple[str, str], list[Path]]:
    found: dict[tuple[str, str], list[Path]] = collections.defaultdict(list)
    for directory, dirs, files in os.walk(root):
        dirs.sort(key=str.casefold)
        for filename in files:
            if filename.casefold().endswith(".jad"):
                path = Path(directory, filename)
                found[(str(path.parent).casefold(), path.stem.casefold())].append(path)
    return found


def infer_midlet_class(value: str) -> tuple[str, str]:
    parts = [part.strip() for part in value.split(",")]
    return (parts[0] if parts else "", parts[-1] if len(parts) > 1 else "")


def valid_mpeg_audio_frame(head: bytes) -> bool:
    if len(head) < 4:
        return False
    header = int.from_bytes(head[:4], "big")
    version = (header >> 19) & 3
    layer = (header >> 17) & 3
    bitrate_index = (header >> 12) & 15
    sample_rate_index = (header >> 10) & 3
    return (header >> 21) == 0x7FF and version != 1 and layer != 0 \
        and bitrate_index not in (0, 15) and sample_rate_index != 3


def valid_aac_adts(head: bytes) -> bool:
    if len(head) < 7 or head[0] != 0xFF or head[1] & 0xF6 != 0xF0:
        return False
    profile = (head[2] >> 6) & 3
    rate_index = (head[2] >> 2) & 15
    frame_length = ((head[3] & 3) << 11) | (head[4] << 3) | (head[5] >> 5)
    header_length = 7 if head[1] & 1 else 9
    return profile != 3 and rate_index < 13 and frame_length >= header_length


def audio_signature(head: bytes) -> str:
    if head.startswith(b"MThd"):
        return "MIDI"
    if head.startswith(b"RIFF") and head[8:12] == b"WAVE":
        return "WAVE"
    if head.startswith(b"RIFF") and head[8:12] == b"sfbk":
        return "SoundFont SF2"
    if valid_aac_adts(head):
        return "AAC/ADTS"
    # Treat sync-like prefixes as candidates here; the bounded codec pass validates the full frame header.
    if head.startswith(b"ID3") or (len(head) > 1 and head[0] == 0xFF and head[1] & 0xE0 == 0xE0):
        return "MP3"
    if head.startswith(b"OggS"):
        return "Ogg"
    if head.startswith((b"FORM")) and head[8:12] in (b"AIFF", b"AIFC"):
        return "AIFF"
    if head.startswith(b"#!AMR"):
        return "AMR"
    if head.startswith(b"MMMD"):
        return "SMAF/MMF"
    if len(head) >= 12 and head[4:8] == b"ftyp":
        return "MP4/3GPP container"
    if len(head) > 1 and head[0] == 0xFF and head[1] & 0xF6 == 0xF0:
        return "AAC/ADTS"
    return ""


def validated_audio_signature(head: bytes) -> str:
    """Recheck weak first-pass hits before calling them actual audio."""
    detected = audio_signature(head)
    if detected == "MP3" and not head.startswith(b"ID3") and not valid_mpeg_audio_frame(head):
        return ""
    return detected


def api_matches(constants: list[str]) -> tuple[set[str], set[str], set[str]]:
    families: set[str] = set()
    features: set[str] = set()
    refs: set[str] = set()
    for value in constants:
        folded = value.casefold()
        for label, markers in API_MARKERS:
            if any(marker in folded for marker in markers):
                families.add(label)
        if "javax/microedition/media/" in folded or "javax.microedition.media." in folded:
            for feature in ("Manager", "Player", "PlayerListener", "ToneControl", "MIDIControl",
                            "VolumeControl", "PitchControl", "TempoControl", "RateControl",
                            "RecordControl", "VideoControl", "DataSource", "SourceStream"):
                if feature.casefold() in folded:
                    features.add(feature)
        if re.search(r"(?i)(?:^|[./])(?:sound|audio|music|midi)[a-z0-9_.$/]*", value):
            if len(value) <= 160:
                refs.add(value)
        match = RESOURCE_EXT_RE.search(value)
        if match and ("." + match.group(1).casefold()) in AUDIO_EXTENSIONS and len(value) <= 240:
            refs.add(value)
    return families, features, refs


def archive_worker(args: tuple[Path, Path, dict[tuple[str, str], list[Path]]]) -> dict:
    root, jar_path, jad_files = args
    relative = jar_path.relative_to(root).as_posix()
    row = {
        "archive": relative,
        "jar_bytes": jar_path.stat().st_size,
        "entries": 0,
        "class_count": 0,
        "class_scan_skipped": 0,
        "manifest": {},
        "jad_paths": [],
        "api_families": set(),
        "api_features": set(),
        "audio_refs": set(),
        "assets": [],
        "error": "",
        "member_errors": 0,
        "member_error_details": [],
    }
    try:
        with zipfile.ZipFile(jar_path) as archive:
            infos = archive.infolist()
            row["entries"] = len(infos)
            manifest = next((info for info in infos if info.filename.casefold() == "meta-inf/manifest.mf"), None)
            if manifest is not None:
                row["manifest"] = parse_properties(archive.read(manifest))

            jad_key = (str(jar_path.parent).casefold(), jar_path.stem.casefold())
            for jad_path in jad_files.get(jad_key, ()):
                row["jad_paths"].append(jad_path.relative_to(root).as_posix())
                try:
                    row["manifest"].update(parse_properties(jad_path.read_bytes()))
                except OSError as exc:
                    row["member_errors"] += 1
                    row["member_error_details"].append(f"JAD {jad_path.name}: {type(exc).__name__}: {exc}")

            for info in infos:
                if info.is_dir():
                    continue
                name = info.filename
                lowered = name.casefold()
                if lowered.endswith(".class"):
                    row["class_count"] += 1
                    if info.file_size > MAX_CLASS_BYTES:
                        row["class_scan_skipped"] += 1
                        continue
                    try:
                        constants = class_utf8_constants(archive.read(info))
                        families, features, refs = api_matches(constants)
                        row["api_families"].update(families)
                        row["api_features"].update(features)
                        row["audio_refs"].update(refs)
                    except (OSError, RuntimeError, zipfile.BadZipFile, ClassFileError, struct.error) as exc:
                        row["member_errors"] += 1
                        row["member_error_details"].append(
                            f"class {name}: {type(exc).__name__}: {exc}"
                        )
                    continue

                suffix = Path(name).suffix.casefold()
                name_hint = bool(AUDIO_NAME_RE.search(Path(name).stem))
                if suffix not in AUDIO_EXTENSIONS and suffix not in GENERIC_BINARY_EXTENSIONS and not name_hint:
                    continue
                try:
                    with archive.open(info) as stream:
                        head = stream.read(32)
                except (OSError, RuntimeError, zipfile.BadZipFile) as exc:
                    row["member_errors"] += 1
                    row["member_error_details"].append(
                        f"asset {name}: {type(exc).__name__}: {exc}"
                    )
                    continue
                signature = audio_signature(head)
                extension_format = AUDIO_EXTENSIONS.get(suffix, "")
                name_evidence = name_hint and suffix not in NON_AUDIO_NAME_ONLY_EXTENSIONS
                evidence = []
                if extension_format:
                    evidence.append("extension")
                if signature:
                    evidence.append("signature")
                if name_evidence:
                    evidence.append("name")
                if not evidence:
                    continue
                row["assets"].append({
                    "archive": relative,
                    "entry": name,
                    "format": signature or extension_format or "audio-name-only",
                    "extension_format": extension_format,
                    "signature_format": signature,
                    "evidence": "+".join(evidence),
                    "uncompressed_bytes": info.file_size,
                    "compressed_bytes": info.compress_size,
                })
    except (OSError, zipfile.BadZipFile, RuntimeError, NotImplementedError) as exc:
        row["error"] = f"{type(exc).__name__}: {exc}"
    except Exception as exc:  # Keep a single malformed archive from stopping the whole audit.
        row["error"] = f"unexpected {type(exc).__name__}: {exc}"

    props = row["manifest"]
    row["midlet_name"] = props.get("midlet-name", "")
    row["midlet_version"] = props.get("midlet-version", "")
    row["midlet_vendor"] = props.get("midlet-vendor", "")
    row["midlet_class"] = ""
    row["midlet_display_name"] = ""
    first_midlet = next((value for key, value in props.items() if key.startswith("midlet-") and key[7:].isdigit()), "")
    if first_midlet:
        row["midlet_display_name"], row["midlet_class"] = infer_midlet_class(first_midlet)
    if not row["midlet_name"]:
        row["midlet_name"] = row["midlet_display_name"]
    row["is_midlet"] = bool(row["midlet_name"] or row["midlet_class"] or row["jad_paths"])
    return row


def csv_writer(path: Path, fields: list[str]):
    handle = path.open("w", newline="", encoding="utf-8-sig")
    writer = csv.DictWriter(handle, fieldnames=fields, extrasaction="ignore")
    writer.writeheader()
    return handle, writer


def detail_read_limit(suffix: str) -> int:
    if suffix in {".aac", ".m4a", ".mp4", ".3gp"}:
        return 512 * 1024
    if suffix in {".wav", ".wave", ".aif", ".aiff", ".mp3", ".ogg"}:
        return 16 * 1024
    if suffix in {".mid", ".midi", ".smf", ".rmi"}:
        return 64
    return 512


def read_detail_header(stream, suffix: str, file_size: int) -> bytes:
    limit = detail_read_limit(suffix)
    if suffix != ".mp3":
        return stream.read(min(limit, file_size))
    first = stream.read(min(10, file_size))
    if len(first) >= 10 and first.startswith(b"ID3"):
        size_bytes = first[6:10]
        tag_size = ((size_bytes[0] & 0x7F) << 21) | ((size_bytes[1] & 0x7F) << 14) \
            | ((size_bytes[2] & 0x7F) << 7) | (size_bytes[3] & 0x7F)
        footer = 10 if first[5] & 0x10 else 0
        target = min(max(limit, 10 + tag_size + footer + 4), file_size, 4 * 1024 * 1024)
        return first + stream.read(max(0, target - len(first)))
    return first + stream.read(max(0, min(limit, file_size) - len(first)))


def parse_wave_details(data: bytes) -> dict:
    result = {"codec_detail": "WAVE codec unresolved", "detail_status": "WAVE header incomplete"}
    if len(data) < 12 or data[:4] != b"RIFF" or data[8:12] != b"WAVE":
        return result
    pos = 12
    fmt = None
    data_size = None
    while pos + 8 <= len(data):
        chunk = data[pos:pos + 4]
        size = int.from_bytes(data[pos + 4:pos + 8], "little")
        start = pos + 8
        if chunk == b"fmt " and start + 16 <= len(data):
            fmt = data[start:min(start + size, len(data))]
        elif chunk == b"data":
            data_size = size
            break
        next_pos = start + size + (size & 1)
        if next_pos <= pos or next_pos > len(data):
            break
        pos = next_pos
    if data_size is not None:
        result["audio_data_bytes"] = data_size
    if fmt is None or len(fmt) < 16:
        return result
    encoding = int.from_bytes(fmt[0:2], "little")
    channels = int.from_bytes(fmt[2:4], "little")
    rate = int.from_bytes(fmt[4:8], "little")
    bits = int.from_bytes(fmt[14:16], "little")
    if encoding == 0xFFFE and len(fmt) >= 26:
        encoding = int.from_bytes(fmt[24:26], "little")
    names = {
        1: "PCM integer", 2: "MS ADPCM", 3: "IEEE float", 6: "A-law", 7: "mu-law",
        0x11: "IMA ADPCM", 0x31: "GSM 6.10", 0x55: "MP3-in-WAVE", 0xFFFE: "WAVE extensible",
    }
    result.update({
        "codec_detail": f"WAVE {names.get(encoding, f'codec 0x{encoding:04X}')}, {bits}-bit, {rate} Hz, {channels} ch",
        "sample_rate_hz": rate,
        "channels": channels,
        "bits_per_sample": bits,
        "detail_status": "WAVE fmt header parsed" if data_size is not None else "WAVE fmt parsed; data chunk not in prefix",
        "_wave_encoding": encoding,
    })
    return result


def parse_midi_details(data: bytes) -> dict:
    result = {"codec_detail": "Standard MIDI File; header unresolved", "detail_status": "MIDI header incomplete"}
    if len(data) < 14 or data[:4] != b"MThd":
        return result
    if len(data) >= 24 and data[10:14] == b"MThd":
        data = data[10:]
    header_len = int.from_bytes(data[4:8], "big")
    if header_len < 6:
        result["detail_status"] = "Invalid SMF header length"
        return result
    midi_format = int.from_bytes(data[8:10], "big")
    tracks = int.from_bytes(data[10:12], "big")
    division = int.from_bytes(data[12:14], "big")
    if division & 0x8000:
        raw_fps = (division >> 8) & 0xFF
        fps = 256 - raw_fps
        ticks = division & 0xFF
        division_text = f"{fps} fps, {ticks} ticks/frame"
        valid_division = fps > 0 and ticks > 0
    else:
        division_text = f"{division} ticks/quarter note"
        valid_division = division > 0
    result.update({
        "codec_detail": f"SMF type {midi_format}; {tracks} tracks; {division_text}",
        "midi_format": midi_format,
        "midi_tracks": tracks,
        "midi_division": division_text,
        "detail_status": "SMF header parsed" if valid_division else "Invalid SMF time division",
        "_midi_valid_header": valid_division and tracks > 0 and midi_format in (0, 1)
            and tracks <= 128,
    })
    return result


def mp3_details(data: bytes) -> dict:
    offset = 0
    id3 = ""
    if data.startswith(b"ID3") and len(data) >= 10:
        size_bytes = data[6:10]
        tag_size = ((size_bytes[0] & 0x7F) << 21) | ((size_bytes[1] & 0x7F) << 14) \
            | ((size_bytes[2] & 0x7F) << 7) | (size_bytes[3] & 0x7F)
        offset = 10 + tag_size + (10 if data[5] & 0x10 else 0)
        id3 = f"ID3v2.{data[3]}.{data[4]} tag; "
    for at in range(offset, max(offset, len(data) - 3)):
        header = int.from_bytes(data[at:at + 4], "big")
        if (header >> 21) != 0x7FF:
            continue
        version = (header >> 19) & 3
        layer = (header >> 17) & 3
        bitrate_index = (header >> 12) & 15
        rate_index = (header >> 10) & 3
        if version == 1 or layer == 0 or bitrate_index in (0, 15) or rate_index == 3:
            continue
        version_name = {3: "MPEG-1", 2: "MPEG-2", 0: "MPEG-2.5"}[version]
        layer_num = 4 - layer
        if version == 3:
            table = {
                1: (0, 32, 64, 96, 128, 160, 192, 224, 256, 288, 320, 352, 384, 416, 448),
                2: (0, 32, 48, 56, 64, 80, 96, 112, 128, 160, 192, 224, 256, 320, 384),
                3: (0, 32, 40, 48, 56, 64, 80, 96, 112, 128, 160, 192, 224, 256, 320),
            }[layer_num]
        elif layer_num == 1:
            table = (0, 32, 48, 56, 64, 80, 96, 112, 128, 144, 160, 176, 192, 224, 256)
        else:
            table = (0, 8, 16, 24, 32, 40, 48, 56, 64, 80, 96, 112, 128, 144, 160)
        rate = (44100, 48000, 32000)[rate_index] // (1 if version == 3 else 2 if version == 2 else 4)
        mode = ("Stereo", "Joint stereo", "Dual channel", "Mono")[(header >> 6) & 3]
        bitrate = table[bitrate_index]
        return {
            "codec_detail": f"{version_name} Layer {layer_num}, {bitrate} kb/s, {rate} Hz, {mode}",
            "sample_rate_hz": rate,
            "channels": 1 if mode == "Mono" else 2,
            "bitrate_kbps": bitrate,
            "detail_status": f"{id3}MPEG audio frame parsed".strip(),
        }
    return {"codec_detail": f"MPEG audio; {id3}frame header outside probe prefix".strip(),
            "detail_status": "MP3 signature found; frame parameters unavailable"}


def parse_aiff_details(data: bytes) -> dict:
    if len(data) < 12 or data[:4] != b"FORM" or data[8:12] not in (b"AIFF", b"AIFC"):
        return {"codec_detail": "AIFF/AIFC container; COMM header unresolved", "detail_status": "AIFF header incomplete"}
    aifc = data[8:12] == b"AIFC"
    pos = 12
    while pos + 8 <= len(data):
        chunk = data[pos:pos + 4]
        size = int.from_bytes(data[pos + 4:pos + 8], "big")
        start = pos + 8
        if chunk == b"COMM" and start + min(size, 18) <= len(data) and size >= 18:
            comm = data[start:min(start + size, len(data))]
            channels = int.from_bytes(comm[0:2], "big")
            frames = int.from_bytes(comm[2:6], "big")
            bits = int.from_bytes(comm[6:8], "big")
            rate_word = int.from_bytes(comm[8:10], "big")
            exponent = rate_word & 0x7FFF
            mantissa = int.from_bytes(comm[10:18], "big")
            try:
                rate = int(mantissa * (2.0 ** (exponent - 16383 - 63))) if exponent else 0
            except OverflowError:
                rate = 0
            compression = comm[18:22].decode("ascii", errors="replace") if aifc and len(comm) >= 22 else "NONE"
            names = {"NONE": "PCM", "sowt": "little-endian PCM", "ulaw": "mu-law", "alaw": "A-law",
                     "ima4": "IMA 4:1", "MAC3": "MACE 3:1", "MAC6": "MACE 6:1"}
            codec = names.get(compression, f"compression {compression}")
            return {
                "codec_detail": f"{'AIFC' if aifc else 'AIFF'} {codec}, {bits}-bit, {rate} Hz, {channels} ch",
                "sample_rate_hz": rate,
                "channels": channels,
                "bits_per_sample": bits,
                "audio_data_bytes": frames,
                "detail_status": "AIFF COMM header parsed",
            }
        next_pos = start + size + (size & 1)
        if next_pos <= pos or next_pos > len(data):
            break
        pos = next_pos
    return {"codec_detail": f"{'AIFC' if aifc else 'AIFF'} container; COMM chunk outside probe prefix",
            "detail_status": "AIFF COMM chunk not found in prefix"}


def ogg_codec(data: bytes) -> tuple[str, int | str, int | str]:
    if len(data) < 27 or not data.startswith(b"OggS"):
        return "Ogg codec unresolved", "", ""
    segment_count = data[26]
    lacing = data[27:27 + segment_count]
    if len(lacing) != segment_count:
        return "Ogg codec unresolved", "", ""
    packet_length = 0
    for size in lacing:
        packet_length += size
        if size < 255:
            break
    packet_start = 27 + segment_count
    packet = data[packet_start:min(packet_start + packet_length, len(data))]
    if packet.startswith(b"\x01vorbis") and len(packet) >= 16:
        channels = packet[11]
        rate = int.from_bytes(packet[12:16], "little")
        return "Vorbis", rate, channels
    if packet.startswith(b"OpusHead") and len(packet) >= 10:
        channels = packet[9]
        return "Opus", "48000 (decode)", channels
    if packet.startswith(b"Speex   ") and len(packet) >= 52:
        rate = int.from_bytes(packet[36:40], "little")
        channels = int.from_bytes(packet[48:52], "little")
        return "Speex", rate, channels
    if packet.startswith(b"\x7fFLAC"):
        return "FLAC-in-Ogg", "", ""
    return "Ogg codec unresolved", "", ""


def inspect_codec(data: bytes, fmt: str, suffix: str, file_size: int) -> dict:
    result = {field: "" for field in DETAIL_FIELDS}
    result["detail_status"] = "signature only"
    codec = ""
    if data.startswith(b"FORM") and data[8:12] == b"XMID":
        codec = "XMI"
        result.update({"codec_detail": "FORM/XMID (Extended MIDI) container", "detail_status": "XMI container identified"})
        result["kilox_status"] = "Unsupported by current SMF decoder: XMI container"
    elif data.startswith(b"MThd"):
        result.update(parse_midi_details(data))
        codec = "SMF"
        valid = bool(result.get("_midi_valid_header")) and file_size <= 4_194_304
        if valid:
            result["kilox_status"] = (
                "Potentially supported: SMF type 0/1 (incl. multi-track format-0), <=128 tracks, <=4 MiB; "
                "MIDI is silent without a SoundFont"
            )
        else:
            result["kilox_status"] = "Unsupported: SMF limits/header mismatch"
    elif data.startswith(b"RIFF") and data[8:12] == b"WAVE":
        details = parse_wave_details(data)
        result.update(details)
        encoding = details.get("_wave_encoding")
        codec = details.get("codec_detail", "WAVE codec unresolved").split(",", 1)[0]
        bits = details.get("bits_per_sample")
        supported_encoding = (
            (encoding == 1 and bits in (8, 16))
            or (encoding == 0x11 and bits in (0, 4))
            or (encoding == 0x31 and details.get("channels") == 1)
            or (encoding == 0x55)
            or (encoding in (6, 7) and bits == 8)
            or (encoding == 3 and bits == 32)
        )
        compatible = supported_encoding and details.get("channels") in (1, 2) \
            and details.get("sample_rate_hz", 0) in range(1, 192_001) \
            and file_size <= 4_194_304
        result["kilox_status"] = (
            "Potentially supported: WAVE PCM/IMA-ADPCM/GSM-6.10/MP3/A-law/mu-law/float, 1-2 ch, 1-192 kHz, <=4 MiB"
            if compatible else "Unsupported or unverified: WAVE codec or bounds unsupported"
        )
    elif data.startswith(b"RIFF") and data[8:12] == b"RMID":
        result.update({"codec_detail": "RIFF/RMID MIDI wrapper", "detail_status": "MIDI wrapper identified"})
        result["kilox_status"] = "Unsupported by current SMF decoder: RIFF/RMID wrapper"
        codec = "RIFF/RMID"
    elif valid_aac_adts(data):
        profile = ("Main", "LC", "SSR", "reserved")[(data[2] >> 6) & 3]
        rate_index = (data[2] >> 2) & 15
        rates = (96000, 88200, 64000, 48000, 44100, 32000, 24000, 22050, 16000, 12000, 11025, 8000, 7350)
        rate = rates[rate_index]
        channels = ((data[2] & 1) << 2) | (data[3] >> 6)
        codec = "AAC-ADTS"
        result.update({"codec_detail": f"AAC-ADTS {profile}, {rate} Hz, {channels or 'PCE-defined'} ch",
                       "sample_rate_hz": rate, "channels": channels or "PCE-defined",
                       "detail_status": "AAC ADTS frame header parsed"})
        frame_len = ((data[3] & 0x03) << 11) | (data[4] << 3) | ((data[5] >> 5) & 0x07)
        chained = frame_len >= 7 and frame_len + 7 <= len(data) and valid_aac_adts(data[frame_len:])
        result["kilox_status"] = (
            "Potentially supported: AAC/ADTS streaming decoder, <=4 MiB"
            if chained and channels in (1, 2) and file_size <= 4_194_304
            else "Unsupported by current MMAPI decoder: AAC/ADTS"
        )
    elif data.startswith(b"ID3") or valid_mpeg_audio_frame(data):
        result.update(mp3_details(data))
        result["kilox_status"] = (
            "Potentially supported: MP3/MPEG streaming decoder, <=4 MiB"
            if file_size <= 4_194_304 else "Unsupported: MP3 exceeds 4 MiB limit"
        )
        codec = "MP3"
    elif data.startswith(b"OggS"):
        codec, rate, channels = ogg_codec(data)
        result.update({"codec_detail": f"Ogg container / {codec}", "sample_rate_hz": rate,
                       "channels": channels, "detail_status": "Ogg page probed"})
        result["kilox_status"] = "Unsupported by current MMAPI decoder: Ogg container"
    elif data.startswith(b"#!AMR-WB"):
        codec = "AMR-WB"
        result.update({"codec_detail": "AMR Wideband", "detail_status": "AMR header parsed"})
        result["kilox_status"] = "Unsupported by current MMAPI decoder: AMR-WB"
    elif data.startswith(b"#!AMR\n") or data.startswith(b"#!AMR\r\n"):
        codec = "AMR-NB"
        result.update({"codec_detail": "AMR Narrowband", "detail_status": "AMR header parsed"})
        result["kilox_status"] = (
            "Potentially supported: AMR-NB (RFC 4867), <=4 MiB"
            if file_size <= 4_194_304 else "Unsupported: AMR-NB exceeds 4 MiB limit"
        )
    elif data.startswith(b"#!AMR"):
        codec = "AMR-NB"
        result.update({"codec_detail": "AMR Narrowband (non-standard header)", "detail_status": "AMR prefix found"})
        result["kilox_status"] = "Unsupported or unverified: AMR-NB missing RFC 4867 magic"
    elif data.startswith(b"MMMD"):
        codec = "SMAF/MMF"
        result.update({"codec_detail": "SMAF/MMF container (ATR ADPCM / MTR->SMF)", "detail_status": "SMAF header parsed"})
        result["kilox_status"] = (
            "Potentially supported: SMAF/MMF (ATR Yamaha ADPCM/PCM & MTR/MMMG->SMF), <=4 MiB"
            if file_size <= 4_194_304 else "Unsupported: SMAF/MMF exceeds 4 MiB limit"
        )
    elif data.startswith(b"FORM") and data[8:12] in (b"AIFF", b"AIFC"):
        details = parse_aiff_details(data)
        result.update(details)
        codec = "AIFF/AIFC " + details["codec_detail"].split(" ", 1)[-1]
        result["kilox_status"] = "Unsupported by current MMAPI decoder: AIFF/AIFC"
    elif len(data) >= 12 and data[4:8] == b"ftyp":
        candidates = [(b"samr", "AMR-NB"), (b"sawb", "AMR-WB"), (b"mp4a", "AAC/MP4"),
                      (b".mp3", "MP3-in-MP4"), (b"enca", "Encrypted audio track")]
        codec = next((name for marker, name in candidates if marker in data), "MP4/3GPP audio codec unresolved")
        result.update({"codec_detail": f"MP4/3GPP container; {codec}", "detail_status": "container identified; codec parsed"})
        if codec == "AAC/MP4" and file_size <= 4_194_304:
            result["kilox_status"] = "Potentially supported: MP4/M4A/3GPP AAC streaming decoder, <=4 MiB"
        elif codec == "AMR-NB" and file_size <= 4_194_304:
            result["kilox_status"] = "Potentially supported: 3GPP AMR-NB (samr) track decoder, <=4 MiB"
        else:
            result["kilox_status"] = f"Unsupported by current MMAPI decoder: {codec} container"
    elif data.startswith(b"RIFF") and data[8:12] == b"sfbk":
        codec = "SoundFont SF2"
        result.update({"codec_detail": "RIFF SoundFont 2 bank", "detail_status": "SoundFont header identified"})
        result["kilox_status"] = "Host MIDI bank format; not a guest playback clip"
    elif fmt == "MIDI":
        result.update({"codec_detail": "MIDI extension; no Standard MIDI MThd header",
                       "detail_status": "MThd signature absent; likely non-SMF or proprietary resource"})
        result["kilox_status"] = "Unverified extension mismatch: no Standard MIDI header"
        codec = "MIDI extension mismatch"
    elif fmt == "WAVE":
        result.update({"codec_detail": "WAVE extension; RIFF/WAVE signature absent",
                       "detail_status": "WAVE extension only; RIFF/WAVE header absent"})
        result["kilox_status"] = "Unverified extension mismatch: RIFF/WAVE header absent"
        codec = "WAVE extension mismatch"
    elif fmt == "OTA ringtone":
        codec = fmt
        result.update({"codec_detail": "Nokia Smart Messaging OTA ringtone", "detail_status": "Declared OTA ringtone extension"})
        result["kilox_status"] = (
            "Potentially supported via Nokia Sound FORMAT_TONE: OTA ringtone, <=4 MiB"
            if file_size <= 4_194_304 else "Unsupported: OTA ringtone exceeds 4 MiB limit"
        )
    elif fmt == "iMelody":
        codec = fmt
        trimmed = data.lstrip()
        if trimmed[:13].upper() == b"BEGIN:IMELODY":
            result.update({"codec_detail": "IrDA/EMS iMelody text ringtone", "detail_status": "iMelody header parsed"})
            result["kilox_status"] = (
                "Potentially supported: iMelody text ringtone decoder, <=4 MiB"
                if file_size <= 4_194_304 else "Unsupported: iMelody exceeds 4 MiB limit"
            )
        else:
            result.update({"codec_detail": "iMelody extension; BEGIN:IMELODY header absent", "detail_status": "Declared iMelody extension; header absent"})
            result["kilox_status"] = "Unverified extension mismatch: BEGIN:IMELODY header absent"
    elif fmt in {"Ringtone", "RTTTL ringtone", "MFi melody", "PMD melody", "MXMF", "SMAF/MMF"}:
        codec = fmt
        result.update({"codec_detail": f"{fmt} payload; header subtype unresolved", "detail_status": f"Declared {fmt} extension; subtype not parsed"})
        result["kilox_status"] = f"Unsupported by current MMAPI decoder: {fmt}"
    elif fmt == "MP3":
        codec = "MP3"
        result.update({"codec_detail": "MP3 extension; no valid ID3 or MPEG frame header",
                       "detail_status": "MP3 extension only; frame signature not found"})
        result["kilox_status"] = "Unverified extension mismatch: MP3 frame header absent"
    elif fmt == "AAC":
        codec = "AAC"
        result.update({"codec_detail": "AAC extension; ADTS/MP4 framing unresolved",
                       "detail_status": "AAC extension only; recognizable frame/container header absent"})
        result["kilox_status"] = "Unverified extension mismatch: AAC framing unresolved"
    elif fmt == "AIFF":
        codec = "AIFF/AIFC"
        result["codec_detail"] = "AIFF/AIFC signature not found"
        result["kilox_status"] = "Unsupported or unverified: AIFF/AIFC"
    else:
        result["codec_detail"] = "Unknown payload / codec not identified"
        result["detail_status"] = "No recognized codec signature in probe prefix"
        result["kilox_status"] = "Unknown: manual identification needed"
        codec = fmt or "Unknown"
    result.pop("_wave_encoding", None)
    result.pop("_midi_valid_header", None)
    result["_codec_family"] = codec
    return result


def enrich_archive(task: tuple[Path, str, list[dict]]) -> tuple[str, list[dict], str]:
    root, relative, records = task
    archive_path = root / Path(relative)
    enriched = []
    try:
        with zipfile.ZipFile(archive_path) as archive:
            for record in records:
                asset_record = dict(record)
                suffix = Path(record["entry"]).suffix.casefold()
                try:
                    info = archive.getinfo(record["entry"])
                    with archive.open(info) as stream:
                        header = read_detail_header(stream, suffix, info.file_size)
                    fmt = record.get("signature_format") or record.get("extension_format") or record.get("format", "")
                    recheck_mpeg_candidate = record.get("evidence", "").startswith("signature-mismatch") \
                        or (record.get("signature_format") == "MP3" and not record.get("extension_format"))
                    if recheck_mpeg_candidate:
                        detected = validated_audio_signature(header[:32])
                        if detected:
                            asset_record["format"] = detected
                            asset_record["signature_format"] = detected
                            evidence_parts = [part for part in record.get("evidence", "").split("+")
                                             if part not in {"signature-mismatch", "signature"}]
                            evidence_parts.append("signature")
                            asset_record["evidence"] = "+".join(dict.fromkeys(evidence_parts))
                            fmt = detected
                        else:
                            asset_record["signature_format"] = ""
                            asset_record["format"] = "Unverified candidate"
                            asset_record["evidence"] = "signature-mismatch" + (
                                "+name" if "name" in record.get("evidence", "") else ""
                            )
                            fmt = ""
                    details = inspect_codec(header, fmt, suffix, info.file_size)
                    if asset_record.get("evidence", "").startswith("signature-mismatch"):
                        details["_codec_family"] = "Unverified candidate"
                        details["codec_detail"] = "Initial MPEG sync was invalid; payload unidentified"
                        details["detail_status"] = "Initial MP3 signature did not contain a valid MPEG frame"
                        details["kilox_status"] = "Unknown: initial signature was a false positive"
                    evidence = asset_record.get("evidence", "")
                    if evidence.startswith("signature-mismatch"):
                        details["candidate_confidence"] = "low; signature mismatch"
                    elif details.get("detail_status", "").startswith((
                        "MThd signature absent", "MP3 extension only", "WAVE extension only",
                    )):
                        details["candidate_confidence"] = "extension-mismatch"
                    elif "signature" in evidence:
                        details["candidate_confidence"] = "signature-confirmed"
                    elif "extension" in evidence:
                        details["candidate_confidence"] = "extension-only"
                    elif evidence == "name":
                        details["candidate_confidence"] = "name-only; review"
                    else:
                        details["candidate_confidence"] = "low; evidence unresolved"
                    enriched.append(asset_record | details)
                except (KeyError, OSError, RuntimeError, zipfile.BadZipFile) as exc:
                    enriched.append({field: "" for field in DETAIL_FIELDS} | {
                        "codec_detail": "Probe failed", "kilox_status": "Unknown: manual identification needed",
                        "detail_status": f"{type(exc).__name__}: {exc}", "_codec_family": "Probe error",
                    })
    except (OSError, zipfile.BadZipFile, RuntimeError) as exc:
        enriched = [{field: "" for field in DETAIL_FIELDS} | {
            "codec_detail": "Archive could not be reopened", "kilox_status": "Unknown: manual identification needed",
            "detail_status": f"{type(exc).__name__}: {exc}", "_codec_family": "Probe error",
        } for _ in records]
        return relative, enriched, f"{type(exc).__name__}: {exc}"
    return relative, enriched, ""


def enrich_audio_assets(root: Path, asset_csv_path: Path, workers: int, quiet: bool) -> dict:
    with asset_csv_path.open("r", newline="", encoding="utf-8-sig") as source:
        reader = csv.DictReader(source)
        original_fields = list(reader.fieldnames or [])
        by_archive: dict[str, list[dict]] = collections.defaultdict(list)
        for record in reader:
            by_archive[record["archive"]].append(record)
    groups = sorted(by_archive.items(), key=lambda item: item[0].casefold())
    output_rows: list[dict] = []
    codecs = collections.Counter()
    support = collections.Counter()
    confidence = collections.Counter()
    asset_formats = collections.Counter()
    extension_formats = collections.Counter()
    signature_formats = collections.Counter()
    assets_by_archive: dict[str, list[dict]] = collections.defaultdict(list)
    confirmed_asset_archives = set()
    errors = []
    jobs = ((root, relative, records) for relative, records in groups)
    started = time.perf_counter()
    with concurrent.futures.ThreadPoolExecutor(max_workers=workers) as executor:
        futures = [executor.submit(enrich_archive, job) for job in jobs]
        for done, future in enumerate(concurrent.futures.as_completed(futures), 1):
            relative, detail_rows, error = future.result()
            if error:
                errors.append({"archive": relative, "error": error})
            records = by_archive[relative]
            for record, detail in zip(records, detail_rows):
                output_record = record | {key: value for key, value in detail.items() if not key.startswith("_")}
                output_rows.append(output_record)
                assets_by_archive[relative].append(output_record)
                if detail.get("candidate_confidence") in ("signature-confirmed", "extension-only"):
                    confirmed_asset_archives.add(relative)
                codecs[detail.get("_codec_family", "Unknown")] += 1
                support[detail.get("kilox_status", "Unknown")] += 1
                confidence[detail.get("candidate_confidence", "unresolved")] += 1
                asset_formats[output_record.get("format", "Unknown")] += 1
                if output_record.get("extension_format"):
                    extension_formats[output_record["extension_format"]] += 1
                if output_record.get("signature_format"):
                    signature_formats[output_record["signature_format"]] += 1
                status = detail.get("detail_status", "")
                if status.startswith(("Probe failed", "KeyError", "OSError", "RuntimeError", "BadZipFile")):
                    errors.append({"archive": relative, "error": f"{record['entry']}: {status}"})
            if not quiet and (done % 1000 == 0 or done == len(groups)):
                print(f"Detailed headers in {done:,}/{len(groups):,} audio-bearing JARs", file=sys.stderr)

    enriched_fields = original_fields + [field for field in DETAIL_FIELDS if field not in original_fields]
    temporary = asset_csv_path.with_suffix(".csv.tmp")
    with temporary.open("w", newline="", encoding="utf-8-sig") as handle:
        writer = csv.DictWriter(handle, fieldnames=enriched_fields, extrasaction="ignore")
        writer.writeheader()
        writer.writerows(output_rows)
    temporary.replace(asset_csv_path)
    midlets_path = asset_csv_path.parent / "midlets.csv"
    api_archives = set()
    if midlets_path.is_file():
        with midlets_path.open("r", newline="", encoding="utf-8-sig") as source:
            reader = csv.DictReader(source)
            midlet_fields = list(reader.fieldnames or [])
            midlet_rows = list(reader)
        midlets_temp = midlets_path.with_suffix(".csv.tmp")
        with midlets_temp.open("w", newline="", encoding="utf-8-sig") as handle:
            writer = csv.DictWriter(handle, fieldnames=midlet_fields, extrasaction="ignore")
            writer.writeheader()
            for row in midlet_rows:
                assets = assets_by_archive.get(row["archive"], [])
                if row.get("audio_api_families") or row.get("audio_api_features") or row.get("audio_api_refs"):
                    api_archives.add(row["archive"])
                row["audio_asset_count"] = len(assets)
                row["audio_formats"] = "; ".join(sorted({item.get("format", "") for item in assets if item.get("format")}))
                writer.writerow(row)
        midlets_temp.replace(midlets_path)
    error_path = asset_csv_path.parent / "codec_errors.csv"
    with error_path.open("w", newline="", encoding="utf-8-sig") as handle:
        writer = csv.DictWriter(handle, fieldnames=["archive", "error"])
        writer.writeheader()
        writer.writerows(errors)
    return {
        "candidate_assets_detailed": len(output_rows),
        "archives_with_assets": len(assets_by_archive),
        "archives_with_confirmed_assets": len(confirmed_asset_archives),
        "archives_with_audio_evidence": len(confirmed_asset_archives | api_archives),
        "asset_formats": dict(asset_formats.most_common()),
        "asset_extensions": dict(extension_formats.most_common()),
        "asset_signatures": dict(signature_formats.most_common()),
        "codec_families": dict(codecs.most_common()),
        "kilox_status": dict(support.most_common()),
        "candidate_confidence": dict(confidence.most_common()),
        "probe_errors": len(errors),
        "elapsed_seconds": round(time.perf_counter() - started, 2),
    }


def main() -> int:
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("root", nargs="?", type=Path, default=Path(r"D:\Personal\J2ME Samples"),
                        help="directory containing MIDlet JAR/JAD samples")
    parser.add_argument("--out", type=Path, help="output directory (default: ROOT/_audio_audit)")
    parser.add_argument("--workers", type=int, default=min(8, max(1, os.cpu_count() or 4)),
                        help="parallel archive readers (default: up to 8)")
    parser.add_argument("--quiet", action="store_true", help="suppress progress updates")
    parser.add_argument("--details-only", action="store_true",
                        help="enrich an existing _audio_audit report without rescanning class files")
    options = parser.parse_args()
    root = options.root.resolve()
    output = (options.out or root / "_audio_audit").resolve()
    if not root.is_dir():
        parser.error(f"sample directory does not exist: {root}")
    if options.workers < 1 or options.workers > 64:
        parser.error("--workers must be between 1 and 64")

    output.mkdir(parents=True, exist_ok=True)
    if options.details_only:
        summary_path = output / "summary.json"
        asset_path = output / "audio_assets.csv"
        if not summary_path.is_file() or not asset_path.is_file():
            parser.error(f"no existing audio audit found in {output}")
        detail_result = enrich_audio_assets(root, asset_path, options.workers, options.quiet)
        summary = json.loads(summary_path.read_text(encoding="utf-8"))
        summary["codec_details"] = detail_result
        summary["asset_formats"] = detail_result["asset_formats"]
        summary["asset_extensions"] = detail_result["asset_extensions"]
        summary["asset_signatures"] = detail_result["asset_signatures"]
        summary["archives_with_audio_evidence"] = detail_result["archives_with_audio_evidence"]
        summary["counts"]["archives_with_assets"] = detail_result["archives_with_assets"]
        summary["counts"]["archives_with_confirmed_assets"] = detail_result["archives_with_confirmed_assets"]
        summary["archive_scan_seconds"] = summary.get("archive_scan_seconds", summary["elapsed_seconds"])
        summary["elapsed_seconds"] = round(
            summary["archive_scan_seconds"] + detail_result["elapsed_seconds"], 2
        )
        summary["generated_at_local"] = time.strftime("%Y-%m-%d %H:%M:%S %z")
        summary_path.write_text(json.dumps(summary, indent=2, ensure_ascii=False) + "\n", encoding="utf-8")
        write_summary_markdown(output / "README.md", summary)
        print(f"Detailed {detail_result['candidate_assets_detailed']:,} audio asset candidates; "
              f"{detail_result['probe_errors']:,} probe issues in {detail_result['elapsed_seconds']:.1f}s")
        print(f"Reports: {output}")
        return 0

    jars = sorted((path for path in root.rglob("*") if path.is_file() and path.suffix.casefold() == ".jar"),
                  key=lambda path: path.as_posix().casefold())
    jads = jad_index(root)
    total = len(jars)
    started = time.perf_counter()

    midlet_fields = ["archive", "midlet_name", "midlet_display_name", "midlet_class", "midlet_version",
                     "midlet_vendor", "is_midlet", "jar_bytes", "entries", "class_count",
                     "class_scan_skipped", "audio_asset_count", "audio_formats", "audio_api_families",
                     "audio_api_features", "audio_api_refs", "jad_files", "scan_errors"]
    asset_fields = ["archive", "entry", "format", "extension_format", "signature_format", "evidence",
                    "uncompressed_bytes", "compressed_bytes"]
    error_fields = ["archive", "error", "member_errors", "class_scan_skipped", "details"]
    midlet_handle, midlet_csv = csv_writer(output / "midlets.csv", midlet_fields)
    asset_handle, asset_csv = csv_writer(output / "audio_assets.csv", asset_fields)
    error_handle, error_csv = csv_writer(output / "errors.csv", error_fields)

    totals = collections.Counter()
    formats = collections.Counter()
    api_families = collections.Counter()
    api_features = collections.Counter()
    extension_formats = collections.Counter()
    signature_formats = collections.Counter()
    audio_apps = 0
    try:
        tasks = ((root, path, jads) for path in jars)
        with concurrent.futures.ThreadPoolExecutor(max_workers=options.workers) as executor:
            futures = [executor.submit(archive_worker, task) for task in tasks]
            for completed, future in enumerate(concurrent.futures.as_completed(futures), 1):
                try:
                    row = future.result()
                except Exception as exc:
                    row = {"archive": "<worker>", "error": f"{type(exc).__name__}: {exc}",
                           "member_errors": 0, "member_error_details": [], "class_scan_skipped": 0, "assets": [],
                           "api_families": set(), "api_features": set(), "audio_refs": set(),
                           "entries": 0, "class_count": 0, "jar_bytes": 0, "is_midlet": False,
                           "midlet_name": "", "midlet_display_name": "", "midlet_class": "",
                           "midlet_version": "", "midlet_vendor": "", "jad_paths": []}
                assets = row["assets"]
                fam = sorted(row["api_families"])
                feat = sorted(row["api_features"])
                refs = sorted(row["audio_refs"])
                row_out = dict(row)
                row_out.update({
                    "audio_asset_count": len(assets),
                    "audio_formats": "; ".join(sorted({asset["format"] for asset in assets})),
                    "audio_api_families": "; ".join(fam),
                    "audio_api_features": "; ".join(feat),
                    "audio_api_refs": "; ".join(refs),
                    "jad_files": "; ".join(row["jad_paths"]),
                    "scan_errors": row["member_errors"],
                })
                midlet_csv.writerow(row_out)
                for asset in assets:
                    asset_csv.writerow(asset)
                    formats[asset["format"]] += 1
                    if asset["extension_format"]:
                        extension_formats[asset["extension_format"]] += 1
                    if asset["signature_format"]:
                        signature_formats[asset["signature_format"]] += 1
                for family in fam:
                    api_families[family] += 1
                for feature in feat:
                    api_features[feature] += 1
                totals["archives"] += 1
                totals["midlets"] += int(row["is_midlet"])
                totals["archives_with_assets"] += bool(assets)
                totals["archives_with_api_refs"] += bool(fam or feat or refs)
                totals["archive_errors"] += bool(row["error"])
                totals["member_errors"] += row["member_errors"]
                totals["class_scan_skipped"] += row["class_scan_skipped"]
                totals["classes"] += row["class_count"]
                totals["entries"] += row["entries"]
                if assets or fam or feat or refs:
                    audio_apps += 1
                if row["error"] or row["member_errors"] or row["class_scan_skipped"]:
                    error_csv.writerow({"archive": row["archive"], "error": row["error"],
                                        "member_errors": row["member_errors"],
                                        "class_scan_skipped": row["class_scan_skipped"],
                                        "details": " | ".join(row["member_error_details"])})
                if not options.quiet and (completed % 1000 == 0 or completed == total):
                    elapsed = time.perf_counter() - started
                    print(f"Scanned {completed:,}/{total:,} JARs in {elapsed:.1f}s", file=sys.stderr)
    finally:
        midlet_handle.close()
        asset_handle.close()
        error_handle.close()

    archive_scan_elapsed = time.perf_counter() - started
    codec_details = enrich_audio_assets(root, output / "audio_assets.csv", options.workers, options.quiet)
    elapsed = time.perf_counter() - started
    formats = collections.Counter(codec_details["asset_formats"])
    extension_formats = collections.Counter(codec_details["asset_extensions"])
    signature_formats = collections.Counter(codec_details["asset_signatures"])
    totals["archives_with_assets"] = codec_details["archives_with_assets"]
    totals["archives_with_confirmed_assets"] = codec_details["archives_with_confirmed_assets"]
    audio_apps = codec_details["archives_with_audio_evidence"]
    summary = {
        "root": str(root),
        "generated_at_local": time.strftime("%Y-%m-%d %H:%M:%S %z"),
        "elapsed_seconds": round(elapsed, 2),
        "workers": options.workers,
        "archive_scan_seconds": round(archive_scan_elapsed, 2),
        "counts": {key: int(value) for key, value in totals.items()},
        "archives_with_audio_evidence": audio_apps,
        "asset_formats": dict(formats.most_common()),
        "asset_extensions": dict(extension_formats.most_common()),
        "asset_signatures": dict(signature_formats.most_common()),
        "api_families": dict(api_families.most_common()),
        "api_features": dict(api_features.most_common()),
        "codec_details": codec_details,
        "interpretation": {
            "api_detection": "class-file constant-pool references; indicates use/reference, not successful runtime playback",
            "asset_detection": "audio extension, recognized file signature, or audio-related filename",
            "content_probe": "class files are parsed; likely audio candidates get a bounded header probe for codec/container metadata",
        },
    }
    (output / "summary.json").write_text(json.dumps(summary, indent=2, ensure_ascii=False) + "\n", encoding="utf-8")
    write_summary_markdown(output / "README.md", summary)
    print(f"Audit complete: {totals['archives']:,} JARs, {audio_apps:,} with audio evidence; {elapsed:.1f}s")
    print(f"Reports: {output}")
    return 0


def write_summary_markdown(path: Path, summary: dict) -> None:
    counts = summary["counts"]

    def table(title: str, values: dict[str, int]) -> list[str]:
        lines = [f"\n### {title}\n", "| Item | Jumlah |", "| --- | ---: |"]
        lines.extend(f"| {name} | {count} |" for name, count in values.items())
        if not values:
            lines.append("| Tidak ditemukan | 0 |")
        return lines

    lines = [
        "# Audit Audio MIDlet",
        "",
        f"- Folder sampel: `{summary['root']}`",
        f"- Dibuat: {summary['generated_at_local']}",
        f"- Pindai arsip/API: {summary.get('archive_scan_seconds', summary['elapsed_seconds'])} detik; inspeksi header codec: {summary.get('codec_details', {}).get('elapsed_seconds', 0)} detik; {summary['workers']} worker",
        "",
        "## Cakupan",
        "",
        f"- Arsip JAR dipindai: {counts.get('archives', 0):,}",
        f"- Arsip dikenali sebagai MIDlet dari manifest/JAD: {counts.get('midlets', 0):,}",
        f"- Arsip dengan kandidat aset audio: {counts.get('archives_with_assets', 0):,}",
        f"- Arsip dengan aset terkonfirmasi melalui header/ekstensi: {counts.get('archives_with_confirmed_assets', 0):,}",
        f"- Arsip dengan rujukan API audio atau aset terkonfirmasi: {summary['archives_with_audio_evidence']:,}",
        f"- File class diperiksa: {counts.get('classes', 0):,}",
        f"- Entri ZIP diindeks: {counts.get('entries', 0):,}",
        f"- Arsip gagal: {counts.get('archive_errors', 0):,}; masalah pemindaian entri: {counts.get('member_errors', 0):,}",
        f"- File class terlalu besar yang dilewati: {counts.get('class_scan_skipped', 0):,}",
        "",
        "## Isi laporan",
        "",
        "- `midlets.csv`: satu baris per JAR, berisi metadata MIDlet, API audio, dan jumlah aset.",
        "- `audio_assets.csv`: satu baris per kandidat audio. `evidence` menunjukkan kecocokan dari ekstensi, signature, atau nama file.",
        "- `codec_errors.csv`: aset yang arsip/entri ZIP-nya gagal dibuka kembali untuk inspeksi codec.",
        "- `errors.csv`: arsip tidak terbaca, entri class rusak, atau class terlalu besar yang dilewati.",
        "- `codec_detail`, sample rate, channel, bit depth/bitrate, tipe/jumlah track/divisi MIDI, dan `kilox_status` merinci setiap kandidat dan kecocokannya dengan decoder saat ini.",
        "- Rujukan API berasal dari constant pool file class. Rujukan menunjukkan aplikasi memuat nama API, bukan bukti bahwa suara berhasil diputar.",
        "- Gambar/dokumen yang hanya memiliki nama seperti audio dikecualikan. Kandidat yang hanya cocok lewat nama atau signature lemah perlu ditinjau manual; payload tersembunyi dengan ekstensi tak lazim mungkin terlewat.",
        "",
        "## Menjalankan ulang",
        "",
        "Dari root repo: `python tools/audit_midlet_audio.py \"D:\\Personal\\J2ME Samples\" --workers 8`. Laporan ditulis ke folder `_audio_audit` di direktori sampel.",
    ]
    lines.extend(table("Kandidat format aset", summary["asset_formats"]))
    codec_data = summary.get("codec_details", {})
    lines.extend(table("Tingkat keyakinan kandidat", codec_data.get("candidate_confidence", {})))
    lines.extend(table("Codec dan format yang dikenali dari header", codec_data.get("codec_families", {})))
    lines.extend(table("Kecocokan dengan decoder Kilox saat ini", codec_data.get("kilox_status", {})))
    lines.extend(table("Keluarga API audio (jumlah arsip)", summary["api_families"]))
    lines.extend(table("Kontrol/class JSR-135 yang dirujuk (jumlah arsip)", summary["api_features"]))
    lines.extend([
        "",
        "## Dukungan format Kilox",
        "",
        "Pemutar guest saat ini membaca WAVE berbatas (PCM 8/16-bit, IMA ADPCM 4-bit, A-law, mu-law, IEEE float 32-bit; 1–2 channel; 1–192 kHz), Standard MIDI File tipe 0/1 (termasuk format-0 multi-track, maksimal 128 track), AMR-NB (RFC 4867), streaming MP3/MPEG, Nokia OTA ringtone (`com.nokia.mid.sound.Sound`), sekuens nada JSR-135 (`ToneControl` / `device://tone`), sintesis MIDI real-time (`MIDIControl` / `device://midi`), kontrol `VolumeControl`/`RateControl`/`TempoControl`/`PitchControl`, `DataSource`, serta `AlertType.playSound`, masing-masing dibatasi hingga 4 MiB per aset. Pemutaran MIDI desktop memerlukan SoundFont SF2. AMR-WB, AAC, Ogg, SMAF/MMF, AIFF, WAVE GSM 6.10, iMelody, PMD, dan RIFF/RMID bertanda unsupported pada jalur ini. Hasil pemeriksaan header bersifat indikatif; runtime tetap memvalidasi seluruh stream.",
        "",
    ])
    path.write_text("\n".join(lines), encoding="utf-8")


if __name__ == "__main__":
    raise SystemExit(main())
