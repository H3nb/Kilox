// SPDX-License-Identifier: GPL-3.0-only
import javax.microedition.midlet.MIDlet;

public final class MidletDestroyFaultProof extends MIDlet {
    private int trace;

    protected void startApp() {
        trace = 1;
    }

    protected void pauseApp() {
        trace = trace * 10 + 2;
    }

    protected void destroyApp(boolean unconditional) {
        trace = trace * 10 + (unconditional ? 3 : 4);
        throw new RuntimeException();
    }
}
