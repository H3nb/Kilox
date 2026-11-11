// SPDX-License-Identifier: GPL-3.0-only
import javax.microedition.midlet.MIDlet;
public final class ArrayCopyMidletProof extends MIDlet {
    private int[] state;
    public ArrayCopyMidletProof() {
        state = new int[] {1, 2, 3, 4};
    }
    protected void startApp() {
        System.arraycopy(state, 0, state, 1, 3);
        notifyPaused();
    }
    protected void pauseApp() {}
    protected void destroyApp(boolean unconditional) {}
}
