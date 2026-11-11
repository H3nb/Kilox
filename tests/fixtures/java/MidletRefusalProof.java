// SPDX-License-Identifier: GPL-3.0-only
import javax.microedition.midlet.MIDlet;
import javax.microedition.midlet.MIDletStateChangeException;

public final class MidletRefusalProof extends MIDlet {
    private int attempts;
    private int trace;
    private int changedFlag;

    protected void startApp() throws MIDletStateChangeException {
        trace = trace * 10 + 1;
        attempts = attempts + 1;
        if (attempts == 1) {
            throw new MIDletStateChangeException();
        }
    }

    protected void pauseApp() {
        trace = trace * 10 + 2;
    }

    protected void destroyApp(boolean unconditional) throws MIDletStateChangeException {
        trace = trace * 10 + (unconditional ? 3 : 4);
        unconditional = !unconditional;
        changedFlag = unconditional ? 1 : 0;
        throw new MidletRetryException();
    }
}
