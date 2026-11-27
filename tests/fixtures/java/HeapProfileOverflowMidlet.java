// SPDX-License-Identifier: GPL-3.0-only
import javax.microedition.midlet.MIDlet;
import javax.microedition.lcdui.Image;

public final class HeapProfileOverflowMidlet extends MIDlet {
    static HeapProfileNode retained;
    static Image firstImage;
    static Image secondImage;

    public HeapProfileOverflowMidlet() {}

    protected void startApp() {
        HeapProfileNode head = null;
        for (int i = 0; i < 300; i++) {
            HeapProfileNode node = new HeapProfileNode();
            node.next = head;
            head = node;
        }
        retained = head;
        firstImage = Image.createImage(768, 768);
        secondImage = Image.createImage(768, 768);
    }

    protected void pauseApp() {}

    protected void destroyApp(boolean unconditional) {}
}
