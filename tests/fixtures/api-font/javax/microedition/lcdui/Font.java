// SPDX-License-Identifier: GPL-3.0-only
// Original compile-only API declarations, excluded from fixtures.
package javax.microedition.lcdui;

public final class Font {
    public static final int FACE_SYSTEM = 0, FACE_MONOSPACE = 32, FACE_PROPORTIONAL = 64;
    public static final int STYLE_PLAIN = 0, STYLE_BOLD = 1, STYLE_ITALIC = 2, STYLE_UNDERLINED = 4;
    public static final int SIZE_MEDIUM = 0, SIZE_SMALL = 8, SIZE_LARGE = 16;
    public static final int FONT_STATIC_TEXT = 0, FONT_INPUT_TEXT = 1;
    private Font() {}
    public static native Font getDefaultFont();
    public static native Font getFont(int specifier);
    public static native Font getFont(int face, int style, int size);
    public native int getFace();
    public native int getStyle();
    public native int getSize();
    public native int getHeight();
    public native int getBaselinePosition();
    public native boolean isPlain();
    public native boolean isBold();
    public native boolean isItalic();
    public native boolean isUnderlined();
    public native int charWidth(char ch);
    public native int charsWidth(char[] text, int offset, int length);
    public native int stringWidth(String text);
    public native int substringWidth(String text, int offset, int length);
}
