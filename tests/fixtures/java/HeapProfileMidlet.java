// SPDX-License-Identifier: GPL-3.0-only
import javax.microedition.midlet.MIDlet;

public final class HeapProfileMidlet extends MIDlet {
    static HeapProfileNode retained;

    public HeapProfileMidlet() {}

    protected void startApp() {
        HeapProfileNode head = null;
        for (int i = 0; i < 96; i++) {
            HeapProfileNode node = new HeapProfileNode();
            node.next = head;
            head = node;
        }
        retained = head;
        head.touch();

        HeapProfileNode temporary = null;
        for (int i = 0; i < 320; i++) {
            temporary = new HeapProfileNode();
        }
        temporary.touch();
    }

    protected void pauseApp() {}

    protected void destroyApp(boolean unconditional) {}
}

final class HeapProfileNode {
    HeapProfileNode next;

    void touch() {
        synchronized (this) {}
    }
}
