// SPDX-License-Identifier: GPL-3.0-only
package javax.microedition.m3g;

/** Clean-room JSR-184 M3G 1.1 Sprite3D camera-facing billboard node. */
public class Sprite3D extends Node {
    private final boolean scaled;
    private Image2D image;
    private Appearance appearance;
    private int cropX;
    private int cropY;
    private int cropWidth;
    private int cropHeight;

    public Sprite3D(boolean scaled, Image2D image, Appearance appearance) {
        if (image == null) {
            throw new NullPointerException();
        }
        this.scaled = scaled;
        this.image = image;
        this.appearance = appearance;
        this.cropX = 0;
        this.cropY = 0;
        this.cropWidth = image.getWidth();
        this.cropHeight = image.getHeight();
    }

    Object3D duplicateImpl() {
        Sprite3D copy = new Sprite3D(scaled, image, appearance);
        copyNodeTo(copy);
        copy.cropX = this.cropX;
        copy.cropY = this.cropY;
        copy.cropWidth = this.cropWidth;
        copy.cropHeight = this.cropHeight;
        return copy;
    }

    public int getReferences(Object3D[] references) {
        int count = 0;
        if (image != null) {
            if (references != null) references[count] = image;
            count++;
        }
        if (appearance != null) {
            if (references != null) references[count] = appearance;
            count++;
        }
        return count;
    }

    public boolean isScaled() {
        return scaled;
    }

    public void setAppearance(Appearance appearance) {
        this.appearance = appearance;
    }

    public Appearance getAppearance() {
        return appearance;
    }

    public void setImage(Image2D image) {
        if (image == null) {
            throw new NullPointerException();
        }
        this.image = image;
        this.cropX = 0;
        this.cropY = 0;
        this.cropWidth = image.getWidth();
        this.cropHeight = image.getHeight();
    }

    public Image2D getImage() {
        return image;
    }

    public void setCrop(int cropX, int cropY, int width, int height) {
        this.cropX = cropX;
        this.cropY = cropY;
        this.cropWidth = width;
        this.cropHeight = height;
    }

    public int getCropX() {
        return cropX;
    }

    public int getCropY() {
        return cropY;
    }

    public int getCropWidth() {
        return cropWidth;
    }

    public int getCropHeight() {
        return cropHeight;
    }
}
