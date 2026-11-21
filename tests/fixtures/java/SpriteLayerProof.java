// SPDX-License-Identifier: GPL-3.0-only
import javax.microedition.lcdui.Graphics;
import javax.microedition.lcdui.Image;
import javax.microedition.lcdui.game.Layer;
import javax.microedition.lcdui.game.Sprite;

public final class SpriteLayerProof {
    public static Image source;
    public static Image target;
    public static Sprite sprite;
    public static Sprite[] sprites;

    public static int run() {
        int[] pixels = {
            0xff010101, 0xff020202, 0xff030303,
            0xff040404, 0xff050505, 0xff060606,
            0xffffff00, 0xff00ffff, 0xffff00ff,
            0xffff0000, 0xff00ff00, 0xff0000ff
        };
        source = Image.createRGBImage(pixels, 6, 2, false);
        target = Image.createImage(7, 6);
        sprite = new Sprite(source, 3, 2);
        sprites = new Sprite[] { sprite };
        if (sprite.getRawFrameCount() != 2 || sprite.getFrameSequenceLength() != 2) {
            return -1;
        }

        sprite.defineReferencePixel(1, 0);
        Layer layer = sprite;
        layer.setPosition(2, 1);
        layer.move(Integer.MAX_VALUE, Integer.MIN_VALUE);
        layer.move(Integer.MIN_VALUE, Integer.MAX_VALUE);
        if (layer.getX() != 1 || layer.getY() != 0) {
            return -2;
        }
        layer.setPosition(2, 1);

        int[] transforms = {
            Sprite.TRANS_NONE, Sprite.TRANS_ROT90, Sprite.TRANS_ROT180,
            Sprite.TRANS_ROT270, Sprite.TRANS_MIRROR, Sprite.TRANS_MIRROR_ROT90,
            Sprite.TRANS_MIRROR_ROT180, Sprite.TRANS_MIRROR_ROT270
        };
        for (int i = 0; i < transforms.length; i++) {
            int transform = transforms[i];
            sprite.setTransform(transform);
            boolean swaps = transform == 4 || transform == 5 || transform == 6 || transform == 7;
            if (sprite.getWidth() != (swaps ? 2 : 3)
                || sprite.getHeight() != (swaps ? 3 : 2)
                || sprite.getRefPixelX() != 3 || sprite.getRefPixelY() != 1) {
                return -3;
            }
        }
        sprite.setTransform(Sprite.TRANS_ROT90);
        sprite.setRefPixelPosition(3, 1);
        if (sprite.getX() != 2 || sprite.getY() != 0) {
            return -4;
        }

        int[] sequence = { 1, 0 };
        sprite.setFrameSequence(sequence);
        sequence[0] = 0;
        if (sprite.getFrameSequenceLength() != 2 || sprite.getFrame() != 0) {
            return -5;
        }
        return finish();
    }

    public static int finish() {
        Layer layer = sprite;
        if (sprites.length != 1 || sprites[0] != sprite || !layer.isVisible()) {
            return -6;
        }
        sprite.nextFrame();
        if (sprite.getFrame() != 1) {
            return -7;
        }
        sprite.prevFrame();
        if (sprite.getFrame() != 0) {
            return -8;
        }

        Graphics graphics = target.getGraphics();
        layer.setVisible(false);
        layer.paint(graphics);
        int[] untouched = new int[42];
        target.getRGB(untouched, 0, 7, 0, 0, 7, 6);
        for (int i = 0; i < untouched.length; i++) {
            if (untouched[i] != 0xffffffff) {
                return -9;
            }
        }

        layer.setVisible(true);
        layer.paint(graphics);
        return 42;
    }
}
