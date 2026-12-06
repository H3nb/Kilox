// SPDX-License-Identifier: GPL-3.0-only
package javax.microedition.lcdui;

/** Clean-room MIDP 2.0 ImageItem implementation. */
public class ImageItem extends Item {
    public static final int LAYOUT_DEFAULT = 0;
    public static final int LAYOUT_LEFT = 1;
    public static final int LAYOUT_RIGHT = 2;
    public static final int LAYOUT_CENTER = 3;
    public static final int LAYOUT_NEWLINE_BEFORE = 256;
    public static final int LAYOUT_NEWLINE_AFTER = 512;

    private Image image;
    private String altText;
    private int layout;
    private final int appearanceMode;

    public ImageItem(String label, Image img, int layout, String altText) {
        this(label, img, layout, altText, Item.PLAIN);
    }

    public ImageItem(String label, Image img, int layout, String altText, int appearanceMode) {
        super();
        if (appearanceMode < Item.PLAIN || appearanceMode > Item.BUTTON) {
            throw new IllegalArgumentException();
        }
        if ((layout & ~0x7F33) != 0) {
            throw new IllegalArgumentException();
        }
        this.image = img;
        this.altText = altText;
        this.layout = layout;
        this.appearanceMode = appearanceMode;
        setLabel(label);
    }

    public Image getImage() {
        return this.image;
    }

    public void setImage(Image img) {
        this.image = img;
        LcduiBridge.notifyItemDirty(this);
    }

    public String getAltText() {
        return this.altText;
    }

    public void setAltText(String text) {
        this.altText = text;
        LcduiBridge.notifyItemDirty(this);
    }

    public int getLayout() {
        return this.layout;
    }

    public void setLayout(int layout) {
        if ((layout & ~0x7F33) != 0) {
            throw new IllegalArgumentException();
        }
        this.layout = layout;
    }

    public int getAppearanceMode() {
        return this.appearanceMode;
    }
}
