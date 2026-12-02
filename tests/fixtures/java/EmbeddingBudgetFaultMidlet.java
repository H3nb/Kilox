// SPDX-License-Identifier: GPL-3.0-only
import javax.microedition.midlet.MIDlet;

public final class EmbeddingBudgetFaultMidlet extends MIDlet {
    static byte[] allocation;

    public EmbeddingBudgetFaultMidlet() {
        allocation = new byte[2048];
    }

    protected void startApp() {}
    protected void pauseApp() {}
    protected void destroyApp(boolean unconditional) {}
}
