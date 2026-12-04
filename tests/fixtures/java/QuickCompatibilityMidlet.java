// SPDX-License-Identifier: GPL-3.0-only
import com.motorola.funlight.FunLight;
import com.motorola.funlight.Region;
import com.motorola.multimedia.Lighting;
import com.motorola.multimedia.Vibrator;
import java.io.ByteArrayInputStream;
import java.io.ByteArrayOutputStream;
import java.io.InputStreamReader;
import java.io.OutputStreamWriter;
import javax.microedition.lcdui.Canvas;
import javax.microedition.lcdui.Display;
import javax.microedition.lcdui.Graphics;
import javax.microedition.midlet.MIDlet;

public final class QuickCompatibilityMidlet extends MIDlet {
    static int windows1252, windows1251, shiftJis, gbk, malformed, vendor;
    static int permission, unsupported, nullPermission, repeats, pointer, eventOrder;

    protected void startApp() {
        permission = checkPermission("javax.microedition.io.Connector.http");
        unsupported = checkPermission("javax.microedition.io.Connector.https");
        nullPermission = checkPermission(null);
        ProbeCanvas canvas = new ProbeCanvas();
        repeats = canvas.hasRepeatEvents() ? 1 : 0;
        pointer = canvas.hasPointerEvents() ? 1 : 0;
        Display.getDisplay(this).setCurrent(canvas);

        try {
            byte[] c1 = new byte[32];
            for (int i = 0; i < c1.length; i++) c1[i] = (byte) (0x80 + i);
            String symbols = "\u20ac\u0081\u201a\u0192\u201e\u2026\u2020\u2021"
                + "\u02c6\u2030\u0160\u2039\u0152\u008d\u017d\u008f"
                + "\u0090\u2018\u2019\u201c\u201d\u2022\u2013\u2014"
                + "\u02dc\u2122\u0161\u203a\u0153\u009d\u017e\u0178";
            windows1252 = exact(c1, symbols, "CP1252")
                && exact(c1, symbols, "WINDOWS-1252")
                && exact(c1, symbols, " cp1252 ")
                && new String(c1, "ISO-8859-1").charAt(0) == 0x80 ? 1 : 0;

            byte[] russian = { (byte) 0xc6, (byte) 0xff, (byte) 0x88 };
            windows1251 = exact(russian, "\u0416\u044f\u20ac", "Windows-1251")
                && exact(russian, "\u0416\u044f\u20ac", "CP1251") ? 1 : 0;
            byte[] japanese = { 0, (byte) 0x93, (byte) 0xfa, (byte) 0x96, 0x7b, (byte) 0xa6 };
            String text = "\u0000\u65e5\u672c\uff66";
            shiftJis = exact(japanese, text, "Shift_JIS") && exact(japanese, text, "SJIS")
                && exact(japanese, text, "MS932") && exact(japanese, text, "SHIFT-JIS") ? 1 : 0;
            byte[] chinese = { (byte) 0xd6, (byte) 0xd0, (byte) 0xb9, (byte) 0xfa };
            gbk = exact(chinese, "\u4e2d\u56fd", "GBK")
                && exact(chinese, "\u4e2d\u56fd", "GB2312") ? 1 : 0;
            malformed = decode(new byte[] { (byte) 0x81, 0x20, (byte) 0x82 }, "\ufffd \ufffd", "SJIS")
                && decode(new byte[] { (byte) 0x81, 0x30, (byte) 0x81, 0x21 }, "\ufffd0\ufffd!", "GBK")
                && decode(new byte[] { (byte) 0x90, 0x30, (byte) 0x81, 0x30 }, "\ud800\udc00", "GBK")
                && bytesEqual(new byte[] { '?' }, "\ud800\udc00".getBytes("CP1252"))
                && bytesEqual(new byte[] { '?' }, written("\ud800\udc00", "GBK")) ? 1 : 0;
        } catch (java.io.IOException failure) {
            throw new RuntimeException(failure.toString());
        }

        try {
            Class.forName("com.motorola.funlight.FunLight");
            Class.forName("com.motorola.funlight.Region");
            Class.forName("com.motorola.multimedia.Lighting");
            Class.forName("com.motorola.multimedia.Vibrator");
            Lighting.backlightOn();
            Lighting.backlightOff();
            Vibrator.vibratorOn();
            Vibrator.setVibrateTone(1);
            Vibrator.vibrateFor(10);
            Vibrator.vibratePeriodically(2000);
            Vibrator.vibratePeriodically(10, 2000);
            Vibrator.vibratorOff();
            Region missing = FunLight.getRegion(999);
            missing.releaseControl();
            FunLight.releaseControl();
            vendor = FunLight.getRegions() == null && FunLight.getRegionsIDs() == null
                && FunLight.getControl() == 1 && FunLight.setColor(FunLight.GREEN) == 1
                && missing.getID() == 0 && missing.getColor() == 0 && missing.getControl() == 1
                && missing.setColor((byte) 1, (byte) 2, (byte) 3) == 1 ? 1 : 0;
        } catch (ClassNotFoundException failure) {
            throw new RuntimeException(failure.toString());
        }
    }

    private static boolean exact(byte[] input, String text, String encoding) throws java.io.IOException {
        return decode(input, text, encoding)
            && bytesEqual(input, text.getBytes(encoding))
            && bytesEqual(input, written(text, encoding));
    }

    private static boolean decode(byte[] input, String text, String encoding) throws java.io.IOException {
        if (!text.equals(new String(input, encoding))) return false;
        byte[] padded = new byte[input.length + 2];
        System.arraycopy(input, 0, padded, 1, input.length);
        if (!text.equals(new String(padded, 1, input.length, encoding))) return false;
        InputStreamReader reader = new InputStreamReader(new ByteArrayInputStream(input), encoding);
        char[] chars = new char[text.length()];
        chars[0] = (char) reader.read();
        if (chars.length > 1 && !reader.ready()) return false;
        for (int offset = 1; offset < chars.length;) {
            int count = reader.read(chars, offset, chars.length - offset);
            if (count <= 0) return false;
            offset += count;
        }
        if (reader.ready()) return false;
        int end = reader.read();
        reader.close();
        return end == -1 && text.equals(new String(chars));
    }

    private static byte[] written(String text, String encoding) throws java.io.IOException {
        ByteArrayOutputStream out = new ByteArrayOutputStream();
        OutputStreamWriter writer = new OutputStreamWriter(out, encoding);
        writer.write(text.charAt(0));
        writer.flush();
        writer.write(text, 1, text.length() - 1);
        writer.close();
        return out.toByteArray();
    }

    private static boolean bytesEqual(byte[] first, byte[] second) {
        if (first.length != second.length) return false;
        for (int i = 0; i < first.length; i++) if (first[i] != second[i]) return false;
        return true;
    }

    protected void pauseApp() {}
    protected void destroyApp(boolean unconditional) {}

    static final class ProbeCanvas extends Canvas {
        protected void paint(Graphics graphics) {}
        protected void keyPressed(int code) { if (code == 53) eventOrder = eventOrder * 10 + 1; }
        protected void keyRepeated(int code) { if (code == 53) eventOrder = eventOrder * 10 + 2; }
        protected void keyReleased(int code) { if (code == 53) eventOrder = eventOrder * 10 + 3; }
    }
}
