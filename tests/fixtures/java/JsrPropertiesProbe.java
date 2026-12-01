// SPDX-License-Identifier: GPL-3.0-only
import com.samsung.util.AudioClip;
import javax.microedition.midlet.MIDlet;

public final class JsrPropertiesProbe extends MIDlet {
    public static int m3gOk;
    public static int mediaOk;
    public static int nokiaUiOk;
    public static int samsungClipUnsupported;

    protected void startApp() {
        m3gOk = "1.1".equals(System.getProperty("microedition.m3g.version")) ? 42 : 0;
        mediaOk = "1.1".equals(System.getProperty("microedition.media.version")) ? 42 : 0;
        nokiaUiOk = "1.1".equals(System.getProperty("com.nokia.mid.ui.version")) ? 42 : 0;
        samsungClipUnsupported = !AudioClip.isSupported() ? 42 : 0;
    }

    protected void pauseApp() {}
    protected void destroyApp(boolean unconditional) {}
}
