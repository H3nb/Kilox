// SPDX-License-Identifier: GPL-3.0-only
import javax.microedition.midlet.MIDlet;

public final class MidletNotifyFailureProof extends MIDlet {
    private int trace;
    private int destroyCalls;

    protected void startApp() {
        trace = 1;
        notifyDestroyed();
        throw new RuntimeException();
    }

    protected void pauseApp() {
    }

    protected void destroyApp(boolean unconditional) {
        destroyCalls = destroyCalls + 1;
    }
}
