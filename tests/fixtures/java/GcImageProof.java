// SPDX-License-Identifier: GPL-3.0-only
import javax.microedition.lcdui.Image;

public final class GcImageProof {
    public static Image latestImage;

    public static int createLatest() {
        for (int i = 0; i < 4; i++) {
            latestImage = Image.createImage(512, 1024);
        }
        return latestImage.getWidth() + latestImage.getHeight();
    }
}
