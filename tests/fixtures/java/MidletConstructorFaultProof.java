// SPDX-License-Identifier: GPL-3.0-only
import javax.microedition.midlet.MIDlet;

public final class MidletConstructorFaultProof extends MIDlet {
    public MidletConstructorFaultProof() {
        throw new RuntimeException();
    }

    protected void startApp() {
    }

    protected void pauseApp() {
    }

    protected void destroyApp(boolean unconditional) {
    }
}
