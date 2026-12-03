# SPDX-License-Identifier: GPL-3.0-only
"""Verify the installed debug APK on an unlocked Android device via ADB."""
from argparse import ArgumentParser
from pathlib import Path
import re
from struct import unpack_from
from subprocess import Popen, check_output
from time import monotonic, sleep
from uuid import uuid4
from xml.etree import ElementTree

PACKAGE = "org.kilox.android"
ACTIVITY = f"{PACKAGE}/.MainActivity"
FRAME = r"Frame posted: 240x320 rms=(\d+) keypad=false touch=false resumed=false"


def smoke(adb, evidence, gpu=False):
    def call(*args):
        return check_output([*adb, *args], timeout=30)

    def shell(*args):
        return call("shell", *args).decode("utf-8", errors="replace")

    def log():
        return call("logcat", "-d", "-s", "KiloxAndroid:V", "AndroidRuntime:E", "libc:F").decode(
            "utf-8", errors="replace"
        )

    def wait_for(marker, pattern):
        deadline = monotonic() + 20
        while monotonic() < deadline:
            lines = log().split(marker, 1)
            if len(lines) == 2 and (match := re.search(pattern, lines[1])):
                print(match[0], flush=True)
                return match
            sleep(0.25)
        raise RuntimeError(f"Missing device evidence for {pattern}:\n{log()[-5000:]}")

    def mark(label):
        marker = f"kilox-{label}-{uuid4().hex}"
        shell("log", "-t", "KiloxAndroid", marker)
        return marker

    def start(mode, *flags, scale=0, fixture="embedding"):
        result = shell("am", "start", "-W", *flags, "-n", ACTIVITY,
                       "--es", "kilox_probe", mode, "--ei", "kilox_scale", str(scale),
                       "--es", "kilox_fixture", fixture)
        if "Status: ok" not in result:
            raise RuntimeError(result)

    def bounds(control, value):
        remote = f"/data/local/tmp/kilox-{uuid4().hex}.xml"
        try:
            # UI Automator can see a transiently missing root during a surface transition.
            for _ in range(3):
                if remote in shell("uiautomator", "dump", remote):
                    break
                sleep(0.25)
            else:
                raise RuntimeError("UI Automator could not capture the Android view hierarchy")
            window = ElementTree.fromstring(shell("cat", remote))
        finally:
            shell("rm", "-f", remote)
        for node in window.iter("node"):
            if node.get("package") == PACKAGE and node.get(control, "").casefold() == value.casefold():
                return tuple(map(int, re.findall(r"\d+", node.attrib["bounds"])))
        raise RuntimeError(f"Missing UI control {value}")

    def tap(control, value):
        x1, y1, x2, y2 = bounds(control, value)
        shell("input", "tap", str((x1 + x2) // 2), str((y1 + y2) // 2))

    def hold(control, value, key):
        x1, y1, x2, y2 = bounds(control, value)
        point = (str((x1 + x2) // 2), str((y1 + y2) // 2))
        marker = mark("hold")
        down = f"Key dispatched: code={key} pressed=true"
        up = f"Key dispatched: code={key} pressed=false"
        with Popen([*adb, "shell", "input", "swipe", *point, *point, "2000"]) as gesture:
            wait_for(marker, down)
            sleep(0.3)
            if up in log().split(marker, 1)[1]:
                raise RuntimeError(f"Key {key} was released while the finger was still down")
            if gesture.wait(timeout=5) != 0:
                raise RuntimeError(f"Touch gesture for key {key} failed")
        wait_for(marker, up)

    def close_guest():
        marker = mark("close")
        tap("text", "Close")
        wait_for(marker, "MIDlet destroyed")
        wait_for(marker, "Native handle closed")

    def records():
        data = call("exec-out", "run-as", PACKAGE, "cat", "files/embedding-rms/records.bin")
        if not data.startswith(b"J2MREC\0\0"):
            raise RuntimeError("App-private RMS slot did not contain a Kilox image")
        return data

    def reject_crash(marker):
        for line in log().split(marker, 1)[-1].splitlines():
            if any(failure in line for failure in (
                "FATAL EXCEPTION", "Fatal signal", "MIDlet shutdown failed"
            )):
                raise RuntimeError(line)

    def logical_viewport():
        x1, y1, x2, y2 = bounds("content-desc", "MIDlet display")
        ratio = min((x2 - x1) / 240, (y2 - y1) / 320)
        return (x1 + x2 - 240 * ratio) / 2, (y1 + y2 - 320 * ratio) / 2, ratio

    def verify_pixels(samples, screenshot=None):
        left, top, ratio = logical_viewport()
        # Device composition can encode a wide display gamut. These probes
        # compare color blocks with channel tolerance, not exact guest bytes.
        raw = call("exec-out", "screencap")
        width, height, fmt, _ = unpack_from("<4I", raw)
        if fmt not in (1, 2) or len(raw) != 16 + width * height * 4:
            raise RuntimeError(f"Unexpected screencap format {fmt}, {width}x{height}")
        for (x, y), expected in samples.items():
            px, py = int(left + (x + .5) * ratio), int(top + (y + .5) * ratio)
            offset = 16 + 4 * (py * width + px)
            actual = tuple(raw[offset:offset + 3])
            if max(abs(a - b) for a, b in zip(actual, expected)) > 45:
                raise RuntimeError(f"Guest pixel ({x},{y}) on display was {actual}, expected {expected}")
        if screenshot:
            screenshot.write_bytes(call("exec-out", "screencap", "-p"))

    def gpu_smoke():
        first = mark("gpu")
        mixed = {(5, 40): (16, 32, 48), (22, 30): (240, 128, 32),
                 (48, 65): (48, 80, 224), (90, 80): (208, 32, 48)}
        for scale in (0, 1, 2, 4, 999):
            case = mark(f"scale-{scale}")
            start("benchmark", *(("-S",) if scale == 0 else ()), scale=scale, fixture="mixed")
            if scale == 0:
                wait_for(case, "Software selected")
            elif scale == 999:
                wait_for(case, r"Software fallback: requested scale 999 exceeds device limit \d+")
            else:
                wait_for(case, rf"GPU ready: Vulkan [^\r\n]* scale={scale} WGSL=validated")
                wait_for(case, rf"GPU frame posted: raster={240*scale}x{320*scale} "
                               r"attachmentBytes=[1-9]\d* colorReadbacks=0 draws=[1-9]\d*")
            sample = wait_for(case, r"Frame benchmark: [^\r\n]+")[0]
            if scale in (1, 2, 4) and not re.search(r"colorReadbacks=0 draws=[1-9]\d{2,}", sample):
                raise RuntimeError("Mixed GPU frames did not repaint without color readback")
            verify_pixels(mixed, evidence if scale == 4 else None)
            if scale == 4:
                rotation = shell("wm", "user-rotation").strip().split()
                if rotation[0] not in ("free", "lock"):
                    raise RuntimeError(f"Cannot restore original rotation: {rotation}")
                try:
                    rotated = mark("landscape")
                    shell("wm", "user-rotation", "lock", "1")
                    wait_for(rotated, r"Surface changed: \d+x\d+")
                    wait_for(rotated, r"GPU frame posted: raster=960x1280")
                    verify_pixels(mixed)
                    left, top, ratio = logical_viewport()
                    shell("input", "tap", str(round(left + 180.5 * ratio)), str(round(top + 180.5 * ratio)))
                    verify_pixels({(180, 180): (128, 224, 48)})
                finally:
                    shell("wm", "user-rotation", *rotation)
                background = mark("background")
                process = shell("pidof", PACKAGE).strip()
                shell("input", "keyevent", "KEYCODE_HOME")
                wait_for(background, "Surface destroyed")
                wait_for(background, r"Host paused \(guest=2\)")
                foreground = mark("foreground")
                start("benchmark", "-f", "0x20000000", scale=4, fixture="mixed")
                wait_for(foreground, "Surface created")
                wait_for(foreground, "Host resumed")
                wait_for(foreground, r"GPU frame posted: raster=960x1280")
                if "GPU ready:" in log().split(foreground, 1)[1] or shell("pidof", PACKAGE).strip() != process:
                    raise RuntimeError("Surface recreation replaced the GPU session")
                verify_pixels(mixed)
            close_guest()

        inputs = mark("gpu-input")
        start("proof", scale=2)
        wait_for(inputs, r"GPU frame posted:")
        wait_for(inputs, r"AudioTrack PCM played: head=\d+ nonzeroFrame=\d+ rate=48000")
        before = records()
        tap("text", "5")
        tap("content-desc", "MIDlet display")
        verify_pixels({(32, 32): (65, 186, 242), (32, 112): (234, 190, 51),
                       (144, 112): (67, 199, 128)})
        if records() != before:
            raise RuntimeError("Input unexpectedly changed the embedding fixture's RMS")
        close_guest()

        failed = mark("gpu-device-loss")
        start("device-loss", scale=1, fixture="mixed")
        wait_for(failed, r"GPU frame posted:")
        wait_for(failed, r"GPU: device lost \(Destroyed:[^\n]+reopen the MIDlet")
        wait_for(failed, "Native handle closed")
        tap("text", "Close")
        reject_crash(first)
        print("Android GPU smoke passed.")

    if gpu:
        gpu_smoke()
        return

    first_marker = marker = mark("launch")
    start("proof", "-S")
    wait_for(marker, "MIDlet booted")
    initial_launches = int(wait_for(marker, FRAME)[1])
    process = shell("pidof", PACKAGE).strip()
    before = records()
    wait_for(marker, r"AudioTrack PCM played: head=\d+ nonzeroFrame=\d+ rate=48000")
    hold("text", "5", ord("5"))
    wait_for(marker, rf"rms={initial_launches} keypad=true touch=false")
    hold("content-desc", "Left Softkey", -6)
    hold("content-desc", "Right Softkey", -7)
    for label in ("*", "#", "0", "9"):
        key = mark("number-key")
        tap("text", label)
        wait_for(key, f"Key dispatched: code={ord(label)} pressed=true")
        wait_for(key, f"Key dispatched: code={ord(label)} pressed=false")
    tap("text", "Use D-pad")
    hold("content-desc", "Up", -1)
    hold("content-desc", "Fire", -5)
    tap("content-desc", "MIDlet display")
    wait_for(marker, rf"rms={initial_launches} keypad=true touch=true")
    lifecycle = mark("lifecycle")
    shell("input", "keyevent", "KEYCODE_HOME")
    wait_for(lifecycle, r"Host paused \(guest=2\)")
    start("proof", "-f", "0x20000000")
    wait_for(lifecycle, "Host resumed")
    wait_for(lifecycle, rf"rms={initial_launches} keypad=true touch=true resumed=true")
    if records() != before:
        raise RuntimeError("A background/foreground transition modified RMS")
    if evidence:
        evidence.write_bytes(call("exec-out", "screencap", "-p"))
    close_guest()

    marker = mark("relaunch")
    start("proof")
    launches = int(wait_for(marker, FRAME)[1])
    if launches != (initial_launches + 1) % 256 or records() == before:
        raise RuntimeError("Relaunch did not read and advance the durable RMS counter")
    if not process or shell("pidof", PACKAGE).strip() != process:
        raise RuntimeError("Relaunch used a new Android process instead of releasing the old handle")
    close_guest()

    for mode, error in (("bad-jar", "Engine: MIDlet runtime error"), ("bad-input", "Input: unknown pointer transition")):
        test = mark(mode)
        start(mode)
        wait_for(test, f"java.lang.RuntimeException: Rust error: {error}[^\n]*")
        if mode == "bad-input":
            wait_for(test, "Native handle closed")
        tap("text", "Close")
    reject_crash(first_marker)
    print(f"Android embedding smoke passed. RMS launch counter {initial_launches} -> {launches}.")


if __name__ == "__main__":
    parser = ArgumentParser(description=__doc__)
    parser.add_argument("--adb", default="adb")
    parser.add_argument("--serial", required=True)
    parser.add_argument("--screenshot", type=Path)
    parser.add_argument("--gpu", action="store_true")
    args = parser.parse_args()
    smoke([args.adb, "-s", args.serial], args.screenshot, args.gpu)
