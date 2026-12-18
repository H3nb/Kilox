// SPDX-License-Identifier: GPL-3.0-only
package javax.microedition.m3g;

/** Clean-room JSR-184 M3G 1.1 Background clear configuration. */
public class Background extends Object3D {
    public static final int BORDER = 32;
    public static final int REPEAT = 33;

    private int color;
    private boolean colorClearEnable = true;
    private boolean depthClearEnable = true;
    private Image2D image;
    private int imageModeX = BORDER;
    private int imageModeY = BORDER;
    private int cropX;
    private int cropY;
    private int cropWidth;
    private int cropHeight;

    public Background() {}

    void applyAnimatedProperty(int property, float[] values) {
        if (property == AnimationTrack.CROP) {
            cropX = (int) Math.floor(values[0] + 0.5);
            cropY = (int) Math.floor(values[1] + 0.5);
            if (values.length == 4) {
                cropWidth = Math.max(0, (int) Math.floor(values[2] + 0.5));
                cropHeight = Math.max(0, (int) Math.floor(values[3] + 0.5));
            }
        } else {
            color = animatedArgb(color, property, values);
        }
    }

    Object3D duplicateImpl() {
        Background copy = new Background();
        copy.color = this.color;
        copy.colorClearEnable = this.colorClearEnable;
        copy.depthClearEnable = this.depthClearEnable;
        copy.image = this.image;
        copy.imageModeX = this.imageModeX;
        copy.imageModeY = this.imageModeY;
        copy.cropX = this.cropX;
        copy.cropY = this.cropY;
        copy.cropWidth = this.cropWidth;
        copy.cropHeight = this.cropHeight;
        return copy;
    }

    public int getReferences(Object3D[] references) {
        if (image == null) {
            return 0;
        }
        if (references != null) {
            references[0] = image;
        }
        return 1;
    }

    public void setColorClearEnable(boolean enable) {
        this.colorClearEnable = enable;
    }

    public boolean isColorClearEnabled() {
        return colorClearEnable;
    }

    public void setDepthClearEnable(boolean enable) {
        this.depthClearEnable = enable;
    }

    public boolean isDepthClearEnabled() {
        return depthClearEnable;
    }

    public void setColor(int ARGB) {
        this.color = ARGB;
    }

    public int getColor() {
        return color;
    }

    public void setImage(Image2D image) {
        if (image != null) {
            int fmt = image.getFormat();
            if (fmt != Image2D.RGB && fmt != Image2D.RGBA) {
                throw new IllegalArgumentException();
            }
            this.image = image;
            this.cropX = 0;
            this.cropY = 0;
            this.cropWidth = image.getWidth();
            this.cropHeight = image.getHeight();
        } else {
            this.image = null;
        }
    }

    public Image2D getImage() {
        return image;
    }

    public void setImageMode(int modeX, int modeY) {
        if ((modeX != BORDER && modeX != REPEAT) || (modeY != BORDER && modeY != REPEAT)) {
            throw new IllegalArgumentException();
        }
        this.imageModeX = modeX;
        this.imageModeY = modeY;
    }

    public int getImageModeX() {
        return imageModeX;
    }

    public int getImageModeY() {
        return imageModeY;
    }

    public void setCrop(int cropX, int cropY, int width, int height) {
        if (width < 0 || height < 0) {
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
