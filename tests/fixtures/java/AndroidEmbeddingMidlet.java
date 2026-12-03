// SPDX-License-Identifier: GPL-3.0-only
import javax.microedition.lcdui.Canvas;
import javax.microedition.lcdui.Display;
import javax.microedition.lcdui.Graphics;
import javax.microedition.media.Manager;
import javax.microedition.midlet.MIDlet;
import javax.microedition.rms.RecordStore;

public final class AndroidEmbeddingMidlet extends MIDlet {
    private ProofCanvas view;

    protected void startApp() {
        if (view != null) {
            view.resumed = true;
            view.repaint();
            return;
        }
        try {
            int launches;
            RecordStore store = RecordStore.openRecordStore("launches", true);
            try {
                if (store.getNumRecords() == 0) {
                    launches = 1;
                    store.addRecord(new byte[] {1}, 0, 1);
                } else {
                    launches = (store.getRecord(1)[0] & 255) + 1;
                    store.setRecord(1, new byte[] {(byte) launches}, 0, 1);
                }
            } finally {
                store.closeRecordStore();
            }
            view = new ProofCanvas(launches);
            view.setFullScreenMode(true);
            Display.getDisplay(this).setCurrent(view);
            Manager.playTone(69, 600, 60);
        } catch (Exception failure) {
            throw new RuntimeException(failure.toString());
        }
    }

    protected void pauseApp() {}

    protected void destroyApp(boolean unconditional) {}
}

final class ProofCanvas extends Canvas {
    final int launches;
    boolean resumed;
    private boolean keyed;
    private boolean touched;

    ProofCanvas(int launches) {
        this.launches = launches;
    }

    protected void paint(Graphics g) {
        g.setColor(0x193049);
        g.fillRect(0, 0, 240, 320);
        g.setColor(0x41baf2);
        g.fillRect(16, 16, 96, 64);
        g.setColor(0x902000 | (launches & 255));
        g.fillRect(128, 16, 96, 64);
        if (keyed) {
            g.setColor(0xeabe33);
            g.fillRect(16, 96, 96, 64);
        }
        if (touched) {
            g.setColor(0x43c780);
            g.fillRect(128, 96, 96, 64);
        }
        if (resumed) {
            g.setColor(0xc760cb);
            g.fillRect(16, 176, 96, 64);
        }
    }

    protected void keyPressed(int key) {
        if (key == 53) {
            keyed = true;
            repaint();
        }
    }

    protected void pointerReleased(int x, int y) {
        if (x >= 60 && x < 180 && y >= 80 && y < 240) {
            touched = true;
            repaint();
        }
    }
}
