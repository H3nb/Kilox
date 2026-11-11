// SPDX-License-Identifier: GPL-3.0-only
// Original MIDlet callback checkpoint scenario retaining guest int-array state.
import javax.microedition.midlet.MIDlet;
import javax.microedition.midlet.MIDletStateChangeException;

public final class ArrayMidletProof extends MIDlet {
    private int[] state;

    public ArrayMidletProof() {
        super();
        state = new int[2];
        state[0] = 41;
    }

    protected void startApp() throws MIDletStateChangeException {
        state[1] = 1;
        int count = 0;
        while (count < 20) {
            count++;
        }
        state[1] = state[0] + state[1];
    }

    protected void pauseApp() {
    }

    protected void destroyApp(boolean unconditional) throws MIDletStateChangeException {
    }
}
