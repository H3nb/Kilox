// SPDX-License-Identifier: GPL-3.0-only
package javax.microedition.m3g;

/** Clean-room JSR-184 M3G 1.1 Sprite3D camera-facing billboard node. */
public class Sprite3D extends Node {
    static final int MAX_CROP_DIMENSION = 1024;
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
        this.appearance = appearance;
        resetImage(image);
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
        resetImage(image);
    }

    private void resetImage(Image2D image) {
        this.image = image;
        this.cropX = 0;
        this.cropY = 0;
        this.cropWidth = Math.min(image.getWidth(), MAX_CROP_DIMENSION);
        this.cropHeight = Math.min(image.getHeight(), MAX_CROP_DIMENSION);
    }

    public Image2D getImage() {
        return image;
    }

    void applyAnimatedProperty(int property, float[] values) {
        if (property != AnimationTrack.CROP) {
            super.applyAnimatedProperty(property, values);
            return;
        }
        cropX = (int) Math.floor(values[0] + 0.5);
        cropY = (int) Math.floor(values[1] + 0.5);
        if (values.length == 4) {
            cropWidth = cropSize(values[2]);
            cropHeight = cropSize(values[3]);
        }
    }

    private static int cropSize(float value) {
        int size = (int) Math.floor(value + 0.5);
        return Math.max(-MAX_CROP_DIMENSION, Math.min(MAX_CROP_DIMENSION, size));
    }

    public void setCrop(int cropX, int cropY, int width, int height) {
        if (width < -MAX_CROP_DIMENSION || width > MAX_CROP_DIMENSION
            || height < -MAX_CROP_DIMENSION || height > MAX_CROP_DIMENSION) {
            throw new IllegalArgumentException();
        }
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
