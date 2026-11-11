// SPDX-License-Identifier: GPL-3.0-only
import javax.microedition.midlet.MIDlet;
import javax.microedition.midlet.MIDletStateChangeException;

public final class MidletDestroyNotifyProof extends MIDlet {
    private int trace;
    private int destroyCalls;

    protected void startApp() {
        trace = 1;
    }

    protected void pauseApp() {
    }

    protected void destroyApp(boolean unconditional) throws MIDletStateChangeException {
        destroyCalls = destroyCalls + 1;
        notifyPaused();
        notifyDestroyed();
        trace = trace * 10 + (unconditional ? 3 : 4);
        throw new MIDletStateChangeException();
    }
}
