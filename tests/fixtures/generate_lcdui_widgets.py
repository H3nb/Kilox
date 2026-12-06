#!/usr/bin/env python3
# SPDX-License-Identifier: GPL-3.0-only
"""Build the clean-room LCDUI TextBox/Gauge/DateField/CustomItem MIDlet probe."""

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

SOURCES = [
    FIXTURES / "java/LcduiWidgetsProbe.java",
    FIXTURES / "api-command" / LCDUI / "Display.java",
    FIXTURES / "api-command" / LCDUI / "Displayable.java",
    FIXTURES / "api-form" / LCDUI / "Screen.java",
    FIXTURES / "api-form" / LCDUI / "Form.java",
    FIXTURES / "api-form" / LCDUI / "Item.java",
    FIXTURES / "api-form" / LCDUI / "TextField.java",
    FIXTURES / "api-command" / LCDUI / "Command.java",
    FIXTURES / "api-command" / LCDUI / "CommandListener.java",
    FIXTURES / "api-form" / LCDUI / "ItemStateListener.java",
    STUBS / LCDUI / "Graphics.java",
    STUBS / LCDUI / "Image.java",
    STUBS / "javax/microedition/midlet/MIDlet.java",
]

MANIFEST = (
    "Manifest-Version: 1.0\r\n"
    "MIDlet-Name: LCDUI Widgets Probe\r\n"
    "MIDlet-Version: 1.0\r\n"
    "MIDlet-Vendor: Kilox Tests\r\n"
    "MicroEdition-Configuration: CLDC-1.1\r\n"
    "MicroEdition-Profile: MIDP-2.0\r\n"
    "MIDlet-1: LCDUI Widgets Probe,,LcduiWidgetsProbe\r\n\r\n"
)

with TemporaryDirectory() as tmp:
    out_dir = Path(tmp)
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
            *(str(p) for p in SOURCES),
        ],
        check=True,
    )
    out_jar = FIXTURES / "lcdui-widgets-48_0.jar"
    with ZipFile(out_jar, "w", allowZip64=False) as jar:
        info = ZipInfo("META-INF/MANIFEST.MF", date_time=(1980, 1, 1, 0, 0, 0))
        info.create_system = 0
        jar.writestr(info, MANIFEST, compress_type=ZIP_STORED)
        for cls in sorted(out_dir.glob("LcduiWidgetsProbe*.class")):
            normalized = normalize_classfile(cls.read_bytes(), cls.name, "midp")
            ci = ZipInfo(cls.name, date_time=(1980, 1, 1, 0, 0, 0))
            ci.create_system = 0
            jar.writestr(ci, normalized, compress_type=ZIP_STORED)
    print(f"Built {out_jar.relative_to(ROOT)} ({out_jar.stat().st_size} bytes)")
