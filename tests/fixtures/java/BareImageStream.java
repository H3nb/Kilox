// SPDX-License-Identifier: GPL-3.0-only
package imageprobe;

import java.io.IOException;
import java.io.InputStream;
import javax.microedition.lcdui.Image;

public final class BareImageStream {
    public static int rejectNull() {
        try {
            Image.createImage((InputStream) null);
            return -1;
        } catch (NullPointerException expected) {
            return 42;
        } catch (IOException unexpected) {
            return -2;
        }
    }
}
