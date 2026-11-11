// SPDX-License-Identifier: GPL-3.0-only
import javax.microedition.midlet.MIDlet;

public final class MidletNullNotifyProof extends MIDlet {
    private int trace;

    protected void startApp() {
        MIDlet target = null;
        try {
            target.notifyPaused();
        } catch (NullPointerException expected) {
            trace = 1;
        }
    }

    protected void pauseApp() {
    }

    protected void destroyApp(boolean unconditional) {
    }
}
