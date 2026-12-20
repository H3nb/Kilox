# SPDX-License-Identifier: GPL-3.0-only
"""Build the isolated ARM64 NativeActivity probe with local Android tools."""
import argparse
import hashlib
import os
from pathlib import Path
import shutil
import subprocess
import sys
import tempfile
import zipfile
import time
import struct

ROOT = Path(__file__).resolve().parents[1]
EXAMPLE = ROOT / "examples/android-native"
TARGET = "aarch64-linux-android"
WIN = sys.platform == "win32"
PACKAGE = "org.kilox.sdkprobe"


def run(*args, env=None, capture=False):
    return subprocess.run(args, cwd=ROOT, check=True, text=True, env=env,
                          stdout=subprocess.PIPE if capture else None, timeout=600).stdout


def build(folder, sdk, ndk):
    host = "windows" if WIN else "darwin" if sys.platform == "darwin" else "linux"
    tools = ndk / "toolchains/llvm/prebuilt" / (host + "-x86_64") / "bin"
    cc = tools / (TARGET + "26-clang" + (".cmd" if WIN else ""))
    glue = ndk / "sources/android/native_app_glue"
    env = dict(os.environ, CARGO_TARGET_AARCH64_LINUX_ANDROID_LINKER=str(cc))
    print((ndk / "source.properties").read_text().strip(), run("rustc", "-V", capture=True))
    run("cargo", "build", "--locked", "--release", "-p", "kilox-cabi", "--target", TARGET, env=env)
    target = Path(env.get("CARGO_TARGET_DIR", ROOT / "target"))
    archive = target / TARGET / "release/libkilox_cabi.a"
    shutil.copyfile(ROOT / "crates/kilox-cabi/include/kilox.h", folder / "kilox.h")
    shared = folder / "libprobe.so"
    common = [cc, "-std=c11", "-O2", "-fPIC", "-I", glue, "-c"]
    run(*common, glue / "android_native_app_glue.c", "-o", folder / "glue.o")
    run(*common, "-DKILOX_STATIC", "-Wall", "-Wextra", "-Werror", "-I", folder,
        EXAMPLE / "probe.c", "-o", folder / "probe.o")
    print("Compiled ARM64 consumer")
    run(cc, "-shared", folder / "probe.o", folder / "glue.o", archive, "-Wl,--exclude-libs,ALL",
        "-Wl,-z,defs,-z,max-page-size=16384", "-landroid", "-llog", "-laaudio", "-ldl",
        "-lm", "-o", shared)
    elf = run(tools / "llvm-readelf", "-h", "--dyn-syms", "--wide", shared, capture=True)
    if "AArch64" not in elf or "ANativeActivity_onCreate" not in elf or " kilox_" in elf:
        raise RuntimeError("Unexpected ELF architecture, entry point or SDK symbol visibility")
    print("Linked AArch64 NativeActivity with static kilox-cabi")
    bt = sdk / "build-tools/36.0.0"
    fixture = (ROOT / "tests/fixtures/android-embedding.jar").read_bytes()
    digest = "25b8160c3bc67487e5fd7333196bcbb347895acb2da3b2ad3db68382e26b6586"
    if hashlib.sha256(fixture).hexdigest() != digest:
        raise RuntimeError("Revalidate AndroidEmbeddingMidlet before changing the probe checksum")
    raw = folder / "raw.apk"
    run(bt / "aapt2", "link", "-I", sdk / "platforms/android-36/android.jar",
        "--manifest", EXAMPLE / "AndroidManifest.xml", "-o", raw)
    with zipfile.ZipFile(raw, "a", compression=zipfile.ZIP_DEFLATED) as apk:
        apk.write(shared, "lib/arm64-v8a/libprobe.so")
        apk.writestr("assets/fixture.jar", fixture)
    aligned = folder / "aligned.apk"
    run(bt / "zipalign", "4", raw, aligned)
    key = folder / "test.jks"
    run("keytool", "-genkeypair", "-keystore", key, "-storepass", "testonly", "-keypass",
        "testonly", "-alias", "probe", "-keyalg", "RSA", "-dname", "CN=Temporary probe")
    signed = folder / "probe.apk"
    signer = bt / ("apksigner.bat" if WIN else "apksigner")
    run(signer, "sign", "--ks", key, "--ks-pass", "pass:testonly", "--out", signed, aligned)
    run(signer, "verify", signed)
    with zipfile.ZipFile(signed) as apk:
        libs = [entry for entry in apk.namelist() if entry.endswith(".so")]
        if libs != ["lib/arm64-v8a/libprobe.so"] or apk.read(libs[0]) != shared.read_bytes():
            raise RuntimeError("APK must embed only the checked ARM64 binary")
    print("Verified temporary ARM64-only test APK")
    return signed


def exercise(sdk, serial, apk):
    adb = [sdk / "platform-tools/adb", "-s", serial]

    def shell(*args):
        return run(*adb, "shell", *args, capture=True).strip()

    def wait_for(marker, pid, count=1):
        deadline = time.monotonic() + 20
        while time.monotonic() < deadline:
            lines = shell("logcat", "--pid=" + pid, "-d", "-v", "raw", "KiloxProbe:I", "*:S")
            if "FAIL" in lines:
                raise RuntimeError(lines)
            if lines.count(marker) >= count:
                return lines
            time.sleep(0.4)
        raise RuntimeError(f"Missing {marker} for PID {pid}: {lines}")

    def focused():
        for _ in range(12):
            focus = next((s for s in shell("dumpsys", "window").splitlines()
                          if "mCurrentFocus=" in s), "")
            if PACKAGE in focus:
                return
            time.sleep(0.25)
        raise RuntimeError("Probe does not own input focus: " + focus)

    def pixels(launch_count, key=False, touch=False, resume=False):
        # Read the compositor independently of the guest framebuffer and probe logs.
        focused()
        base = "193049"
        expected = ["41baf2", f"9020{launch_count:02x}", "eabe33" if key else base,
                    "43c780" if touch else base, "c760cb" if resume else base]
        for _ in range(6):
            data = subprocess.check_output([*adb, "exec-out", "screencap"], timeout=30)
            width, height, fmt = struct.unpack_from("<III", data)
            header = len(data) - 4 * width * height
            if header not in (12, 16) or fmt not in (1, 2) or not width or not height:
                raise RuntimeError(f"Expected RGBA/RGBX screen, got {width}x{height} fmt={fmt}")
            colors = []
            for x, y in ((64, 48), (176, 48), (64, 128), (176, 128), (64, 208)):
                offset = header + 4 * ((y * height // 320) * width + x * width // 240)
                colors.append(data[offset:offset+3].hex())
            if colors == expected:
                print(f"Composited {width}x{height} RGB", *colors)
                return width, height
            time.sleep(0.2)
        raise RuntimeError(f"Screen {colors} != {expected}")

    def launch():
        print(shell("am", "start", "-W", "-n", PACKAGE + "/android.app.NativeActivity"))
        pid = shell("pidof", PACKAGE)
        if not pid.isdigit():
            raise RuntimeError("Probe did not start")
        focused()
        return pid

    if shell("pm", "list", "packages", PACKAGE):
        raise RuntimeError("Existing probe installation, refusing to overwrite")
    print(serial, shell("getprop", "ro.build.version.sdk"), shell("getprop", "ro.product.cpu.abilist"),
          shell("getprop", "ro.dalvik.vm.native.bridge"))
    run(*adb, "install", "--abi", "arm64-v8a", apk)
    try:
        pid = launch()
        wait_for("audio peak=", pid)
        wait_for("launch=1", pid)
        pixels(1)
        focused()
        shell("input", "keyevent", "KEYCODE_5")
        wait_for("key=ffeabe33", pid)
        w, h = pixels(1, key=True)
        focused()
        shell("input", "tap", str(w//2), str(h//2))
        wait_for("touch=ff43c780", pid)
        pixels(1, key=True, touch=True)
        focused()
        focused()
        shell("input", "keyevent", "KEYCODE_HOME")
        wait_for("surface lost", pid)
        if launch() != pid:
            raise RuntimeError("Process changed during resume")
        wait_for("resume=ffc760cb", pid)
        pixels(1, key=True, touch=True, resume=True)
        wait_for("stream consuming", pid, count=2)
        focused()
        shell("input", "keyevent", "KEYCODE_BACK")
        lifecycle = wait_for("destroyed", pid)
        print(lifecycle)
        for marker in ("audio started", "audio stopped", "surface ready", "surface lost", "paused"):
            if lifecycle.count(marker) < 2:
                raise RuntimeError("Missing lifecycle evidence: " + marker)
        shell("am", "force-stop", PACKAGE)
        second = launch()
        reload_log = wait_for("launch=2", second)
        if pid == second or "imported bytes=" not in reload_log:
            raise RuntimeError("Expected cold restart with imported records")
        wait_for("audio peak=", second)
        print(reload_log)
        pixels(2)
        focused()
        shell("input", "keyevent", "KEYCODE_BACK")
        wait_for("destroyed", second)
        print("PASS Android ARM64 runtime checks")
    finally:
        run(*adb, "uninstall", PACKAGE)


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--ndk", type=Path)
    parser.add_argument("--serial", help="install and exercise on the selected test emulator")
    args = parser.parse_args()
    sdk = Path(os.environ.get("ANDROID_HOME") or os.environ["ANDROID_SDK_ROOT"])
    ndk = args.ndk or sdk / "ndk/30.0.16248370"
    with tempfile.TemporaryDirectory(prefix="kilox-arm64-") as directory:
        apk = build(Path(directory), sdk, ndk)
        if args.serial:
            exercise(sdk, args.serial, apk)


if __name__ == "__main__":
    main()
