// SPDX-License-Identifier: GPL-3.0-only
import javax.microedition.midlet.MIDlet;
import javax.microedition.midlet.MIDletStateChangeException;

public final class MidletPauseRefusalNotifyProof extends MIDlet {
    private int trace;

    protected void startApp() {
        trace = trace * 10 + 1;
    }

    protected void pauseApp() {
    }

    protected void destroyApp(boolean unconditional) throws MIDletStateChangeException {
        notifyPaused();
        resumeRequest();
        trace = trace * 10 + (unconditional ? 3 : 4);
        throw new MIDletStateChangeException();
    }
}
