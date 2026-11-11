// SPDX-License-Identifier: GPL-3.0-only
import javax.microedition.midlet.MIDlet;
import javax.microedition.midlet.MIDletStateChangeException;

public final class MidletCleanupRefusalProof extends MIDlet {
    private int trace;

    protected void startApp() {
        trace = 1;
        throw new RuntimeException();
    }

    protected void pauseApp() {
    }

    protected void destroyApp(boolean unconditional) throws MIDletStateChangeException {
        trace = trace * 10 + (unconditional ? 3 : 4);
        throw new MIDletStateChangeException();
    }
}
