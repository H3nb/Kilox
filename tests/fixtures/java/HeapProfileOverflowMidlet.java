// SPDX-License-Identifier: GPL-3.0-only
import javax.microedition.midlet.MIDlet;

public final class HeapProfileOverflowMidlet extends MIDlet {
    static HeapProfileNode retained;

    public HeapProfileOverflowMidlet() {}

    protected void startApp() {
        HeapProfileNode head = null;
        for (int i = 0; i < 300; i++) {
            HeapProfileNode node = new HeapProfileNode();
            node.next = head;
            head = node;
        }
        retained = head;
    }

    protected void pauseApp() {}

    protected void destroyApp(boolean unconditional) {}
}
