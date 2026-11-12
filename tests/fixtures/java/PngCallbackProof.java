// SPDX-License-Identifier: GPL-3.0-only
import javax.microedition.lcdui.Image;

public final class PngCallbackProof {
    public Image image;
    public Image alias;
    public int[] pixels;
    public PngCallbackProof() {}

    public void load() {
        byte[] data = PngFixtureData.alpha();
        image = PngImageProof.decode(data, 0, data.length);
        alias = image;
        pixels = new int[5];
        image.getRGB(pixels, 0, 5, 0, 0, 5, 1);
    }

    public void pressure() {
        PngImageProof.pressure();
        image = PngImageProof.image;
        alias = image;
    }
}
