// SPDX-License-Identifier: GPL-3.0-only
// Original compile-only MIDP API declaration; excluded from the fixture JAR.
package javax.microedition.lcdui;

public abstract class Item {
    protected Item(String label) {
    }

    public native String getLabel();

    public native void setLabel(String label);
}
