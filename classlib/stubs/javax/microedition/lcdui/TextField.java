// SPDX-License-Identifier: GPL-3.0-only
package javax.microedition.lcdui;

/** Compile-time stub matching Kilox VM's built-in javax.microedition.lcdui.TextField. */
public class TextField extends Item {
    public static final int ANY = 0;
    public static final int EMAILADDR = 1;
    public static final int NUMERIC = 2;
    public static final int PHONENUMBER = 3;
    public static final int URL = 4;
    public static final int DECIMAL = 5;
    public static final int CONSTRAINT_MASK = 0xFFFF;
    public static final int PASSWORD = 0x10000;
    public static final int UNEDITABLE = 0x20000;
    public static final int SENSITIVE = 0x40000;
    public static final int NON_PREDICTIVE = 0x80000;
    public static final int INITIAL_CAPS_WORD = 0x100000;
    public static final int INITIAL_CAPS_SENTENCE = 0x200000;

    public TextField(String label, String text, int maxSize, int constraints) {}
    public void delete(int offset, int length) {}
    public void insert(String src, int position) {}
    public void insert(char[] data, int offset, int length, int position) {}
}
