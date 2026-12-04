// SPDX-License-Identifier: GPL-3.0-only
import javax.microedition.midlet.MIDlet;

public final class SystemProfileMidlet extends MIDlet {
    static int result;
    static int m3gVersionOk;

    protected void startApp() {
        result = "MIDP-2.1".equals(System.getProperty("microedition.profiles"))
                && "en-US".equals(System.getProperty("microedition.locale")) ? 42 : 0;
        m3gVersionOk = "1.1".equals(System.getProperty("microedition.m3g.version")) ? 1 : 0;
    }

    protected void pauseApp() {
    }

    protected void destroyApp(boolean unconditional) {
    }
}
