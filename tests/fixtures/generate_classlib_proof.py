#!/usr/bin/env python3
# SPDX-License-Identifier: GPL-3.0-only
"""Build original guest fixtures that exercise Kilox's clean-room Java classlib."""

from pathlib import Path
import subprocess
import sys
import tempfile
from zipfile import ZIP_STORED, ZipFile, ZipInfo

ROOT = Path(__file__).resolve().parent.parent.parent
sys.path.insert(0, str(ROOT / "tools"))
import build_classlib  # noqa: E402

FIXTURES_DIR = ROOT / "tests" / "fixtures"
JAVA_DIR = FIXTURES_DIR / "java"
STUBS_DIR = ROOT / "classlib" / "stubs"
CLASSLIB_SRC = ROOT / "classlib" / "src"

EXTRA_TEST_STUBS = {
    "javax/microedition/midlet/MIDlet.java": """// SPDX-License-Identifier: GPL-3.0-only
package javax.microedition.midlet;
public abstract class MIDlet {
    protected MIDlet() {}
    protected abstract void startApp();
    protected abstract void pauseApp();
    protected abstract void destroyApp(boolean unconditional);
}
""",
    "javax/microedition/lcdui/Displayable.java": """// SPDX-License-Identifier: GPL-3.0-only
package javax.microedition.lcdui;
public abstract class Displayable {
    Displayable() {}
    public int getWidth() { return 0; }
    public int getHeight() { return 0; }
    public void addCommand(Command cmd) {}
    public void setCommandListener(CommandListener l) {}
}
""",
    "javax/microedition/lcdui/Canvas.java": """// SPDX-License-Identifier: GPL-3.0-only
package javax.microedition.lcdui;
public abstract class Canvas extends Displayable {
    protected Canvas() {}
    public void setFullScreenMode(boolean mode) {}
    protected abstract void paint(Graphics g);
    protected void keyPressed(int keyCode) {}
    public final void repaint() {}
}
""",
    "javax/microedition/lcdui/Display.java": """// SPDX-License-Identifier: GPL-3.0-only
package javax.microedition.lcdui;
import javax.microedition.midlet.MIDlet;
public class Display {
    Display() {}
    public static Display getDisplay(MIDlet m) { return null; }
    public void setCurrent(Displayable next) {}
}
""",
    "javax/microedition/lcdui/Image.java": """// SPDX-License-Identifier: GPL-3.0-only
package javax.microedition.lcdui;
public class Image {
    Image() {}
    public static Image createImage(int width, int height) { return null; }
    public static Image createImage(byte[] data, int offset, int length) { return null; }
    public Graphics getGraphics() { return null; }
    public int getWidth() { return 0; }
    public int getHeight() { return 0; }
}
""",
    "javax/microedition/lcdui/Graphics.java": """// SPDX-License-Identifier: GPL-3.0-only
package javax.microedition.lcdui;
public class Graphics {
    public static final int TOP = 16;
    public static final int LEFT = 4;
    Graphics() {}
    public void setColor(int rgb) {}
    public void fillRect(int x, int y, int width, int height) {}
    public int getClipX() { return 0; }
    public int getClipY() { return 0; }
    public int getClipWidth() { return 0; }
    public int getClipHeight() { return 0; }
    public void clipRect(int x, int y, int width, int height) {}
    public void setClip(int x, int y, int width, int height) {}
    public void translate(int x, int y) {}
    public void drawRegion(Image src, int xSrc, int ySrc, int width, int height,
                           int transform, int xDest, int yDest, int anchor) {}
}
""",
}

MANIFEST = (
    "Manifest-Version: 1.0\r\n"
    "MIDlet-Name: ClasslibGameDemo\r\n"
    "MIDlet-Version: 1.0.0\r\n"
    "MIDlet-Vendor: Kilox\r\n"
    "MicroEdition-Configuration: CLDC-1.1\r\n"
    "MicroEdition-Profile: MIDP-2.0\r\n"
    "MIDlet-1: ClasslibGame, , ClasslibGameMidlet\r\n"
    "\r\n"
).encode("utf-8")


def main() -> int:
    with tempfile.TemporaryDirectory(prefix="kilox-classlib-fixtures-") as tmp:
        tmp_path = Path(tmp)
        stubs = tmp_path / "stubs"
        out_dir = tmp_path / "classes"
        stubs.mkdir()
        out_dir.mkdir()

        # Copy base stubs, then override/add MIDlet/Canvas/Image/Graphics stubs.
        for stub in STUBS_DIR.rglob("*.java"):
            rel = stub.relative_to(STUBS_DIR)
            dst = stubs / rel
            dst.parent.mkdir(parents=True, exist_ok=True)
            dst.write_bytes(stub.read_bytes())
        for rel, content in EXTRA_TEST_STUBS.items():
            dst = stubs / rel
            dst.parent.mkdir(parents=True, exist_ok=True)
            dst.write_text(content, encoding="utf-8")

        sources = [
            *sorted(stubs.rglob("*.java")),
            *sorted(CLASSLIB_SRC.rglob("*.java")),
            JAVA_DIR / "ClasslibCoreProof.java",
            JAVA_DIR / "ClasslibGameMidlet.java",
            JAVA_DIR / "ClasslibNokiaMidlet.java",
        ]
        cmd = [
            "javac",
            "-source",
            "8",
            "-target",
            "8",
            "-g:none",
            "-Xlint:-options",
            "-bootclasspath",
            str(out_dir),
            "-d",
            str(out_dir),
            *(str(s) for s in sources),
        ]
        proc = subprocess.run(cmd, capture_output=True, text=True)
        if proc.returncode != 0:
            sys.stderr.write(proc.stdout)
            sys.stderr.write(proc.stderr)
            return proc.returncode

        # 1. Core proof class (Runtime + Date)
        core_bytes = build_classlib.normalize_classfile(
            (out_dir / "ClasslibCoreProof.class").read_bytes(),
            "ClasslibCoreProof.class",
        )
        (FIXTURES_DIR / "compiled" / "ClasslibCoreProof.class").write_bytes(core_bytes)

        # 2. MIDlet JAR (TiledLayer + LayerManager)
        jar_path = FIXTURES_DIR / "classlib-game-48_0.jar"
        with ZipFile(jar_path, "w", allowZip64=False) as zf:
            entries = [
                ("META-INF/MANIFEST.MF", MANIFEST),
                (
                    "ClasslibGameMidlet.class",
                    build_classlib.normalize_classfile(
                        (out_dir / "ClasslibGameMidlet.class").read_bytes(),
                        "ClasslibGameMidlet.class",
                    ),
                ),
                (
                    "ClasslibGameMidlet$GameScene.class",
                    build_classlib.normalize_classfile(
                        (out_dir / "ClasslibGameMidlet$GameScene.class").read_bytes(),
                        "ClasslibGameMidlet$GameScene.class",
                    ),
                ),
            ]
            for name, payload in entries:
                info = ZipInfo(name, date_time=(1980, 1, 1, 0, 0, 0))
                info.create_system = 0
                zf.writestr(info, payload, compress_type=ZIP_STORED)

        # 3. Nokia UI + CLDC MIDlet JAR
        nokia_manifest = (
            "Manifest-Version: 1.0\r\n"
            "MIDlet-Name: ClasslibNokiaDemo\r\n"
            "MIDlet-Version: 1.0.0\r\n"
            "MIDlet-Vendor: Kilox\r\n"
            "MicroEdition-Configuration: CLDC-1.0\r\n"
            "MicroEdition-Profile: MIDP-1.0\r\n"
            "MIDlet-1: ClasslibNokia, , ClasslibNokiaMidlet\r\n"
            "\r\n"
        ).encode("utf-8")
        nokia_jar = FIXTURES_DIR / "classlib-nokia-48_0.jar"
        with ZipFile(nokia_jar, "w", allowZip64=False) as zf:
            nokia_entries = [
                ("META-INF/MANIFEST.MF", nokia_manifest),
                (
                    "ClasslibNokiaMidlet.class",
                    build_classlib.normalize_classfile(
                        (out_dir / "ClasslibNokiaMidlet.class").read_bytes(),
                        "ClasslibNokiaMidlet.class",
                    ),
                ),
                (
                    "ClasslibNokiaMidlet$NokiaScene.class",
                    build_classlib.normalize_classfile(
                        (out_dir / "ClasslibNokiaMidlet$NokiaScene.class").read_bytes(),
                        "ClasslibNokiaMidlet$NokiaScene.class",
                    ),
                ),
            ]
            for name, payload in nokia_entries:
                info = ZipInfo(name, date_time=(1980, 1, 1, 0, 0, 0))
                info.create_system = 0
                zf.writestr(info, payload, compress_type=ZIP_STORED)

    print("Generated ClasslibCoreProof.class, classlib-game-48_0.jar, and classlib-nokia-48_0.jar")
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
