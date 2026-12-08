# SPDX-License-Identifier: GPL-3.0-only
"""Generate clean-room RetroArch J2ME touch overlay PNG icons and .cfg preset.

Uses only the Python standard library so overlay assets are 100% reproducible.
Run from the repository root:
    python tools/generate_libretro_overlay.py
"""

from pathlib import Path
import struct
import zlib

OUT_DIR = Path(__file__).resolve().parents[1] / "crates/kilox-libretro/overlays/kilox-j2me"

# Crisp 5x7 pixel font for button labels (each row is 5 bits, MSB on the left).
FONT = {
    "0": [0x0E, 0x11, 0x13, 0x15, 0x19, 0x11, 0x0E],
    "1": [0x04, 0x0C, 0x04, 0x04, 0x04, 0x04, 0x0E],
    "2": [0x0E, 0x11, 0x01, 0x06, 0x08, 0x10, 0x1F],
    "3": [0x1F, 0x02, 0x04, 0x06, 0x01, 0x11, 0x0E],
    "4": [0x02, 0x06, 0x0A, 0x12, 0x1F, 0x02, 0x02],
    "5": [0x1F, 0x10, 0x1E, 0x01, 0x01, 0x11, 0x0E],
    "6": [0x06, 0x08, 0x10, 0x1E, 0x11, 0x11, 0x0E],
    "7": [0x1F, 0x01, 0x02, 0x04, 0x08, 0x08, 0x08],
    "8": [0x0E, 0x11, 0x11, 0x0E, 0x11, 0x11, 0x0E],
    "9": [0x0E, 0x11, 0x11, 0x0F, 0x01, 0x02, 0x0C],
    "*": [0x00, 0x04, 0x15, 0x0E, 0x15, 0x04, 0x00],
    "#": [0x0A, 0x0A, 0x1F, 0x0A, 0x1F, 0x0A, 0x0A],
    "A": [0x0E, 0x11, 0x11, 0x1F, 0x11, 0x11, 0x11],
    "C": [0x0E, 0x11, 0x10, 0x10, 0x10, 0x11, 0x0E],
    "D": [0x1E, 0x11, 0x11, 0x11, 0x11, 0x11, 0x1E],
    "E": [0x1F, 0x10, 0x10, 0x1E, 0x10, 0x10, 0x1F],
    "I": [0x0E, 0x04, 0x04, 0x04, 0x04, 0x04, 0x0E],
    "K": [0x11, 0x12, 0x14, 0x18, 0x14, 0x12, 0x11],
    "L": [0x10, 0x10, 0x10, 0x10, 0x10, 0x10, 0x1F],
    "M": [0x11, 0x1B, 0x15, 0x15, 0x11, 0x11, 0x11],
    "N": [0x11, 0x19, 0x15, 0x13, 0x11, 0x11, 0x11],
    "O": [0x0E, 0x11, 0x11, 0x11, 0x11, 0x11, 0x0E],
    "P": [0x1E, 0x11, 0x11, 0x1E, 0x10, 0x10, 0x10],
    "R": [0x1E, 0x11, 0x11, 0x1E, 0x14, 0x12, 0x11],
    "S": [0x0F, 0x10, 0x10, 0x0E, 0x01, 0x01, 0x1E],
    "T": [0x1F, 0x04, 0x04, 0x04, 0x04, 0x04, 0x04],
    "U": [0x11, 0x11, 0x11, 0x11, 0x11, 0x11, 0x0E],
    "Y": [0x11, 0x11, 0x0A, 0x04, 0x04, 0x04, 0x04],
    "^": [0x04, 0x0E, 0x1F, 0x04, 0x04, 0x04, 0x04],
    "v": [0x04, 0x04, 0x04, 0x04, 0x1F, 0x0E, 0x04],
    "<": [0x04, 0x0C, 0x1F, 0x1F, 0x0C, 0x04, 0x00],
    ">": [0x04, 0x06, 0x1F, 0x1F, 0x06, 0x04, 0x00],
}


def write_png(path: Path, width: int, height: int, rgba: bytearray) -> None:
    def chunk(tag: bytes, payload: bytes) -> bytes:
        crc = zlib.crc32(tag + payload) & 0xFFFFFFFF
        return struct.pack(">I", len(payload)) + tag + payload + struct.pack(">I", crc)

    raw = bytearray()
    stride = width * 4
    for y in range(height):
        raw.append(0)
        raw.extend(rgba[y * stride : (y + 1) * stride])

    ihdr = struct.pack(">IIBBBBB", width, height, 8, 6, 0, 0, 0)
    data = (
        b"\x89PNG\r\n\x1a\n"
        + chunk(b"IHDR", ihdr)
        + chunk(b"IDAT", zlib.compress(bytes(raw), level=9))
        + chunk(b"IEND", b"")
    )
    path.write_bytes(data)


def render_button(
    width: int,
    height: int,
    label: str,
    fill: tuple[int, int, int, int],
    border: tuple[int, int, int, int],
    fg: tuple[int, int, int, int],
    circle: bool = False,
    scale: int = 4,
) -> bytearray:
    buf = bytearray(width * height * 4)
    radius = min(width, height) // 2 - 2 if circle else min(width, height) // 4
    pad = 3
    bw = 3

    for y in range(height):
        for x in range(width):
            if circle:
                cx, cy = width / 2.0, height / 2.0
                rx, ry = width / 2.0 - pad, height / 2.0 - pad
                d = ((x + 0.5 - cx) / rx) ** 2 + ((y + 0.5 - cy) / ry) ** 2
                if d > 1.0:
                    continue
                inner_rx = max(rx - bw, 1.0)
                inner_ry = max(ry - bw, 1.0)
                di = ((x + 0.5 - cx) / inner_rx) ** 2 + ((y + 0.5 - cy) / inner_ry) ** 2
                color = border if di > 1.0 else fill
            else:
                x0, y0 = pad, pad
                x1, y1 = width - pad - 1, height - pad - 1
                if x < x0 or x > x1 or y < y0 or y > y1:
                    continue
                dx = max(x0 + radius - x, 0, x - (x1 - radius))
                dy = max(y0 + radius - y, 0, y - (y1 - radius))
                dist2 = dx * dx + dy * dy
                if dist2 > radius * radius:
                    continue
                inner_r = max(radius - bw, 1)
                on_edge = (
                    x < x0 + bw
                    or x > x1 - bw
                    or y < y0 + bw
                    or y > y1 - bw
                    or dist2 > inner_r * inner_r
                )
                color = border if on_edge else fill
            idx = (y * width + x) * 4
            buf[idx : idx + 4] = bytes(color)

    glyph_w = 5 * scale
    glyph_h = 7 * scale
    gap = scale
    total_w = len(label) * glyph_w + max(len(label) - 1, 0) * gap
    start_x = (width - total_w) // 2
    start_y = (height - glyph_h) // 2

    for char_idx, ch in enumerate(label):
        rows = FONT[ch]
        ox = start_x + char_idx * (glyph_w + gap)
        for row_idx, bits in enumerate(rows):
            for col in range(5):
                if bits & (1 << (4 - col)):
                    for sy in range(scale):
                        for sx in range(scale):
                            px = ox + col * scale + sx
                            py = start_y + row_idx * scale + sy
                            if 0 <= px < width and 0 <= py < height:
                                idx = (py * width + px) * 4
                                buf[idx : idx + 4] = bytes(fg)
    return buf


def generate_images() -> None:
    OUT_DIR.mkdir(parents=True, exist_ok=True)
    slate = (24, 30, 42, 185)
    accent = (34, 82, 138, 210)
    softkey = (38, 48, 66, 195)
    util = (28, 34, 46, 170)
    border = (210, 224, 245, 220)
    fg = (245, 250, 255, 255)

    buttons = [
        ("key_0.png", 128, 72, "0", slate, border, fg, False, 5),
        ("key_1.png", 128, 72, "1", slate, border, fg, False, 5),
        ("key_2.png", 128, 72, "2", slate, border, fg, False, 5),
        ("key_3.png", 128, 72, "3", slate, border, fg, False, 5),
        ("key_4.png", 128, 72, "4", slate, border, fg, False, 5),
        ("key_5.png", 128, 72, "5", slate, border, fg, False, 5),
        ("key_6.png", 128, 72, "6", slate, border, fg, False, 5),
        ("key_7.png", 128, 72, "7", slate, border, fg, False, 5),
        ("key_8.png", 128, 72, "8", slate, border, fg, False, 5),
        ("key_9.png", 128, 72, "9", slate, border, fg, False, 5),
        ("key_star.png", 128, 72, "*", slate, border, fg, False, 5),
        ("key_hash.png", 128, 72, "#", slate, border, fg, False, 5),
        ("dpad_up.png", 96, 72, "^", softkey, border, fg, False, 5),
        ("dpad_down.png", 96, 72, "v", softkey, border, fg, False, 5),
        ("dpad_left.png", 96, 72, "<", softkey, border, fg, False, 5),
        ("dpad_right.png", 96, 72, ">", softkey, border, fg, False, 5),
        ("btn_ok.png", 96, 96, "OK", accent, border, fg, True, 4),
        ("btn_soft_l.png", 128, 72, "L", softkey, border, fg, False, 5),
        ("btn_soft_r.png", 128, 72, "R", softkey, border, fg, False, 5),
        ("btn_clear.png", 128, 72, "CLR", util, border, fg, False, 4),
        ("btn_menu.png", 128, 64, "MENU", util, border, fg, False, 3),
        ("btn_mode.png", 128, 64, "PAD", util, border, fg, False, 3),
    ]
    for name, w, h, label, fill, bdr, text_c, circle, scale in buttons:
        rgba = render_button(w, h, label, fill, bdr, text_c, circle=circle, scale=scale)
        write_png(OUT_DIR / name, w, h, rgba)


def emit_overlay(idx: int, name: str, descs: list[tuple[str, float, float, str, float, float, str, str | None]]) -> list[str]:
    lines = [
        f'overlay{idx}_name = "{name}"',
        f"overlay{idx}_full_screen = true",
        f"overlay{idx}_normalized = true",
        f"overlay{idx}_range_mod = 1.5",
        f"overlay{idx}_alpha_mod = 2.0",
        f"overlay{idx}_descs = {len(descs)}",
    ]
    for i, (target, x, y, shape, rw, rh, img, next_target) in enumerate(descs):
        lines.append(
            f'overlay{idx}_desc{i} = "{target},{x:.4f},{y:.4f},{shape},{rw:.4f},{rh:.4f}"'
        )
        lines.append(f'overlay{idx}_desc{i}_overlay = "{img}"')
        if next_target is not None:
            lines.append(f'overlay{idx}_desc{i}_next_target = "{next_target}"')
    lines.append("")
    return lines


def generate_cfg() -> None:
    portrait = [
        ("menu_toggle", 0.085, 0.036, "rect", 0.068, 0.022, "btn_menu.png", None),
        ("overlay_next", 0.915, 0.036, "rect", 0.068, 0.022, "btn_mode.png", "landscape_keypad"),
        ("f1", 0.145, 0.575, "rect", 0.110, 0.030, "btn_soft_l.png", None),
        ("backspace", 0.145, 0.670, "rect", 0.110, 0.028, "btn_clear.png", None),
        ("f2", 0.855, 0.575, "rect", 0.110, 0.030, "btn_soft_r.png", None),
        ("overlay_next", 0.855, 0.670, "rect", 0.110, 0.028, "btn_mode.png", "landscape_keypad"),
        ("up", 0.500, 0.560, "rect", 0.068, 0.027, "dpad_up.png", None),
        ("down", 0.500, 0.690, "rect", 0.068, 0.027, "dpad_down.png", None),
        ("left", 0.365, 0.625, "rect", 0.064, 0.032, "dpad_left.png", None),
        ("right", 0.635, 0.625, "rect", 0.064, 0.032, "dpad_right.png", None),
        ("enter", 0.500, 0.625, "radial", 0.066, 0.033, "btn_ok.png", None),
        ("keypad1", 0.205, 0.768, "rect", 0.128, 0.024, "key_1.png", None),
        ("keypad2", 0.500, 0.768, "rect", 0.128, 0.024, "key_2.png", None),
        ("keypad3", 0.795, 0.768, "rect", 0.128, 0.024, "key_3.png", None),
        ("keypad4", 0.205, 0.824, "rect", 0.128, 0.024, "key_4.png", None),
        ("keypad5", 0.500, 0.824, "rect", 0.128, 0.024, "key_5.png", None),
        ("keypad6", 0.795, 0.824, "rect", 0.128, 0.024, "key_6.png", None),
        ("keypad7", 0.205, 0.880, "rect", 0.128, 0.024, "key_7.png", None),
        ("keypad8", 0.500, 0.880, "rect", 0.128, 0.024, "key_8.png", None),
        ("keypad9", 0.795, 0.880, "rect", 0.128, 0.024, "key_9.png", None),
        ("kp_multiply", 0.205, 0.936, "rect", 0.128, 0.024, "key_star.png", None),
        ("keypad0", 0.500, 0.936, "rect", 0.128, 0.024, "key_0.png", None),
        ("kp_plus", 0.795, 0.936, "rect", 0.128, 0.024, "key_hash.png", None),
    ]

    landscape = [
        ("menu_toggle", 0.055, 0.075, "rect", 0.044, 0.046, "btn_menu.png", None),
        ("overlay_next", 0.945, 0.075, "rect", 0.044, 0.046, "btn_mode.png", "touch_minimal"),
        ("f1", 0.075, 0.230, "rect", 0.056, 0.062, "btn_soft_l.png", None),
        ("backspace", 0.205, 0.230, "rect", 0.056, 0.062, "btn_clear.png", None),
        ("up", 0.140, 0.450, "rect", 0.044, 0.075, "dpad_up.png", None),
        ("down", 0.140, 0.790, "rect", 0.044, 0.075, "dpad_down.png", None),
        ("left", 0.058, 0.620, "rect", 0.044, 0.078, "dpad_left.png", None),
        ("right", 0.222, 0.620, "rect", 0.044, 0.078, "dpad_right.png", None),
        ("enter", 0.140, 0.620, "radial", 0.044, 0.078, "btn_ok.png", None),
        ("f2", 0.795, 0.230, "rect", 0.056, 0.062, "btn_soft_r.png", None),
        ("overlay_next", 0.925, 0.230, "rect", 0.056, 0.062, "btn_mode.png", "touch_minimal"),
        ("keypad1", 0.755, 0.415, "rect", 0.042, 0.062, "key_1.png", None),
        ("keypad2", 0.850, 0.415, "rect", 0.042, 0.062, "key_2.png", None),
        ("keypad3", 0.945, 0.415, "rect", 0.042, 0.062, "key_3.png", None),
        ("keypad4", 0.755, 0.560, "rect", 0.042, 0.062, "key_4.png", None),
        ("keypad5", 0.850, 0.560, "rect", 0.042, 0.062, "key_5.png", None),
        ("keypad6", 0.945, 0.560, "rect", 0.042, 0.062, "key_6.png", None),
        ("keypad7", 0.755, 0.705, "rect", 0.042, 0.062, "key_7.png", None),
        ("keypad8", 0.850, 0.705, "rect", 0.042, 0.062, "key_8.png", None),
        ("keypad9", 0.945, 0.705, "rect", 0.042, 0.062, "key_9.png", None),
        ("kp_multiply", 0.755, 0.850, "rect", 0.042, 0.062, "key_star.png", None),
        ("keypad0", 0.850, 0.850, "rect", 0.042, 0.062, "key_0.png", None),
        ("kp_plus", 0.945, 0.850, "rect", 0.042, 0.062, "key_hash.png", None),
    ]

    touch_minimal = [
        ("menu_toggle", 0.085, 0.036, "rect", 0.068, 0.022, "btn_menu.png", None),
        ("overlay_next", 0.915, 0.036, "rect", 0.068, 0.022, "btn_mode.png", "portrait_keypad"),
    ]

    lines = [
        "# SPDX-License-Identifier: GPL-3.0-only",
        "# Kilox Official J2ME Phone Touch Overlay for RetroArch",
        "# Layouts: portrait_keypad -> landscape_keypad -> touch_minimal",
        "overlays = 3",
        "",
    ]
    lines.extend(emit_overlay(0, "portrait_keypad", portrait))
    lines.extend(emit_overlay(1, "landscape_keypad", landscape))
    lines.extend(emit_overlay(2, "touch_minimal", touch_minimal))
    (OUT_DIR / "kilox-j2me.cfg").write_text("\n".join(lines), encoding="utf-8", newline="\n")


if __name__ == "__main__":
    generate_images()
    generate_cfg()
    print(f"Generated Kilox RetroArch overlay in {OUT_DIR}")
