// SPDX-License-Identifier: GPL-3.0-only
import javax.microedition.lcdui.Canvas;
import javax.microedition.lcdui.Display;
import javax.microedition.lcdui.Font;
import javax.microedition.lcdui.Graphics;
import javax.microedition.lcdui.Image;
import javax.microedition.midlet.MIDlet;

public final class FontMidlet extends MIDlet {
    static int stage;
    static Image badge;
    static Graphics imageGraphics;

    protected void startApp() {
        badge = Image.createImage(32, 28);
        imageGraphics = badge.getGraphics();
        if (!configureImage(imageGraphics)) return;
        for (int i = 0; i < 66; i++) {
            byte[] temporary = new byte[1];
            temporary[0] = (byte)i;
        }
        if (imageGraphics.getFont().getHeight() != 12) return;
        stage = 1;
        Display.getDisplay(this).setCurrent(new FontCanvas());
    }

    private static boolean configureImage(Graphics graphics) {
        Font normal = Font.getDefaultFont();
        if (graphics.getFont() != normal || Font.getFont(Font.FONT_INPUT_TEXT) != normal
            || normal.getHeight() != 16 || normal.getBaselinePosition() != 14 || !normal.isPlain()
            || normal.charWidth('A') != 9 || normal.stringWidth("A\u4e00") != 25) return false;
        if (normal.charWidth('i') != 4 || normal.charWidth('W') != 12
            || normal.charWidth('\n') != normal.charWidth('\ufffd')) return false;
        Font font = Font.getFont(Font.FACE_MONOSPACE,
            Font.STYLE_BOLD | Font.STYLE_ITALIC | Font.STYLE_UNDERLINED, Font.SIZE_SMALL);
        if (font.getFace() != Font.FACE_MONOSPACE || font.getSize() != Font.SIZE_SMALL
            || font.getStyle() != 7 || !font.isBold() || !font.isItalic() || !font.isUnderlined()
            || font.charWidth('A') != 14 || font.charWidth('\u4e00') != 14
            || font.substringWidth("xA", 1, 1) != 14 || font.charsWidth(new char[] {'A'}, 0, 1) != 14)
            return false;
        try {
            font.substringWidth("x", 1, 1);
            return false;
        } catch (StringIndexOutOfBoundsException expected) {
        }
        try {
            graphics.drawChars(new char[0], 0, 1, 0, 0, 0);
            return false;
        } catch (ArrayIndexOutOfBoundsException expected) {
        }
        try {
            graphics.drawChar('x', 0, 0, Graphics.LEFT | Graphics.VCENTER);
            return false;
        } catch (IllegalArgumentException expected) {
        }
        graphics.setFont(font);
        graphics.setColor(0x123456);
        graphics.translate(3, 2);
        graphics.setClip(1, 0, 12, 23);
        graphics.drawSubstring("xAy", 1, 1, 1, 1, 0);
        return graphics.getFont() == font;
    }

    protected void pauseApp() {
        imageGraphics.setFont(null);
        if (imageGraphics.getFont() == Font.getDefaultFont()) stage = 4;
    }

    protected void destroyApp(boolean unconditional) {}
}

final class FontCanvas extends Canvas {
    public FontCanvas() { super(); }

    protected void paint(Graphics g) {
        g.setFont(Font.getFont(Font.FACE_PROPORTIONAL, Font.STYLE_UNDERLINED, Font.SIZE_MEDIUM));
        g.setColor(0x2468AC);
        FontMidlet.stage = 2;
        g.drawString("AB", 10, 18, Graphics.LEFT | Graphics.BASELINE);
        g.drawChars(new char[] {'Z', 'X'}, 1, 1, 38, 20, Graphics.RIGHT | Graphics.TOP);
        g.drawChar('A', 1, 19, 0);
        FontMidlet.stage = 3;
    }
}
