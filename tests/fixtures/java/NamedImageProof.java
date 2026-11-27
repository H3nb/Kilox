// SPDX-License-Identifier: GPL-3.0-only
package imageprobe;

import java.io.IOException;
import javax.microedition.lcdui.Image;

public final class NamedImageProof {
    public static int relative;
    public static int absolute;
    public static int missing;
    public static int malformed;
    public static int nullName;
    public static Image image;

    public NamedImageProof() {}

    public void probe() {
        Image.createImage(1024, 1024);
        try {
            image = Image.createImage("assets/../pixels.png");
            int[] pixels = new int[3];
            image.getRGB(pixels, 0, 3, 0, 0, 3, 1);
            if (image.getWidth() == 3 && image.getHeight() == 1 && !image.isMutable()
                    && pixels[0] == 0xff000000 && pixels[1] == 0xff123456
                    && pixels[2] == 0xffffffff) {
                relative = 42;
            }
        } catch (IOException error) {
            relative = -1;
        }

        try {
            Image loaded = Image.createImage("/imageprobe/pixels.png");
            if (loaded.getWidth() == 3 && loaded.getHeight() == 1 && !loaded.isMutable()) {
                absolute = 42;
            }
        } catch (IOException error) {
            absolute = -1;
        }

        try {
            Image.createImage("missing.png");
            missing = -1;
        } catch (IOException expected) {
            missing = 42;
        }

        try {
            Image.createImage("malformed.png");
            malformed = -1;
        } catch (IOException expected) {
            malformed = 42;
        }

        try {
            Image.createImage((String) null);
            nullName = -1;
        } catch (NullPointerException expected) {
            nullName = 42;
        } catch (IOException unexpected) {
            nullName = -2;
        }
    }
}
