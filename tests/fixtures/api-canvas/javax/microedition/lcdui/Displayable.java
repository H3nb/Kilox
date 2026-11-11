// SPDX-License-Identifier: GPL-3.0-only
// Original compile-only API declarations; excluded from fixture JARs.
package javax.microedition.lcdui;

public abstract class Displayable {
    Displayable() {
    }

    public native int getWidth();
    public native int getHeight();
    public native boolean isShown();

    protected void sizeChanged(int width, int height) {
    }
}
