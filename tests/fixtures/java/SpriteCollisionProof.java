// SPDX-License-Identifier: GPL-3.0-only
// Original project-authored guest fixture; compile-only MIDP declarations are excluded.
import javax.microedition.lcdui.Image;
import javax.microedition.lcdui.game.Sprite;

public final class SpriteCollisionProof {
    private static Sprite savedLeft;
    private static Sprite savedRight;

    public static int run() {
        int[] frames = {
            0xffff0000, 0x00000000,
            0x00000000, 0xff00ff00
        };
        Image strip = Image.createRGBImage(frames, 4, 1, true);
        Sprite left = new Sprite(strip, 2, 1);
        Sprite right = new Sprite(strip, 2, 1);
        right.setFrameSequence(new int[] { 1, 0 });

        if (!left.collidesWith(right, false)) return 1;
        if (left.collidesWith(right, true)) return 2;
        right.setFrame(1);
        if (!left.collidesWith(right, true)) return 3;
        right.setFrame(0);
        right.setTransform(Sprite.TRANS_MIRROR);
        right.setPosition(0, 0);
        if (!left.collidesWith(right, true)) return 4;
        right.setVisible(false);
        if (left.collidesWith(right, false)) return 5;
        right.setVisible(true);

        left.defineCollisionRectangle(1, 0, 1, 1);
        if (!left.collidesWith(right, false) || left.collidesWith(right, true)) return 6;
        left.defineCollisionRectangle(0, 0, 0, 1);
        if (left.collidesWith(right, false)) return 7;
        left.defineCollisionRectangle(0, 0, 2, 1);
        left.defineCollisionRectangle(1, 0, 1, 1);
        Sprite collisionCopy = new Sprite(left);
        collisionCopy.setPosition(1, 0);
        if (left.collidesWith(collisionCopy, false)) return 15;
        left.defineCollisionRectangle(0, 0, 2, 1);

        boolean nullThrown = false;
        try {
            left.collidesWith(null, false);
        } catch (NullPointerException expected) {
            nullThrown = true;
        }
        if (!nullThrown) return 8;

        boolean dimensionsRejected = false;
        try {
            left.defineCollisionRectangle(0, 0, -1, 1);
        } catch (IllegalArgumentException expected) {
            dimensionsRejected = true;
        }
        if (!dimensionsRejected || !left.collidesWith(right, false)) return 9;

        Image cornerImage = Image.createRGBImage(new int[] {
            0xffffffff, 0x00000000,
            0x00000000, 0x00000000
        }, 2, 2, true);
        Sprite shape = new Sprite(cornerImage);
        Sprite probe = new Sprite(Image.createRGBImage(new int[] { 0xff00ffff }, 1, 1, true));
        int[] transforms = {
            Sprite.TRANS_NONE, Sprite.TRANS_MIRROR_ROT180, Sprite.TRANS_MIRROR,
            Sprite.TRANS_ROT180, Sprite.TRANS_MIRROR_ROT270, Sprite.TRANS_ROT90,
            Sprite.TRANS_ROT270, Sprite.TRANS_MIRROR_ROT90
        };
        int[] pixelX = { 0, 0, 1, 1, 0, 1, 0, 1 };
        int[] pixelY = { 0, 1, 0, 1, 0, 0, 1, 1 };
        for (int i = 0; i < transforms.length; i++) {
            shape.setTransform(transforms[i]);
            shape.setPosition(0, 0);
            shape.defineCollisionRectangle(0, 0, 1, 1);
            probe.setPosition(pixelX[i], pixelY[i]);
            if (!shape.collidesWith(probe, false) || !shape.collidesWith(probe, true)) return 10;

            shape.defineCollisionRectangle(0, 0, 2, 2);
            probe.setPosition(pixelX[i] == 0 ? 1 : 0, pixelY[i]);
            if (!shape.collidesWith(probe, false) || shape.collidesWith(probe, true)) return 11;
        }

        Sprite outside = new Sprite(Image.createRGBImage(new int[] { 0xffffffff }, 1, 1, true));
        Sprite adjacent = new Sprite(Image.createRGBImage(new int[] { 0xffffffff }, 1, 1, true));
        outside.defineCollisionRectangle(1, 0, 1, 1);
        adjacent.setPosition(1, 0);
        if (!outside.collidesWith(adjacent, false) || outside.collidesWith(adjacent, true)) return 12;

        Sprite semitransparent = new Sprite(Image.createRGBImage(
            new int[] { 0x8000ff00 }, 1, 1, true));
        Sprite opaqueMutable = new Sprite(Image.createImage(1, 1));
        if (!semitransparent.collidesWith(opaqueMutable, false)
                || semitransparent.collidesWith(opaqueMutable, true)) return 13;
        if (!opaqueMutable.collidesWith(opaqueMutable, true)) return 14;

        savedLeft = new Sprite(Image.createRGBImage(new int[] {
            0xffff0000, 0x00000000
        }, 2, 1, true));
        savedRight = new Sprite(Image.createRGBImage(new int[] {
            0xffff0000, 0x00000000
        }, 2, 1, true));
        savedLeft.defineCollisionRectangle(1, 0, 1, 1);
        return finish();
    }

    private static int finish() {
        if (!savedLeft.collidesWith(savedRight, false)) return 15;
        if (savedLeft.collidesWith(savedRight, true)) return 16;
        return 42;
    }
}
