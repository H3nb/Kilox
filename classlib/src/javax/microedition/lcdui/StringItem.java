// SPDX-License-Identifier: GPL-3.0-only
package javax.microedition.lcdui;

/**
 * Clean-room MIDP 2.0 (JSR-118) StringItem item.
 */
public class StringItem extends Item {
    String text;
    final int appearanceMode;
    Font font;

    public StringItem(String label, String text) {
        this(label, text, Item.PLAIN);
    }

    public StringItem(String label, String text, int appearanceMode) {
        if (appearanceMode != Item.PLAIN
                && appearanceMode != Item.HYPERLINK
                && appearanceMode != Item.BUTTON) {
            throw new IllegalArgumentException();
        }
        this.text = text;
        this.appearanceMode = appearanceMode;
        super.setLabel(label);
    }

    public String getText() {
        return this.text;
    }

    public void setText(String text) {
        this.text = text;
        LcduiBridge.notifyItemDirty(this);
    }

    public int getAppearanceMode() {
        return this.appearanceMode;
    }

    public void setFont(Font font) {
        this.font = font;
        LcduiBridge.notifyItemDirty(this);
    }

    public Font getFont() {
        return this.font;
    }

    public void setPreferredSize(int width, int height) {
        super.setPreferredSize(width, height);
    }
}
