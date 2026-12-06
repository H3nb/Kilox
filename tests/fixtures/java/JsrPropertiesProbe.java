// SPDX-License-Identifier: GPL-3.0-only
import com.samsung.util.AudioClip;
import javax.microedition.midlet.MIDlet;

public final class JsrPropertiesProbe extends MIDlet {
    public static int m3gOk;
    public static int mediaOk;
    public static int nokiaUiOk;
    public static int nokiaTouchOk;
    public static int nokiaOsStubsOk;
    public static int samsungClipUnsupported;

    protected void startApp() {
        m3gOk = "1.1".equals(System.getProperty("microedition.m3g.version")) ? 42 : 0;
        mediaOk = "1.1".equals(System.getProperty("microedition.media.version")) ? 42 : 0;
        String nokiaVer = System.getProperty("com.nokia.mid.ui.version");
        if ("1.4".equals(nokiaVer)) {
            nokiaUiOk = 14;
        } else if ("1.6".equals(nokiaVer)) {
            nokiaUiOk = 16;
        } else {
            nokiaUiOk = 0;
        }
        String gestures = System.getProperty("com.nokia.mid.ui.gestures");
        String multi = System.getProperty("com.nokia.mid.ui.multipointtouch");
        nokiaTouchOk = ("true".equals(gestures) && "true".equals(multi)) ? 42 : 0;
        String soft = System.getProperty("com.nokia.mid.ui.softnotification");
        String cat = System.getProperty("com.nokia.mid.ui.categorybar");
        nokiaOsStubsOk = ("false".equals(soft) && "false".equals(cat)) ? 42 : 0;
        samsungClipUnsupported = !AudioClip.isSupported() ? 42 : 0;
    }

    protected void pauseApp() {}
    protected void destroyApp(boolean unconditional) {}
}
