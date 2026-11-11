// SPDX-License-Identifier: GPL-3.0-only
import javax.microedition.midlet.MIDlet;

public final class MidletPauseNotifyProof extends MIDlet {
    private int trace;
    private int destroyCalls;

    protected void startApp() {
        trace = 1;
    }

    protected void pauseApp() {
        notifyPaused();
        resumeRequest();
        notifyDestroyed();
        trace = trace * 10 + 2;
    }

    protected void destroyApp(boolean unconditional) {
        destroyCalls = destroyCalls + 1;
    }
}
