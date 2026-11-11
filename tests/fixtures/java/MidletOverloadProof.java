// SPDX-License-Identifier: GPL-3.0-only
import javax.microedition.midlet.MIDlet;

public final class MidletOverloadProof extends MIDlet {
    private int trace;
    private MidletOtherHooks other;

    protected void startApp() {
        startApp(7);
        other = new MidletOtherHooks();
        other.startApp();
    }

    public void startApp(int value) {
        trace = value;
        if (value < 0) {
            throw new RuntimeException();
        }
    }

    protected void pauseApp() {
    }

    protected void destroyApp(boolean unconditional) {
    }
}
