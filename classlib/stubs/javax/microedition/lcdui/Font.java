// SPDX-License-Identifier: GPL-3.0-only
package javax.microedition.lcdui;

/** Compile-time stub matching Kilox VM's built-in javax.microedition.lcdui.Font. */
public final class Font {
    public static final int STYLE_PLAIN = 0;
    public static final int STYLE_BOLD = 1;
    public static final int STYLE_ITALIC = 2;
    public static final int STYLE_UNDERLINED = 4;

    public static final int SIZE_MEDIUM = 0;
    public static final int SIZE_SMALL = 8;
    public static final int SIZE_LARGE = 16;

    public static final int FACE_SYSTEM = 0;
    public static final int FACE_MONOSPACE = 32;
    public static final int FACE_PROPORTIONAL = 64;

    public static final int FONT_STATIC_TEXT = 0;
    public static final int FONT_INPUT_TEXT = 1;

    private Font() {}

    public static Font getDefaultFont() { return null; }
    public static Font getFont(int fontSpecifier) { return null; }
    public static Font getFont(int face, int style, int size) { return null; }
    public int getFace() { return 0; }
    public int getStyle() { return 0; }
    public int getSize() { return 0; }
    public boolean isPlain() { return true; }
    public boolean isBold() { return false; }
    public boolean isItalic() { return false; }
    public boolean isUnderlined() { return false; }
    public int getHeight() { return 16; }
    public int getBaselinePosition() { return 14; }
    public int charWidth(char ch) { return 8; }
    public int charsWidth(char[] ch, int offset, int length) { return 0; }
    public int stringWidth(String str) { return 0; }
    public int substringWidth(String str, int offset, int len) { return 0; }
}
