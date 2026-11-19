// SPDX-License-Identifier: GPL-3.0-only
// Original compile-only MIDP API declaration; excluded from fixture JARs.
package javax.microedition.lcdui;

public class TextField extends Item {
    public static final int ANY = 0;
    public static final int NUMERIC = 2;
    public static final int PASSWORD = 0x10000;
    public static final int UNEDITABLE = 0x20000;

    public TextField(String label, String text, int maxSize, int constraints) {
        super(label);
    }

    public native String getString();

    public native void setString(String text);

    public native int getMaxSize();

    public native int setMaxSize(int maxSize);

    public native int getConstraints();

    public native void setConstraints(int constraints);

    public native int size();
}
