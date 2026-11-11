// SPDX-License-Identifier: GPL-3.0-only
import javax.microedition.midlet.MIDlet;

public final class MidletConstructorNotifyProof extends MIDlet {
    private int trace;

    public MidletConstructorNotifyProof() {
        notifyDestroyed();
        trace = 9;
    }

    protected void startApp() {
        trace = 1;
    }

    protected void pauseApp() {
    }

    protected void destroyApp(boolean unconditional) {
    }
}
