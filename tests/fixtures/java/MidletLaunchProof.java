// SPDX-License-Identifier: GPL-3.0-only
import javax.microedition.midlet.MIDlet;

public final class MidletLaunchProof extends MIDlet {
    private int trace;

    protected void startApp() {
        trace = trace * 10 + 1;
    }

    protected void pauseApp() {
        trace = trace * 10 + 2;
    }

    protected void destroyApp(boolean unconditional) {
        if (unconditional) {
            trace = trace * 10 + 3;
        } else {
            trace = trace * 10 + 4;
        }
    }
}
