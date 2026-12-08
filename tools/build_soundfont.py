#!/usr/bin/env python3
# SPDX-License-Identifier: GPL-3.0-only
"""
Deterministically builds the compact lossless built-in SoundBank (`bank.bin`)
from the pinned AOSP `platform/external/sonivox` `wt_22khz.c.gz` (Apache-2.0).

Usage:
    python tools/build_soundfont.py           # Generate/overwrite bank.bin
    python tools/build_soundfont.py --check   # Verify bank.bin is byte-exact
"""

import argparse
import gzip
import hashlib
import math
import re
import struct
import sys
import zlib
from pathlib import Path

REPO_ROOT = Path(__file__).resolve().parent.parent
ASSET_DIR = REPO_ROOT / "assets" / "soundfonts" / "aosp-sonivox-eas-22k"
INPUT_GZ = ASSET_DIR / "wt_22khz.c.gz"
OUTPUT_BIN = ASSET_DIR / "bank.bin"

PINNED_GZ_SHA256 = "b0b77968c71296cb09045e278b84ceadc16172797d2854dcf894cf4ea52dd3ff"
PINNED_RAW_SHA256 = "fe00bca38ec54ffc9f00d97372496d39d2bd63f92903c60dda94bd0302c3f2ee"
MAX_INPUT_GZ_BYTES = 1 * 1024 * 1024
MAX_DECODED_BYTES = 4 * 1024 * 1024

KXSF_MAGIC = b"KXSF"
KXSF_VERSION = 1

SAMPLE_RATE = 22050
FRAME_SAMPLES = 128
FRAME_DT = FRAME_SAMPLES / SAMPLE_RATE
SF2_PAD_SAMPLES = 46
NOISE_SAMPLES = 22050

# SF2 2.01 generator IDs
GEN_MOD_LFO_TO_PITCH = 5
GEN_MOD_ENV_TO_PITCH = 7
GEN_INITIAL_FILTER_FC = 8
GEN_INITIAL_FILTER_Q = 9
GEN_MOD_ENV_TO_FILTER_FC = 11
GEN_MOD_LFO_TO_VOLUME = 13
GEN_PAN = 17
GEN_DELAY_MOD_LFO = 21
GEN_FREQ_MOD_LFO = 22
GEN_DELAY_VIB_LFO = 23
GEN_FREQ_VIB_LFO = 24
GEN_ATTACK_MOD_ENV = 26
GEN_DECAY_MOD_ENV = 28
GEN_SUSTAIN_MOD_ENV = 29
GEN_RELEASE_MOD_ENV = 30
GEN_ATTACK_VOL_ENV = 34
GEN_DECAY_VOL_ENV = 36
GEN_SUSTAIN_VOL_ENV = 37
GEN_RELEASE_VOL_ENV = 38
GEN_INSTRUMENT = 41
GEN_KEY_RANGE = 43
GEN_INITIAL_ATTENUATION = 48
GEN_COARSE_TUNE = 51
GEN_FINE_TUNE = 52
GEN_SAMPLE_ID = 53
GEN_SAMPLE_MODES = 54
GEN_EXCLUSIVE_CLASS = 57
GEN_OVERRIDING_ROOT_KEY = 58

REGION_FLAG_IS_LOOPED = 0x01
REGION_FLAG_USE_WAVE_GENERATOR = 0x02
REGION_FLAG_LAST_REGION = 0x8000

GM_NAMES = [
    "Acoustic Grand", "Bright Acoustic", "Electric Grand", "Honky-Tonk",
    "Electric Piano 1", "Electric Piano 2", "Harpsichord", "Clavinet",
    "Celesta", "Glockenspiel", "Music Box", "Vibraphone",
    "Marimba", "Xylophone", "Tubular Bells", "Dulcimer",
    "Drawbar Organ", "Percussive Organ", "Rock Organ", "Church Organ",
    "Reed Organ", "Accordion", "Harmonica", "Tango Accordion",
    "Nylon Guitar", "Steel Guitar", "Jazz Guitar", "Clean Guitar",
    "Muted Guitar", "Overdriven Guitar", "Distortion Guitar", "Guitar Harmonics",
    "Acoustic Bass", "Finger Bass", "Pick Bass", "Fretless Bass",
    "Slap Bass 1", "Slap Bass 2", "Synth Bass 1", "Synth Bass 2",
    "Violin", "Viola", "Cello", "Contrabass",
    "Tremolo Strings", "Pizzicato Strings", "Orchestral Harp", "Timpani",
    "String Ensemble 1", "String Ensemble 2", "Synth Strings 1", "Synth Strings 2",
    "Choir Aahs", "Voice Oohs", "Synth Voice", "Orchestra Hit",
    "Trumpet", "Trombone", "Tuba", "Muted Trumpet",
    "French Horn", "Brass Section", "Synth Brass 1", "Synth Brass 2",
    "Soprano Sax", "Alto Sax", "Tenor Sax", "Baritone Sax",
    "Oboe", "English Horn", "Bassoon", "Clarinet",
    "Piccolo", "Flute", "Recorder", "Pan Flute",
    "Blown Bottle", "Shakuhachi", "Whistle", "Ocarina",
    "Lead 1 Square", "Lead 2 Sawtooth", "Lead 3 Calliope", "Lead 4 Chiff",
    "Lead 5 Charang", "Lead 6 Voice", "Lead 7 Fifths", "Lead 8 Bass+Lead",
    "Pad 1 New Age", "Pad 2 Warm", "Pad 3 Polysynth", "Pad 4 Choir",
    "Pad 5 Bowed", "Pad 6 Metallic", "Pad 7 Halo", "Pad 8 Sweep",
    "FX 1 Rain", "FX 2 Soundtrack", "FX 3 Crystal", "FX 4 Atmosphere",
    "FX 5 Brightness", "FX 6 Goblins", "FX 7 Echoes", "FX 8 Sci-Fi",
    "Sitar", "Banjo", "Shamisen", "Koto",
    "Kalimba", "Bagpipe", "Fiddle", "Shanai",
    "Tinkle Bell", "Agogo", "Steel Drums", "Woodblock",
    "Taiko Drum", "Melodic Tom", "Synth Drum", "Reverse Cymbal",
    "Guitar Fret Noise", "Breath Noise", "Seashore", "Bird Tweet",
    "Telephone Ring", "Helicopter", "Applause", "Gunshot",
]


def clamp(v: int, lo: int, hi: int) -> int:
    return max(lo, min(hi, v))


def sec_to_timecents(sec: float) -> int:
    if sec <= 0.001:
        return -12000
    return clamp(round(1200.0 * math.log2(sec)), -12000, 8000)


def hz_to_abs_cents(hz: float) -> int:
    return clamp(round(1200.0 * math.log2(max(0.01, hz) / 8.175798915643707)), -16000, 13500)


def load_verified_source() -> str:
    gz_bytes = INPUT_GZ.read_bytes()
    if len(gz_bytes) > MAX_INPUT_GZ_BYTES:
        raise ValueError(f"{INPUT_GZ} exceeds bounded input budget")
    gz_hash = hashlib.sha256(gz_bytes).hexdigest()
    if gz_hash != PINNED_GZ_SHA256:
        raise ValueError(f"compressed SHA-256 mismatch: {gz_hash} != {PINNED_GZ_SHA256}")
    raw_bytes = gzip.decompress(gz_bytes)
    if len(raw_bytes) > MAX_DECODED_BYTES:
        raise ValueError("decoded wt_22khz.c exceeds bounded budget")
    raw_hash = hashlib.sha256(raw_bytes).hexdigest()
    if raw_hash != PINNED_RAW_SHA256:
        raise ValueError(f"decoded SHA-256 mismatch: {raw_hash} != {PINNED_RAW_SHA256}")
    return raw_bytes.decode("latin1")


def parse_wt22khz(text: str):
    m_16 = re.search(r"#else\s*//_16_BIT_SAMPLES(.*?)#endif", text, flags=re.S)
    if not m_16:
        raise ValueError("missing #else //_16_BIT_SAMPLES section")
    sec16 = m_16.group(1)

    nc_all = re.sub(r"/\*.*?\*/", "", text, flags=re.S)
    nc_all = re.sub(r"//.*", "", nc_all)
    nc_16 = re.sub(r"/\*.*?\*/", "", sec16, flags=re.S)
    nc_16 = re.sub(r"//.*", "", nc_16)

    m_art = re.search(r"const S_ARTICULATION eas_articulations\[\]\s*=\s*\{(.*?)\};", nc_all, re.S)
    art_rows = re.findall(
        r"\{\s*\{\s*(-?\d+),\s*(-?\d+),\s*(-?\d+),\s*(-?\d+)\s*\},\s*"
        r"\{\s*(-?\d+),\s*(-?\d+),\s*(-?\d+),\s*(-?\d+)\s*\},\s*"
        r"(-?\d+),\s*(-?\d+),\s*(-?\d+),\s*(-?\d+),\s*(-?\d+),\s*"
        r"(-?\d+),\s*(-?\d+),\s*(-?\d+),\s*(-?\d+)\s*\}",
        m_art.group(1),
    )
    articulations = [tuple(int(x) for x in r) for r in art_rows]

    m_reg = re.search(r"const S_WT_REGION eas_regions\[\]\s*=\s*\{(.*?)\};", nc_all, re.S)
    reg_rows = re.findall(
        r"\{\s*\{\s*(\d+),\s*(\d+),\s*(\d+)\s*\},\s*(-?\d+),\s*(-?\d+),\s*"
        r"(\d+),\s*(\d+),\s*(\d+),\s*(\d+)\s*\}",
        m_reg.group(1),
    )
    regions = [tuple(int(x) for x in r) for r in reg_rows]

    m_prog = re.search(r"const S_PROGRAM eas_programs\[\]\s*=\s*\{(.*?)\};", nc_all, re.S)
    programs = [(int(loc), int(idx)) for loc, idx in re.findall(r"\{\s*(\d+),\s*(\d+)\s*\}", m_prog.group(1))]

    m_bank = re.search(r"const S_BANK eas_banks\[\]\s*=\s*\{(.*?)\};", nc_all, re.S)
    bank_nums = [int(x, 0) for x in re.findall(r"0x[0-9a-fA-F]+|-?\d+", m_bank.group(1))]
    bank_presets = bank_nums[1:129]
    if len(bank_presets) != 128:
        raise ValueError(f"expected 128 GM presets, got {len(bank_presets)}")

    m_s = re.search(r"const EAS_SAMPLE eas_samples\[.*?\]\s*=\s*\{(.*?)\};", nc_16, re.S)
    samples = [int(x, 0) for x in re.findall(r"-?\d+", m_s.group(1))]
    m_l = re.search(r"const EAS_U32 eas_sampleLengths\[\]\s*=\s*\{(.*?)\};", nc_16, re.S)
    sample_lengths_bytes = [int(x, 0) for x in re.findall(r"0x[0-9a-fA-F]+|\d+", m_l.group(1))]
    m_o = re.search(r"const EAS_U32 eas_sampleOffsets\[\]\s*=\s*\{(.*?)\};", nc_16, re.S)
    sample_offsets_bytes = [int(x, 0) for x in re.findall(r"0x[0-9a-fA-F]+|\d+", m_o.group(1))]

    if len(sample_lengths_bytes) != 150 or len(sample_offsets_bytes) != 150:
        raise ValueError("unexpected EAS sample table count")

    # Verify every 16-bit sample is exact 8-bit precision (low byte == 0) so 8-bit storage is 100% lossless.
    if any((x & 0xFF) != 0 for x in samples):
        raise ValueError("non-zero low byte found in 16-bit EAS samples")

    wave_pcm8: list[bytes] = []
    valid_wave: list[bool] = []
    for off_b, len_b in zip(sample_offsets_bytes, sample_lengths_bytes):
        if off_b % 2 != 0 or len_b % 2 != 0:
            raise ValueError("unaligned 16-bit sample offset/length")
        off = off_b // 2
        length = len_b // 2
        if off >= len(samples):
            # AOSP wt_22khz.c truncates eas_samples 127 samples early before the 6 tiny
            # high-register mipmap waves (144..149). Mark them so presets reuse the
            # preceding valid lower-register mipmap instead of going silent.
            wave_pcm8.append(b"")
            valid_wave.append(False)
        else:
            chunk = [(x >> 8) & 0xFF for x in samples[off : off + length]]
            if len(chunk) < length:
                chunk.extend([0] * (length - len(chunk)))
            wave_pcm8.append(bytes(chunk))
            valid_wave.append(True)

    return articulations, regions, programs, bank_presets, wave_pcm8, valid_wave


def riff_chunk(fourcc: bytes, payload: bytes) -> bytes:
    pad = b"\x00" if (len(payload) & 1) else b""
    return fourcc + struct.pack("<I", len(payload)) + payload + pad


def riff_list(form: bytes, subchunks: list[bytes]) -> bytes:
    return riff_chunk(b"LIST", form + b"".join(subchunks))


def pad_name(name: str) -> bytes:
    raw = name.encode("ascii", "replace")[:19]
    return raw + b"\x00" * (20 - len(raw))


def convert_articulation_to_gens(art, region, is_drum: bool):
    (
        eg1_a, eg1_d, eg1_s, eg1_r,
        eg2_a, eg2_d, eg2_s, _eg2_r,
        lfo_to_pitch, lfo_delay, lfo_freq,
        eg2_to_pitch, eg2_to_fc, filter_cutoff,
        lfo_to_gain, filter_q, pan,
    ) = art

    kgf, range_low, range_high, tuning, gain, _ls, _le, _widx, _aidx = region
    is_looped = bool(kgf & REGION_FLAG_IS_LOOPED)
    is_noise = bool(kgf & REGION_FLAG_USE_WAVE_GENERATOR)
    key_group = (kgf >> 8) & 0x0F

    gens = [(GEN_KEY_RANGE, (range_high << 8) | range_low)]

    if is_noise:
        root_key, coarse_tune, fine_tune = 60, 0, 0
    else:
        root_key = clamp(round(-tuning / 100.0), 0, 127)
        rem_cents = tuning + root_key * 100
        coarse_tune = round(rem_cents / 100.0)
        fine_tune = clamp(round(rem_cents - coarse_tune * 100), -99, 99)

    gens.append((GEN_OVERRIDING_ROOT_KEY, root_key))
    if coarse_tune != 0:
        gens.append((GEN_COARSE_TUNE, coarse_tune & 0xFFFF))
    if fine_tune != 0:
        gens.append((GEN_FINE_TUNE, fine_tune & 0xFFFF))

    gens.append((GEN_SAMPLE_MODES, 1 if (is_looped or is_noise) else 0))
    if key_group > 0:
        gens.append((GEN_EXCLUSIVE_CLASS, key_group))

    if 0 < gain < 32767:
        atten_db = -20.0 * math.log10(gain / 32767.0)
        atten_cb = clamp(round(atten_db * 25.0), 0, 1440)
        if atten_cb > 0:
            gens.append((GEN_INITIAL_ATTENUATION, atten_cb))

    if pan != 0:
        gens.append((GEN_PAN, clamp(round(pan * 500.0 / 63.0), -500, 500) & 0xFFFF))

    att_tc = -12000 if eg1_a >= 32767 else sec_to_timecents((32767.0 / max(1, eg1_a)) * FRAME_DT)
    gens.append((GEN_ATTACK_VOL_ENV, att_tc & 0xFFFF))

    if eg1_d <= 0:
        dec_tc = -12000
    elif eg1_d >= 32767:
        dec_tc = 8000
    else:
        dec_tc = sec_to_timecents((-9.226 * FRAME_DT) / math.log(eg1_d / 32768.0))
    gens.append((GEN_DECAY_VOL_ENV, dec_tc & 0xFFFF))

    if eg1_s >= 32767:
        sus_cb = 0
    elif eg1_s <= 0:
        sus_cb = 1000
    else:
        sus_cb = clamp(round(-200.0 * math.log10(eg1_s / 32767.0)), 0, 1000)
    gens.append((GEN_SUSTAIN_VOL_ENV, sus_cb))

    if eg1_r <= 0:
        rel_tc = sec_to_timecents(1.5) if (is_drum and not is_looped) else -12000
    elif eg1_r >= 32767:
        rel_tc = 8000
    else:
        rel_tc = sec_to_timecents((-9.226 * FRAME_DT) / math.log(eg1_r / 32768.0))
    gens.append((GEN_RELEASE_VOL_ENV, rel_tc & 0xFFFF))

    if eg2_to_pitch != 0 or (eg2_to_fc != 0 and filter_cutoff != 0):
        e2_a_sec = 0.001 if eg2_a >= 32767 else (32767.0 / max(1, eg2_a)) * FRAME_DT
        e2_d_sec = 0.001 if eg2_d >= 32767 else (32767.0 / max(1, eg2_d)) * FRAME_DT
        e2_sus = clamp(round((1.0 - eg2_s / 32767.0) * 1000.0), 0, 1000)
        gens.append((GEN_ATTACK_MOD_ENV, sec_to_timecents(e2_a_sec) & 0xFFFF))
        gens.append((GEN_DECAY_MOD_ENV, sec_to_timecents(e2_d_sec) & 0xFFFF))
        gens.append((GEN_SUSTAIN_MOD_ENV, e2_sus))
        gens.append((GEN_RELEASE_MOD_ENV, sec_to_timecents(e2_d_sec) & 0xFFFF))
        if eg2_to_pitch != 0:
            gens.append((GEN_MOD_ENV_TO_PITCH, clamp(eg2_to_pitch, -12000, 12000) & 0xFFFF))
        if eg2_to_fc != 0 and filter_cutoff != 0:
            gens.append((GEN_MOD_ENV_TO_FILTER_FC, clamp(eg2_to_fc, -12000, 12000) & 0xFFFF))

    if filter_cutoff != 0:
        gens.append((GEN_INITIAL_FILTER_FC, clamp(filter_cutoff, 1500, 13500) & 0xFFFF))
        if filter_q > 0:
            gens.append((GEN_INITIAL_FILTER_Q, clamp(round(filter_q * 7.5), 0, 960)))

    lfo_hz = (max(1, lfo_freq) / 32768.0) * (SAMPLE_RATE / FRAME_SAMPLES)
    lfo_freq_cents = hz_to_abs_cents(lfo_hz)
    lfo_delay_tc = sec_to_timecents(lfo_delay * FRAME_DT) if lfo_delay > 0 else -12000
    gens.append((GEN_FREQ_VIB_LFO, lfo_freq_cents & 0xFFFF))
    gens.append((GEN_DELAY_VIB_LFO, lfo_delay_tc & 0xFFFF))
    if lfo_to_pitch != 0 or lfo_to_gain != 0:
        gens.append((GEN_FREQ_MOD_LFO, lfo_freq_cents & 0xFFFF))
        gens.append((GEN_DELAY_MOD_LFO, lfo_delay_tc & 0xFFFF))
        if lfo_to_pitch != 0:
            gens.append((GEN_MOD_LFO_TO_PITCH, clamp(lfo_to_pitch, -12000, 12000) & 0xFFFF))
        if lfo_to_gain != 0:
            gens.append((GEN_MOD_LFO_TO_VOLUME, clamp(lfo_to_gain * 10, -960, 960) & 0xFFFF))

    return gens


def build_kxsf_blob() -> bytes:
    text = load_verified_source()
    articulations, regions, programs, bank_presets, wave_pcm8, valid_wave = parse_wt22khz(text)

    # Keep only valid waves in the packed stream; the noise wave is generated deterministically at runtime.
    valid_indices = [i for i, ok in enumerate(valid_wave) if ok]
    old_to_packed = {old_i: new_i for new_i, old_i in enumerate(valid_indices)}
    packed_waves = [wave_pcm8[i] for i in valid_indices]
    noise_packed_idx = len(packed_waves)

    # Precompute sample offsets in the reconstructed SF2 `smpl` chunk (each wave followed by 46 zero samples).
    base_starts = []
    base_ends = []
    cursor = 0
    for w in packed_waves:
        base_starts.append(cursor)
        cursor += len(w)
        base_ends.append(cursor)
        cursor += SF2_PAD_SAMPLES
    # Noise wave sits immediately after packed_waves
    base_starts.append(cursor)
    cursor += NOISE_SAMPLES
    base_ends.append(cursor)

    shdr_map = {}
    shdr_list = []

    def get_shdr_id(old_wave_idx: int, is_looped: bool, is_noise: bool, loop_start: int, loop_end: int) -> int:
        if is_noise:
            pidx = noise_packed_idx
            is_looped = True
            loop_start = 0
            loop_end = NOISE_SAMPLES
        else:
            pidx = old_to_packed[old_wave_idx]
        length = base_ends[pidx] - base_starts[pidx]
        if is_looped and loop_end > loop_start:
            ls = clamp(loop_start, 0, max(0, length - 2))
            le = clamp(loop_end, ls + 1, length)
        else:
            ls = 0
            le = max(1, min(8, length))
        key = (pidx, ls, le)
        if key not in shdr_map:
            shdr_id = len(shdr_list)
            shdr_map[key] = shdr_id
            st = base_starts[pidx]
            en = base_ends[pidx]
            name = "EAS_Noise" if pidx == noise_packed_idx else f"EAS_W{old_wave_idx:03d}_{shdr_id}"
            shdr_list.append((name, st, en, st + ls, st + le, SAMPLE_RATE, 60, 0, 0, 1))
        return shdr_map[key]

    def collect_region_span(start_idx: int):
        span = []
        idx = start_idx
        while idx < len(regions):
            r = regions[idx]
            span.append(r)
            if r[0] & REGION_FLAG_LAST_REGION:
                break
            idx += 1
        return span

    inst_defs = []
    preset_defs = []

    for preset_num in range(128):
        span = collect_region_span(bank_presets[preset_num])
        zones = []
        last_valid = None
        for r in span:
            kgf, rlo, rhi, tuning, gain, ls, le, widx, aidx = r
            is_noise = bool(kgf & REGION_FLAG_USE_WAVE_GENERATOR)
            if not is_noise and not valid_wave[widx] and last_valid is not None:
                v_kgf, _, _, v_tuning, _, v_ls, v_le, v_widx, _ = last_valid
                kgf = (kgf & ~REGION_FLAG_IS_LOOPED) | (v_kgf & REGION_FLAG_IS_LOOPED)
                r = (kgf, rlo, rhi, v_tuning, gain, v_ls, v_le, v_widx, aidx)
                ls, le, widx = v_ls, v_le, v_widx
            elif is_noise or valid_wave[widx]:
                last_valid = r
            shdr_id = get_shdr_id(widx, bool(kgf & REGION_FLAG_IS_LOOPED), is_noise, ls, le)
            gens = convert_articulation_to_gens(articulations[aidx], r, is_drum=False)
            gens.append((GEN_SAMPLE_ID, shdr_id))
            zones.append(gens)
        inst_idx = len(inst_defs)
        inst_defs.append((GM_NAMES[preset_num], zones))
        preset_defs.append((GM_NAMES[preset_num], preset_num, 0, inst_idx))

    drum_span = collect_region_span(programs[0][1])
    drum_zones = []
    for r in drum_span:
        kgf, _, _, _, _, ls, le, widx, aidx = r
        shdr_id = get_shdr_id(
            widx,
            bool(kgf & REGION_FLAG_IS_LOOPED),
            bool(kgf & REGION_FLAG_USE_WAVE_GENERATOR),
            ls,
            le,
        )
        gens = convert_articulation_to_gens(articulations[aidx], r, is_drum=True)
        gens.append((GEN_SAMPLE_ID, shdr_id))
        drum_zones.append(gens)
    drum_inst_idx = len(inst_defs)
    inst_defs.append(("Standard Drums", drum_zones))
    preset_defs.append(("Standard Drums", 0, 128, drum_inst_idx))

    phdr_buf = bytearray()
    pbag_buf = bytearray()
    pgen_buf = bytearray()
    pbag_idx = 0
    pgen_idx = 0
    for name, pnum, bank, inst_idx in preset_defs:
        phdr_buf.extend(struct.pack("<20sHHHIII", pad_name(name), pnum, bank, pbag_idx, 0, 0, 0))
        pbag_buf.extend(struct.pack("<HH", pgen_idx, 0))
        pgen_buf.extend(struct.pack("<HH", GEN_INSTRUMENT, inst_idx))
        pbag_idx += 1
        pgen_idx += 1
    phdr_buf.extend(struct.pack("<20sHHHIII", pad_name("EOP"), 0, 0, pbag_idx, 0, 0, 0))
    pbag_buf.extend(struct.pack("<HH", pgen_idx, 0))
    pmod_buf = struct.pack("<HHhHH", 0, 0, 0, 0, 0)
    pgen_buf.extend(struct.pack("<HH", 0, 0))

    inst_buf = bytearray()
    ibag_buf = bytearray()
    igen_buf = bytearray()
    ibag_idx = 0
    igen_idx = 0
    for name, zones in inst_defs:
        inst_buf.extend(struct.pack("<20sH", pad_name(name), ibag_idx))
        for gens in zones:
            ibag_buf.extend(struct.pack("<HH", igen_idx, 0))
            for gid, gval in gens:
                igen_buf.extend(struct.pack("<HH", gid, gval & 0xFFFF))
            ibag_idx += 1
            igen_idx += len(gens)
    inst_buf.extend(struct.pack("<20sH", pad_name("EOI"), ibag_idx))
    ibag_buf.extend(struct.pack("<HH", igen_idx, 0))
    imod_buf = struct.pack("<HHhHH", 0, 0, 0, 0, 0)
    igen_buf.extend(struct.pack("<HH", 0, 0))

    shdr_buf = bytearray()
    for name, st, en, ls, le, sr, orig_pitch, corr, link, stype in shdr_list:
        shdr_buf.extend(
            struct.pack("<20sIIIIIBbHH", pad_name(name), st, en, ls, le, sr, orig_pitch, corr, link, stype)
        )
    shdr_buf.extend(struct.pack("<20sIIIIIBbHH", pad_name("EOS"), 0, 0, 0, 0, 0, 0, 0, 0, 0))

    def info_str(tag: bytes, s: str) -> bytes:
        b = s.encode("ascii", "replace") + b"\x00"
        if len(b) & 1:
            b += b"\x00"
        return riff_chunk(tag, b)

    info_list = riff_list(
        b"INFO",
        [
            riff_chunk(b"ifil", struct.pack("<HH", 2, 1)),
            info_str(b"isng", "EMU8000"),
            info_str(b"INAM", "AOSP SONiVOX EAS 22kHz GM"),
            info_str(b"IENG", "Sonic Network Inc. (AOSP Apache-2.0)"),
            info_str(b"ICOP", "Copyright (c) 2004-2009 Sonic Network Inc. Apache-2.0"),
            info_str(b"ISFT", "Kilox build_soundfont.py"),
            info_str(b"ICMT", "Derived from AOSP platform/external/sonivox wt_22khz.c (Apache-2.0)"),
        ],
    )
    pdta_list = riff_list(
        b"pdta",
        [
            riff_chunk(b"phdr", bytes(phdr_buf)),
            riff_chunk(b"pbag", bytes(pbag_buf)),
            riff_chunk(b"pmod", pmod_buf),
            riff_chunk(b"pgen", bytes(pgen_buf)),
            riff_chunk(b"inst", bytes(inst_buf)),
            riff_chunk(b"ibag", bytes(ibag_buf)),
            riff_chunk(b"imod", imod_buf),
            riff_chunk(b"igen", bytes(igen_buf)),
            riff_chunk(b"shdr", bytes(shdr_buf)),
        ],
    )

    # Pack KXSF v1: header + INFO chunk + pdta chunk + wave_count + noise_samples + delta-8 waves
    uncompressed = bytearray()
    uncompressed.extend(KXSF_MAGIC)
    uncompressed.append(KXSF_VERSION)
    uncompressed.extend(struct.pack("<I", len(info_list)))
    uncompressed.extend(info_list)
    uncompressed.extend(struct.pack("<I", len(pdta_list)))
    uncompressed.extend(pdta_list)
    uncompressed.extend(struct.pack("<HI", len(packed_waves), NOISE_SAMPLES))
    for w in packed_waves:
        uncompressed.extend(struct.pack("<I", len(w)))
        prev = 0
        for b in w:
            cur = b if b < 128 else b - 256
            uncompressed.append((cur - prev) & 0xFF)
            prev = cur

    compressor = zlib.compressobj(level=9, method=zlib.DEFLATED, wbits=-15)
    return compressor.compress(bytes(uncompressed)) + compressor.flush()


def main() -> int:
    parser = argparse.ArgumentParser(description="Build or check Kilox built-in SoundBank.")
    parser.add_argument(
        "--check",
        action="store_true",
        help="Verify that assets/soundfonts/aosp-sonivox-eas-22k/bank.bin is up to date.",
    )
    args = parser.parse_args()

    blob = build_kxsf_blob()
    blob_sha = hashlib.sha256(blob).hexdigest()

    if args.check:
        if not OUTPUT_BIN.is_file():
            print(f"error: missing {OUTPUT_BIN}", file=sys.stderr)
            return 1
        existing = OUTPUT_BIN.read_bytes()
        if existing != blob:
            print(
                f"error: {OUTPUT_BIN} is out of date (run `python tools/build_soundfont.py`)",
                file=sys.stderr,
            )
            return 1
        print(f"OK: {OUTPUT_BIN} matches ({len(blob):,} bytes, sha256={blob_sha})")
        return 0

    OUTPUT_BIN.write_bytes(blob)
    print(f"Wrote {OUTPUT_BIN} ({len(blob):,} bytes, sha256={blob_sha})")
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
