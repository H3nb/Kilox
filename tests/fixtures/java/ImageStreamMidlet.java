// SPDX-License-Identifier: GPL-3.0-only
package imageprobe;

import java.io.IOException;
import java.io.InputStream;
import javax.microedition.lcdui.Image;
import javax.microedition.midlet.MIDlet;

public final class ImageStreamMidlet extends MIDlet {
    static int position;
    static int suspended;
    static int closes;
    static int ready;
    static int errors;
    static int jpegPixel;
    static int jpegTruncated;
    static Image image;
    static int[] pixels;
    static IOException truncated;

    protected void startApp() {
        ImageInput input = new ImageInput(getClass().getResourceAsStream("stream.png"), null);
        try {
            image = Image.createImage(input);
            if (image.isMutable() || image.getWidth() != 5 || image.getHeight() != 1
                    || input.read() != 73 || closes != 0) return;
            pixels = new int[5];
            image.getRGB(pixels, 0, 5, 0, 0, 5, 1);
            ready = 1;
        } catch (IOException ex) {
            ready = -1;
        }
    }

    protected void pauseApp() {
        try {
            Image.createImage((InputStream) null);
        } catch (NullPointerException ex) {
            errors += 1;
        } catch (IOException unexpected) {
            errors = -1;
        }
        IOException expected = new IOException();
        ImageInput failing = new ImageInput(null, expected);
        try {
            Image.createImage(failing);
        } catch (IOException actual) {
            if (actual == expected) errors += 10;
        }
        try {
            Image.createImage(getClass().getResourceAsStream("truncated.png"));
        } catch (IOException actual) {
            truncated = actual;
            errors += 100;
        }
        try {
            Image.createImage(getClass().getResourceAsStream("bad-crc.png"));
        } catch (IOException actual) {
            errors += 1000;
        }
        InputStream jpegInput = getClass().getResourceAsStream("stream.jpg");
        try {
            Image jpeg = Image.createImage(jpegInput);
            if (!jpeg.isMutable() && jpeg.getWidth() == 1 && jpeg.getHeight() == 1
                    && jpegInput.read() == 73) {
                int[] rgb = new int[1];
                jpeg.getRGB(rgb, 0, 1, 0, 0, 1, 1);
                jpegPixel = rgb[0];
            }
        } catch (IOException unexpected) {}
        try {
            Image.createImage(getClass().getResourceAsStream("truncated.jpg"));
        } catch (IOException expectedJpegFault) {
            jpegTruncated = 1;
        }
    }

    protected void destroyApp(boolean unconditional) {}
}

final class ImageInput extends InputStream {
    private final InputStream source;
    private final IOException failure;
    private boolean first = true;

    ImageInput(InputStream source, IOException failure) {
        this.source = source;
        this.failure = failure;
    }

    public int read() throws IOException {
        if (failure != null) throw failure;
        int value = source.read();
        if (value >= 0) ImageStreamMidlet.position++;
        return value;
    }

    public int read(byte[] output, int offset, int length) throws IOException {
        if (failure != null) throw failure;
        if (first) {
            first = false;
            return 0;
        }
        if (ImageStreamMidlet.position == 16384) {
            ImageStreamMidlet.suspended = 1;
            try {
                Thread.sleep(10);
            } catch (InterruptedException unexpected) {
                throw new IOException();
            }
            ImageStreamMidlet.suspended = 2;
        }
        int count = source.read(output, offset, length > 997 ? 997 : length);
        if (count > 0) ImageStreamMidlet.position += count;
        return count;
    }

    public void close() throws IOException {
        ImageStreamMidlet.closes++;
        source.close();
    }
}
