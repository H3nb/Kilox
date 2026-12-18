// SPDX-License-Identifier: GPL-3.0-only
package javax.microedition.m3g;

/** Clean-room JSR-184 M3G 1.1 Texture2D state. */
public class Texture2D extends Transformable {
    public static final int FILTER_BASE_LEVEL = 208;
    public static final int FILTER_LINEAR = 209;
    public static final int FILTER_NEAREST = 210;
    public static final int FUNC_ADD = 224;
    public static final int FUNC_BLEND = 225;
    public static final int FUNC_DECAL = 226;
    public static final int FUNC_MODULATE = 227;
    public static final int FUNC_REPLACE = 228;
    public static final int WRAP_CLAMP = 240;
    public static final int WRAP_REPEAT = 241;

    private Image2D image;
    private int blendColor;
    private int blending = FUNC_MODULATE;
    private int wrappingS = WRAP_REPEAT;
    private int wrappingT = WRAP_REPEAT;
    private int levelFilter = FILTER_BASE_LEVEL;
    private int imageFilter = FILTER_NEAREST;

    public Texture2D(Image2D image) {
        setImage(image);
    }

    // The private sprite draw uses the same sampling pipeline with arbitrary image sizes.
    static Texture2D forSprite(Image2D image) {
        Texture2D texture = new Texture2D();
        texture.image = image;
        return texture;
    }

    private Texture2D() {}

    void applyAnimatedProperty(int property, float[] values) {
        if (property == AnimationTrack.COLOR) blendColor = animatedRgb(values);
        else super.applyAnimatedProperty(property, values);
    }

    Object3D duplicateImpl() {
        Texture2D copy = new Texture2D(image);
        copyTransformableTo(copy);
        copy.blendColor = this.blendColor;
        copy.blending = this.blending;
        copy.wrappingS = this.wrappingS;
        copy.wrappingT = this.wrappingT;
        copy.levelFilter = this.levelFilter;
        copy.imageFilter = this.imageFilter;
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

    public void setImage(Image2D image) {
        if (image == null) {
            throw new NullPointerException();
        }
        int w = image.getWidth();
        int h = image.getHeight();
        if ((w & (w - 1)) != 0 || (h & (h - 1)) != 0) {
            throw new IllegalArgumentException();
        }
        this.image = image;
    }

    public Image2D getImage() {
        return image;
    }

    public void setFiltering(int levelFilter, int imageFilter) {
        if (levelFilter != FILTER_BASE_LEVEL && levelFilter != FILTER_NEAREST && levelFilter != FILTER_LINEAR) {
            throw new IllegalArgumentException();
        }
        if (imageFilter != FILTER_NEAREST && imageFilter != FILTER_LINEAR) {
            throw new IllegalArgumentException();
        }
        this.levelFilter = levelFilter;
        this.imageFilter = imageFilter;
    }

    public int getLevelFilter() {
        return levelFilter;
    }

    public int getImageFilter() {
        return imageFilter;
    }

    public void setWrapping(int wrapS, int wrapT) {
        if ((wrapS != WRAP_CLAMP && wrapS != WRAP_REPEAT)
            || (wrapT != WRAP_CLAMP && wrapT != WRAP_REPEAT)) {
            throw new IllegalArgumentException();
        }
        this.wrappingS = wrapS;
        this.wrappingT = wrapT;
    }

    public int getWrappingS() {
        return wrappingS;
    }

    public int getWrappingT() {
        return wrappingT;
    }

    public void setBlending(int func) {
        if (func < FUNC_ADD || func > FUNC_REPLACE) {
            throw new IllegalArgumentException();
        }
        this.blending = func;
    }

    public int getBlending() {
        return blending;
    }

    public void setBlendColor(int RGB) {
        this.blendColor = RGB & 0x00ffffff;
    }

    public int getBlendColor() {
        return blendColor;
    }
}
