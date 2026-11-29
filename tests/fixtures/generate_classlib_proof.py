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
    public boolean isShown() { return false; }
    public String getTitle() { return null; }
    public void setTitle(String s) {}
    public Ticker getTicker() { return null; }
    public void setTicker(Ticker ticker) {}
    public void addCommand(Command cmd) {}
    public void removeCommand(Command cmd) {}
    public void setCommandListener(CommandListener l) {}
}
""",
    "javax/microedition/lcdui/Canvas.java": """// SPDX-License-Identifier: GPL-3.0-only
package javax.microedition.lcdui;
public abstract class Canvas extends Displayable {
    public static final int UP = 1;
    public static final int LEFT = 2;
    public static final int RIGHT = 5;
    public static final int DOWN = 6;
    public static final int FIRE = 8;
    protected Canvas() {}
    public void setFullScreenMode(boolean mode) {}
    public String getKeyName(int keyCode) { return ""; }
    protected abstract void paint(Graphics g);
    protected void keyPressed(int keyCode) {}
    public final void repaint() {}
    public final void serviceRepaints() {}
}
""",
    "javax/microedition/lcdui/Command.java": """// SPDX-License-Identifier: GPL-3.0-only
package javax.microedition.lcdui;
public class Command {
    public static final int SCREEN = 1;
    public static final int BACK = 2;
    public static final int CANCEL = 3;
    public static final int OK = 4;
    public Command(String label, int commandType, int priority) {}
}
""",
    "javax/microedition/lcdui/Form.java": """// SPDX-License-Identifier: GPL-3.0-only
package javax.microedition.lcdui;
public class Form extends Screen {
    public Form(String title) {}
    public int append(Item item) { return 0; }
    public int append(String text) { return 0; }
    public int append(Image img) { return 0; }
    public Item get(int itemNum) { return null; }
    public int size() { return 0; }
}
""",
    "javax/microedition/lcdui/StringItem.java": """// SPDX-License-Identifier: GPL-3.0-only
package javax.microedition.lcdui;
public class StringItem extends Item {
    public StringItem(String label, String text) {}
    public StringItem(String label, String text, int appearanceMode) {}
    public String getText() { return null; }
    public void setText(String text) {}
    public int getAppearanceMode() { return 0; }
}
""",
    "javax/microedition/lcdui/AlertType.java": """// SPDX-License-Identifier: GPL-3.0-only
package javax.microedition.lcdui;
public class AlertType {
    public static final AlertType INFO = new AlertType();
    public static final AlertType WARNING = new AlertType();
    public static final AlertType ERROR = new AlertType();
    public static final AlertType ALARM = new AlertType();
    public static final AlertType CONFIRMATION = new AlertType();
    protected AlertType() {}
    public boolean playSound(Display display) { return true; }
}
""",
    "javax/microedition/lcdui/game/Sprite.java": """// SPDX-License-Identifier: GPL-3.0-only
package javax.microedition.lcdui.game;
import javax.microedition.lcdui.Graphics;
import javax.microedition.lcdui.Image;
public class Sprite extends Layer {
    public Sprite(Image image) {}
    public Sprite(Image image, int frameWidth, int frameHeight) {}
    public Sprite(Sprite s) {}
    public void setImage(Image img, int frameWidth, int frameHeight) {}
    public int getRawFrameCount() { return 0; }
    public int getFrame() { return 0; }
    public void setFrame(int sequenceIndex) {}
    public int getFrameSequenceLength() { return 0; }
    public void setFrameSequence(int[] sequence) {}
    public void paint(Graphics g) {}
}
""",
    "java/util/Timer.java": """// SPDX-License-Identifier: GPL-3.0-only
package java.util;
public class Timer {
    public Timer() {}
    public void schedule(TimerTask task, long delay) {}
    public void cancel() {}
}
""",
    "java/util/TimerTask.java": """// SPDX-License-Identifier: GPL-3.0-only
package java.util;
public abstract class TimerTask implements Runnable {
    protected TimerTask() {}
    public abstract void run();
    public boolean cancel() { return false; }
}
""",
    "javax/microedition/io/ConnectionNotFoundException.java": """// SPDX-License-Identifier: GPL-3.0-only
package javax.microedition.io;
import java.io.IOException;
public class ConnectionNotFoundException extends IOException {
    public ConnectionNotFoundException() {}
    public ConnectionNotFoundException(String s) { super(s); }
}
""",
    "javax/microedition/io/Connector.java": """// SPDX-License-Identifier: GPL-3.0-only
package javax.microedition.io;
import java.io.DataInputStream;
import java.io.DataOutputStream;
import java.io.IOException;
import java.io.InputStream;
import java.io.OutputStream;
public class Connector {
    public static final int READ = 1;
    public static final int WRITE = 2;
    public static final int READ_WRITE = 3;
    public static Connection open(String name) throws IOException { return null; }
    public static InputStream openInputStream(String name) throws IOException { return null; }
    public static DataInputStream openDataInputStream(String name) throws IOException { return null; }
    public static OutputStream openOutputStream(String name) throws IOException { return null; }
    public static DataOutputStream openDataOutputStream(String name) throws IOException { return null; }
}
""",
    "java/io/ByteArrayOutputStream.java": """// SPDX-License-Identifier: GPL-3.0-only
package java.io;
public class ByteArrayOutputStream extends OutputStream {
    public ByteArrayOutputStream() {}
    public void write(int b) {}
    public byte[] toByteArray() { return null; }
}
""",
    "javax/microedition/lcdui/Display.java": """// SPDX-License-Identifier: GPL-3.0-only
package javax.microedition.lcdui;
import javax.microedition.midlet.MIDlet;
public class Display {
    Display() {}
    public static Display getDisplay(MIDlet m) { return null; }
    public void setCurrent(Displayable next) {}
    public boolean vibrate(int duration) { return false; }
    public boolean flashBacklight(int duration) { return false; }
    public void callSerially(Runnable r) {}
    public boolean isColor() { return true; }
    public int numColors() { return 0; }
    public int numAlphaLevels() { return 0; }
}
""",
    "javax/microedition/rms/RecordStore.java": """// SPDX-License-Identifier: GPL-3.0-only
package javax.microedition.rms;
public class RecordStore {
    RecordStore() {}
    public static RecordStore openRecordStore(String name, boolean createIfNecessary) throws Exception { return null; }
    public static RecordStore openRecordStore(String name, boolean createIfNecessary, int authmode, boolean writable) throws Exception { return null; }
    public static String[] listRecordStores() { return null; }
    public void closeRecordStore() throws Exception {}
    public int addRecord(byte[] data, int offset, int numBytes) throws Exception { return 0; }
    public int getNextRecordID() throws Exception { return 0; }
    public int getSizeAvailable() throws Exception { return 0; }
    public int getSize() throws Exception { return 0; }
    public int getVersion() throws Exception { return 0; }
    public long getLastModified() throws Exception { return 0L; }
    public String getName() throws Exception { return null; }
}
""",
    "com/nokia/mid/ui/DeviceControl.java": """// SPDX-License-Identifier: GPL-3.0-only
package com.nokia.mid.ui;
public class DeviceControl {
    public static void setLights(int num, int level) {}
    public static void flashLights(long duration) {}
    public static void startVibra(int freq, long duration) {}
    public static void stopVibra() {}
}
""",
    "java/util/Enumeration.java": """// SPDX-License-Identifier: GPL-3.0-only
package java.util;
public interface Enumeration {
    boolean hasMoreElements();
    Object nextElement();
}
""",
    "java/util/Hashtable.java": """// SPDX-License-Identifier: GPL-3.0-only
package java.util;
public class Hashtable {
    public Hashtable() {}
    public synchronized Object put(Object key, Object value) { return null; }
    public synchronized Enumeration keys() { return null; }
    public synchronized Enumeration elements() { return null; }
}
""",
    "java/io/PrintStream.java": """// SPDX-License-Identifier: GPL-3.0-only
package java.io;
public class PrintStream {
    public void println(Object x) {}
    public void println(String x) {}
}
""",
    "java/lang/Runnable.java": """// SPDX-License-Identifier: GPL-3.0-only
package java.lang;
public interface Runnable {
    void run();
}
""",
    "java/lang/Thread.java": """// SPDX-License-Identifier: GPL-3.0-only
package java.lang;
public class Thread implements Runnable {
    public Thread() {}
    public Thread(String name) {}
    public Thread(Runnable target, String name) {}
    public void start() {}
    public void run() {}
    public final void join() throws InterruptedException {}
    public static int activeCount() { return 0; }
}
""",
    "java/io/InputStream.java": """// SPDX-License-Identifier: GPL-3.0-only
package java.io;
public abstract class InputStream {
    public abstract int read() throws IOException;
    public int read(byte[] b) throws IOException { return 0; }
    public int read(byte[] b, int off, int len) throws IOException { return 0; }
    public void close() throws IOException {}
}
""",
    "java/io/ByteArrayInputStream.java": """// SPDX-License-Identifier: GPL-3.0-only
package java.io;
public class ByteArrayInputStream extends InputStream {
    public ByteArrayInputStream(byte[] buf) {}
    public int read() { return -1; }
}
""",
    "java/io/Reader.java": """// SPDX-License-Identifier: GPL-3.0-only
package java.io;
public abstract class Reader {
    public int read() throws IOException { return -1; }
    public abstract int read(char[] cbuf, int off, int len) throws IOException;
    public abstract void close() throws IOException;
}
""",
    "java/io/InputStreamReader.java": """// SPDX-License-Identifier: GPL-3.0-only
package java.io;
public class InputStreamReader extends Reader {
    public InputStreamReader(InputStream in) {}
    public InputStreamReader(InputStream in, String enc) throws UnsupportedEncodingException {}
    public int read(char[] cbuf, int off, int len) throws IOException { return -1; }
    public boolean ready() throws IOException { return false; }
    public void close() throws IOException {}
}
""",
    "javax/microedition/io/HttpConnection.java": """// SPDX-License-Identifier: GPL-3.0-only
package javax.microedition.io;
import java.io.IOException;
public interface HttpConnection {
    void close() throws IOException;
}
""",
    "java/lang/IllegalMonitorStateException.java": """// SPDX-License-Identifier: GPL-3.0-only
package java.lang;
public class IllegalMonitorStateException extends RuntimeException {
    public IllegalMonitorStateException() {}
}
""",
    "java/lang/InterruptedException.java": """// SPDX-License-Identifier: GPL-3.0-only
package java.lang;
public class InterruptedException extends Exception {
    public InterruptedException() {}
}
""",
    "java/lang/Object.java": """// SPDX-License-Identifier: GPL-3.0-only
package java.lang;
public class Object {
    public Object() {}
    public boolean equals(Object obj) { return this == obj; }
    public int hashCode() { return 0; }
    public String toString() { return ""; }
    public final void wait() throws InterruptedException {}
    public final void wait(long timeout) throws InterruptedException {}
    public final void notify() {}
    public final void notifyAll() {}
}
""",
    "java/lang/Throwable.java": """// SPDX-License-Identifier: GPL-3.0-only
package java.lang;
public class Throwable {
    public Throwable() {}
    public Throwable(String message) {}
    public String getMessage() { return null; }
}
""",
    "java/lang/Exception.java": """// SPDX-License-Identifier: GPL-3.0-only
package java.lang;
public class Exception extends Throwable {
    public Exception() {}
    public Exception(String message) {}
}
""",
    "java/lang/RuntimeException.java": """// SPDX-License-Identifier: GPL-3.0-only
package java.lang;
public class RuntimeException extends Exception {
    public RuntimeException() {}
    public RuntimeException(String message) {}
}
""",
    "java/lang/NullPointerException.java": """// SPDX-License-Identifier: GPL-3.0-only
package java.lang;
public class NullPointerException extends RuntimeException {
    public NullPointerException() {}
    public NullPointerException(String message) {}
}
""",
    "java/lang/NumberFormatException.java": """// SPDX-License-Identifier: GPL-3.0-only
package java.lang;
public class NumberFormatException extends IllegalArgumentException {
    public NumberFormatException() {}
    public NumberFormatException(String message) {}
}
""",
    "java/lang/String.java": """// SPDX-License-Identifier: GPL-3.0-only
package java.lang;
import java.io.UnsupportedEncodingException;
public final class String {
    public String() {}
    public String(char[] value, int offset, int count) {}
    public String(byte[] bytes, String enc) throws UnsupportedEncodingException {}
    public String(byte[] bytes, int off, int len, String enc) throws UnsupportedEncodingException {}
    public int length() { return 0; }
    public char charAt(int index) { return 0; }
    public void getChars(int srcBegin, int srcEnd, char[] dst, int dstBegin) {}
    public String substring(int beginIndex) { return ""; }
    public String substring(int beginIndex, int endIndex) { return ""; }
    public boolean startsWith(String prefix) { return false; }
    public byte[] getBytes(String enc) throws UnsupportedEncodingException { return null; }
}
""",
    "java/lang/StringBuffer.java": """// SPDX-License-Identifier: GPL-3.0-only
package java.lang;
public final class StringBuffer {
    public StringBuffer() {}
    public StringBuffer(int capacity) {}
    public StringBuffer(String str) {}
    public StringBuffer append(String s) { return this; }
    public StringBuffer append(char c) { return this; }
    public StringBuffer append(int i) { return this; }
    public StringBuffer append(float f) { return this; }
    public StringBuffer append(double d) { return this; }
    public StringBuffer insert(int offset, int i) { return this; }
    public StringBuffer insert(int offset, Object obj) { return this; }
    public StringBuffer insert(int offset, boolean b) { return this; }
    public StringBuffer reverse() { return this; }
    public String toString() { return ""; }
}
""",
    "java/lang/ArrayIndexOutOfBoundsException.java": """// SPDX-License-Identifier: GPL-3.0-only
package java.lang;
public class ArrayIndexOutOfBoundsException extends IndexOutOfBoundsException {
    public ArrayIndexOutOfBoundsException() {}
    public ArrayIndexOutOfBoundsException(int index) {}
    public ArrayIndexOutOfBoundsException(String s) { super(s); }
}
""",
    "java/lang/System.java": """// SPDX-License-Identifier: GPL-3.0-only
package java.lang;
import java.io.PrintStream;
public final class System {
    public static final PrintStream out = null;
    public static final PrintStream err = null;
    public static long currentTimeMillis() { return 0L; }
    public static void arraycopy(Object src, int srcPos, Object dest, int destPos, int length) {}
    public static void gc() {}
    public static void exit(int status) {}
}
""",
    "javax/microedition/lcdui/Image.java": """// SPDX-License-Identifier: GPL-3.0-only
package javax.microedition.lcdui;
public class Image {
    Image() {}
    public static Image createImage(int width, int height) { return null; }
    public static Image createImage(Image source) { return null; }
    public static Image createImage(byte[] data, int offset, int length) { return null; }
    public Graphics getGraphics() { return null; }
    public int getWidth() { return 0; }
    public int getHeight() { return 0; }
    public boolean isMutable() { return false; }
}
""",
    "javax/microedition/lcdui/Graphics.java": """// SPDX-License-Identifier: GPL-3.0-only
package javax.microedition.lcdui;
public class Graphics {
    public static final int TOP = 16;
    public static final int LEFT = 4;
    Graphics() {}
    public void setColor(int rgb) {}
    public void setColor(int r, int g, int b) {}
    public void setGrayScale(int value) {}
    public int getGrayScale() { return 0; }
    public int getDisplayColor(int color) { return color; }
    public void fillRect(int x, int y, int width, int height) {}
    public void drawImage(Image img, int x, int y, int anchor) {}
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
            JAVA_DIR / "ClasslibCompatMidlet.java",
            JAVA_DIR / "ClasslibLcduiIoMidlet.java",
            JAVA_DIR / "ClasslibRuntimeFixesMidlet.java",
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

        # 4. Extended CLDC/MIDP compatibility proof MIDlet JAR
        compat_manifest = (
            "Manifest-Version: 1.0\r\n"
            "MIDlet-Name: ClasslibCompatDemo\r\n"
            "MIDlet-Version: 1.0.0\r\n"
            "MIDlet-Vendor: Kilox\r\n"
            "MicroEdition-Configuration: CLDC-1.1\r\n"
            "MicroEdition-Profile: MIDP-2.0\r\n"
            "MIDlet-1: ClasslibCompat, , ClasslibCompatMidlet\r\n"
            "\r\n"
        ).encode("utf-8")
        compat_jar = FIXTURES_DIR / "classlib-compat-48_0.jar"
        with ZipFile(compat_jar, "w", allowZip64=False) as zf:
            compat_entries = [
                ("META-INF/MANIFEST.MF", compat_manifest),
                *(
                    (
                        cls.name,
                        build_classlib.normalize_classfile(cls.read_bytes(), cls.name),
                    )
                    for cls in sorted(out_dir.glob("ClasslibCompatMidlet*.class"))
                ),
            ]
            for name, payload in compat_entries:
                info = ZipInfo(name, date_time=(1980, 1, 1, 0, 0, 0))
                info.create_system = 0
                zf.writestr(info, payload, compress_type=ZIP_STORED)

        # 5. LCDUI Screen/Item & charset I/O compatibility proof MIDlet JAR
        lcdui_io_manifest = (
            "Manifest-Version: 1.0\r\n"
            "MIDlet-Name: ClasslibLcduiIoDemo\r\n"
            "MIDlet-Version: 1.0.0\r\n"
            "MIDlet-Vendor: Kilox\r\n"
            "MicroEdition-Configuration: CLDC-1.1\r\n"
            "MicroEdition-Profile: MIDP-2.0\r\n"
            "MIDlet-1: ClasslibLcduiIo, , ClasslibLcduiIoMidlet\r\n"
            "\r\n"
        ).encode("utf-8")
        lcdui_io_jar = FIXTURES_DIR / "classlib-lcdui-io-48_0.jar"
        with ZipFile(lcdui_io_jar, "w", allowZip64=False) as zf:
            lcdui_io_entries = [
                ("META-INF/MANIFEST.MF", lcdui_io_manifest),
                *(
                    (
                        cls.name,
                        build_classlib.normalize_classfile(cls.read_bytes(), cls.name),
                    )
                    for cls in sorted(out_dir.glob("ClasslibLcduiIoMidlet*.class"))
                ),
            ]
            for name, payload in lcdui_io_entries:
                info = ZipInfo(name, date_time=(1980, 1, 1, 0, 0, 0))
                info.create_system = 0
                zf.writestr(info, payload, compress_type=ZIP_STORED)

        # 6. Runtime fixes & extended CLDC/MIDP/WMA/MMAPI compatibility proof MIDlet JAR
        runtime_fixes_manifest = (
            "Manifest-Version: 1.0\r\n"
            "MIDlet-Name: ClasslibRuntimeFixesDemo\r\n"
            "MIDlet-Version: 1.0.0\r\n"
            "MIDlet-Vendor: Kilox\r\n"
            "MicroEdition-Configuration: CLDC-1.1\r\n"
            "MicroEdition-Profile: MIDP-2.0\r\n"
            "MIDlet-1: ClasslibRuntimeFixes, , ClasslibRuntimeFixesMidlet\r\n"
            "\r\n"
        ).encode("utf-8")
        runtime_fixes_jar = FIXTURES_DIR / "classlib-runtime-fixes-48_0.jar"
        with ZipFile(runtime_fixes_jar, "w", allowZip64=False) as zf:
            runtime_fixes_entries = [
                ("META-INF/MANIFEST.MF", runtime_fixes_manifest),
                *(
                    (
                        cls.name,
                        build_classlib.normalize_classfile(cls.read_bytes(), cls.name),
                    )
                    for cls in sorted(out_dir.glob("ClasslibRuntimeFixesMidlet*.class"))
                ),
            ]
            for name, payload in runtime_fixes_entries:
                info = ZipInfo(name, date_time=(1980, 1, 1, 0, 0, 0))
                info.create_system = 0
                zf.writestr(info, payload, compress_type=ZIP_STORED)

    print(
        "Generated ClasslibCoreProof.class, classlib-game-48_0.jar, classlib-nokia-48_0.jar, "
        "classlib-compat-48_0.jar, classlib-lcdui-io-48_0.jar, and classlib-runtime-fixes-48_0.jar"
    )
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
