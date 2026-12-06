// SPDX-License-Identifier: GPL-3.0-only
package javax.microedition.lcdui;

/** Clean-room MIDP 2.0 Spacer implementation. */
public class Spacer extends Item {
    private int minWidth;
    private int minHeight;

    public Spacer(int minWidth, int minHeight) {
        super();
        if (minWidth < 0 || minHeight < 0) {
            throw new IllegalArgumentException();
        }
        this.minWidth = minWidth;
        this.minHeight = minHeight;
        LcduiBridge.notifyItemDirty(this);
    }

    public void setMinimumSize(int minWidth, int minHeight) {
        if (minWidth < 0 || minHeight < 0) {
            throw new IllegalArgumentException();
        }
        this.minWidth = minWidth;
        this.minHeight = minHeight;
        LcduiBridge.notifyItemDirty(this);
    }

    public void setLabel(String label) {
        throw new IllegalStateException();
    }

    public void addCommand(Command cmd) {
        throw new IllegalStateException();
    }

    public void setDefaultCommand(Command cmd) {
        throw new IllegalStateException();
    }
}
