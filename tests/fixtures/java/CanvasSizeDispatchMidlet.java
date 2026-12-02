// SPDX-License-Identifier: GPL-3.0-only
import javax.microedition.lcdui.Canvas;
import javax.microedition.lcdui.Command;
import javax.microedition.lcdui.Display;
import javax.microedition.lcdui.Graphics;
import javax.microedition.midlet.MIDlet;

public final class CanvasSizeDispatchMidlet extends MIDlet {
    static int frameworkSizes;
    static int baseCalls;
    static int virtualCalls;
    static int paintedHeight;
    static int overlap;

    protected void startApp() {
        Display.getDisplay(this).setCurrent(new CanvasSizeDispatchView());
    }

    protected void pauseApp() {}
    protected void destroyApp(boolean unconditional) {}
}

abstract class CanvasSizeDispatchBase extends Canvas {
    protected void sizeChanged(int width, int height) {
        super.sizeChanged(width, height);
        CanvasSizeDispatchMidlet.baseCalls++;
    }
}

final class CanvasSizeDispatchView extends CanvasSizeDispatchBase {
    private boolean inSize;
    private int virtualLimit;
    private int latestHeight;

    CanvasSizeDispatchView() {
        addCommand(new Command("Menu", Command.OK, 1));
    }

    protected void sizeChanged(int width, int height) {
        if (virtualLimit != 0) {
            CanvasSizeDispatchMidlet.virtualCalls++;
            if (virtualLimit < 0 || CanvasSizeDispatchMidlet.virtualCalls < virtualLimit) {
                ((CanvasSizeDispatchBase) this).sizeChanged(width, height);
            }
            return;
        }
        if (inSize) {
            CanvasSizeDispatchMidlet.overlap++;
        }
        inSize = true;
        super.sizeChanged(width, height);
        latestHeight = height;
        CanvasSizeDispatchMidlet.frameworkSizes++;
        if (CanvasSizeDispatchMidlet.frameworkSizes == 1) {
            setFullScreenMode(true);
            setFullScreenMode(true);
        }
        inSize = false;
    }

    protected void keyPressed(int key) {
        virtualLimit = key == '1' ? 3 : -1;
        sizeChanged(getWidth(), getHeight());
        virtualLimit = 0;
    }

    protected void paint(Graphics graphics) {
        if (inSize || latestHeight != getHeight()) {
            CanvasSizeDispatchMidlet.overlap++;
        }
        CanvasSizeDispatchMidlet.paintedHeight = latestHeight;
        graphics.setColor(0x3c7951);
        graphics.fillRect(0, 0, getWidth(), getHeight());
    }
}
