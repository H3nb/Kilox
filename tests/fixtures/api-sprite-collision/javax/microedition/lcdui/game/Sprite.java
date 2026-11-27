// SPDX-License-Identifier: GPL-3.0-only
// Original compile-only MIDP API signatures; excluded from application archives.
package javax.microedition.lcdui.game;
import javax.microedition.lcdui.Graphics;
import javax.microedition.lcdui.Image;
public class Sprite extends Layer {
    public static final int TRANS_NONE = 0;
    public static final int TRANS_ROT90 = 5;
    public static final int TRANS_ROT180 = 3;
    public static final int TRANS_ROT270 = 6;
    public static final int TRANS_MIRROR = 2;
    public static final int TRANS_MIRROR_ROT90 = 7;
    public static final int TRANS_MIRROR_ROT180 = 1;
    public static final int TRANS_MIRROR_ROT270 = 4;
    public Sprite(Image image) {}
    public Sprite(Image image, int frameWidth, int frameHeight) {}
    public Sprite(Sprite source) {}
    public final void paint(Graphics graphics) {}
    public void setTransform(int transform) {}
    public final int getFrame() { return 0; }
    public void setFrame(int sequenceIndex) {}
    public void nextFrame() {}
    public void prevFrame() {}
    public int getFrameSequenceLength() { return 0; }
    public int getRawFrameCount() { return 0; }
    public void setFrameSequence(int[] sequence) {}
    public void defineReferencePixel(int x, int y) {}
    public int getRefPixelX() { return 0; }
    public int getRefPixelY() { return 0; }
    public void setRefPixelPosition(int x, int y) {}
    public void defineCollisionRectangle(int x, int y, int width, int height) {}
    public final boolean collidesWith(Sprite other, boolean pixelLevel) { return false; }
}
