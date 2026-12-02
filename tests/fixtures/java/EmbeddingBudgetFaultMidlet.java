// SPDX-License-Identifier: GPL-3.0-only
import javax.microedition.midlet.MIDlet;

public final class EmbeddingBudgetFaultMidlet extends MIDlet {
    static int value;

    public EmbeddingBudgetFaultMidlet() {
        value = recur(10000);
    }

    private static int recur(int depth) {
        return depth == 0 ? 0 : 1 + recur(depth - 1);
    }

    protected void startApp() {}
    protected void pauseApp() {}
    protected void destroyApp(boolean unconditional) {}
}
