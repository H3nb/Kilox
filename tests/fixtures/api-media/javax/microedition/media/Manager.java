// SPDX-License-Identifier: GPL-3.0-only
// Original compile-only MIDP declaration. Excluded from fixture JARs.
package javax.microedition.media;
import java.io.InputStream;
public final class Manager {
    private Manager() {}
    public static native Player createPlayer(InputStream source, String mime) throws java.io.IOException, MediaException;
    public static native Player createPlayer(String locator) throws java.io.IOException, MediaException;
    public static native String[] getSupportedContentTypes(String protocol);
    public static native String[] getSupportedProtocols(String mime);
    public static native void playTone(int note, int duration, int volume) throws MediaException;
}
