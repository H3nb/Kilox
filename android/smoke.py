# SPDX-License-Identifier: GPL-3.0-only
"""Verify the installed debug APK on an unlocked Android device via ADB."""
from argparse import ArgumentParser
from pathlib import Path
import re
from subprocess import check_output
from time import monotonic, sleep
from uuid import uuid4
from xml.etree import ElementTree

PACKAGE = "org.kilox.android"
ACTIVITY = f"{PACKAGE}/.MainActivity"
FRAME = r"Frame posted: 240x320 rms=(\d+) keypad=false touch=false resumed=false"


def smoke(adb, evidence):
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

    def start(mode, *flags):
        result = shell("am", "start", "-W", *flags, "-n", ACTIVITY, "--es", "kilox_probe", mode)
        if "Status: ok" not in result:
            raise RuntimeError(result)

    def tap(control, value):
        remote = f"/data/local/tmp/kilox-{uuid4().hex}.xml"
        shell("uiautomator", "dump", remote)
        try:
            window = ElementTree.fromstring(shell("cat", remote))
        finally:
            shell("rm", "-f", remote)
        for node in window.iter("node"):
            if node.get("package") == PACKAGE and node.get(control, "").casefold() == value.casefold():
                x1, y1, x2, y2 = map(int, re.findall(r"\d+", node.attrib["bounds"]))
                shell("input", "tap", str((x1 + x2) // 2), str((y1 + y2) // 2))
                return
        raise RuntimeError(f"Missing UI control {value}")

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

    first_marker = marker = mark("launch")
    start("proof", "-S")
    wait_for(marker, "MIDlet booted")
    initial_launches = int(wait_for(marker, FRAME)[1])
    process = shell("pidof", PACKAGE).strip()
    before = records()
    wait_for(marker, r"AudioTrack PCM played: head=\d+ nonzeroFrame=\d+ rate=48000")
    tap("text", "5")
    wait_for(marker, rf"rms={initial_launches} keypad=true touch=false")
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
    for line in log().split(first_marker, 1)[-1].splitlines():
        if any(failure in line for failure in ("FATAL EXCEPTION", "Fatal signal", "MIDlet shutdown failed")):
            raise RuntimeError(line)
    print(f"Android embedding smoke passed. RMS launch counter {initial_launches} -> {launches}.")


if __name__ == "__main__":
    parser = ArgumentParser(description=__doc__)
    parser.add_argument("--adb", default="adb")
    parser.add_argument("--serial", required=True)
    parser.add_argument("--screenshot", type=Path)
    args = parser.parse_args()
    smoke([args.adb, "-s", args.serial], args.screenshot)
