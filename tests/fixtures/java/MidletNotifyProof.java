// SPDX-License-Identifier: GPL-3.0-only
import javax.microedition.midlet.MIDlet;

public final class MidletNotifyProof extends MIDlet {
    private int trace;
    private int starts;
    private int destroyCalls;

    public MidletNotifyProof() {
        notifyPaused();
        resumeRequest();
        trace = 7;
    }

    protected void startApp() {
        starts = starts + 1;
        trace = trace * 10 + 1;
        if (starts == 1) {
            notifyPaused();
            resumeRequest();
            trace = trace * 10 + 2;
        } else {
            super.notifyDestroyed();
            resumeRequest();
            notifyPaused();
            trace = trace * 10 + 3;
        }
    }

    protected void pauseApp() {
        trace = trace * 10 + 4;
    }

    protected void destroyApp(boolean unconditional) {
        destroyCalls = destroyCalls + 1;
    }

    public void probePausedX() {
    }
}
