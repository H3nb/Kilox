#!/usr/bin/env python3
# SPDX-License-Identifier: GPL-3.0-only
"""Build the clean-room P5.1 / Audit A.2 benchmark MIDlet fixture."""

import os
from pathlib import Path
from subprocess import run
import sys
from tempfile import TemporaryDirectory
from zipfile import ZIP_STORED, ZipFile, ZipInfo

ROOT = Path(__file__).resolve().parents[2]
sys.path.insert(0, str(ROOT / "tools"))
from build_classlib import normalize_classfile  # noqa: E402

FIXTURES = ROOT / "tests" / "fixtures"
CLASSLIB = ROOT / "classlib"
CLASSPATH = os.pathsep.join(
    str(CLASSLIB / name)
    for name in (
        "kilox-classlib-cldc.jar",
        "kilox-classlib-midp.jar",
        "kilox-classlib-shared-3d.jar",
    )
)
STUBS = CLASSLIB / "stubs"
LCDUI = Path("javax/microedition/lcdui")

CANVAS_STUB = """\
package javax.microedition.lcdui;
public abstract class Canvas extends Displayable {
    protected Canvas() {}
    public final void repaint() {}
    protected void keyPressed(int keyCode) {}
    protected abstract void paint(Graphics g);
}
"""

GRAPHICS_STUB = """\
package javax.microedition.lcdui;
public class Graphics {
    public static final int LEFT = 4;
    public static final int TOP = 16;
    Graphics() {}
    public void setColor(int rgb) {}
    public void fillRect(int x, int y, int w, int h) {}
    public void drawString(String str, int x, int y, int anchor) {}
}
"""

MANIFEST = (
    "Manifest-Version: 1.0\r\n"
    "MIDlet-Name: Bench Micro\r\n"
    "MIDlet-Version: 1.0\r\n"
    "MIDlet-Vendor: Kilox Benchmarks\r\n"
    "MicroEdition-Configuration: CLDC-1.1\r\n"
    "MicroEdition-Profile: MIDP-2.0\r\n"
    "MIDlet-1: Bench Micro,,BenchMicroMidlet\r\n\r\n"
)

with TemporaryDirectory() as tmp:
    tmp_dir = Path(tmp)
    stub_dir = tmp_dir / "stubs" / LCDUI
    stub_dir.mkdir(parents=True)
    canvas_stub = stub_dir / "Canvas.java"
    graphics_stub = stub_dir / "Graphics.java"
    canvas_stub.write_text(CANVAS_STUB, encoding="utf-8")
    graphics_stub.write_text(GRAPHICS_STUB, encoding="utf-8")

    out_dir = tmp_dir / "out"
    out_dir.mkdir()
    sources = [
        FIXTURES / "java/BenchMicroMidlet.java",
        FIXTURES / "api-command" / LCDUI / "Display.java",
        STUBS / LCDUI / "Displayable.java",
        STUBS / LCDUI / "Command.java",
        STUBS / LCDUI / "CommandListener.java",
        canvas_stub,
        graphics_stub,
        STUBS / LCDUI / "Image.java",
        STUBS / "javax/microedition/midlet/MIDlet.java",
    ]
    run(
        [
            "javac",
            "-source",
            "8",
            "-target",
            "8",
            "-g:none",
            "-Xlint:-options",
            "-classpath",
            CLASSPATH,
            "-d",
            str(out_dir),
            *(str(p) for p in sources),
        ],
        check=True,
    )
    out_jar = FIXTURES / "bench-micro-48_0.jar"
    with ZipFile(out_jar, "w", allowZip64=False) as jar:
        info = ZipInfo("META-INF/MANIFEST.MF", date_time=(1980, 1, 1, 0, 0, 0))
        info.create_system = 0
        jar.writestr(info, MANIFEST, compress_type=ZIP_STORED)
        for cls in sorted(out_dir.glob("BenchMicroMidlet*.class")):
            normalized = normalize_classfile(cls.read_bytes(), cls.name, "midp")
            ci = ZipInfo(cls.name, date_time=(1980, 1, 1, 0, 0, 0))
            ci.create_system = 0
            jar.writestr(ci, normalized, compress_type=ZIP_STORED)
    print(f"Built {out_jar.relative_to(ROOT)} ({out_jar.stat().st_size} bytes)")
