// SPDX-License-Identifier: GPL-3.0-only

import javax.microedition.lcdui.Command;
import javax.microedition.lcdui.CommandListener;
import javax.microedition.lcdui.Display;
import javax.microedition.lcdui.Displayable;
import javax.microedition.lcdui.Graphics;
import javax.microedition.lcdui.game.GameCanvas;
import javax.microedition.midlet.MIDlet;

public final class CanvasModeMidlet extends MIDlet {
    public CanvasModeMidlet() {}

    protected void startApp() {
        Display.getDisplay(this).setCurrent(new CanvasModeView());
    }

    protected void pauseApp() {}
    protected void destroyApp(boolean unconditional) {}
}

final class CanvasModeView extends GameCanvas implements CommandListener {
    private final Command toggle;
    private boolean full;
    private int changes;
    private int paints;
    private int heightSeen;
    private int heightAfterCall;
    private int clipHeight;
    private int badOrder;

    CanvasModeView() {
        super(false);
        toggle = new Command("Toggle", Command.OK, 1);
        addCommand(toggle);
        setCommandListener(this);
    }

    public void commandAction(Command command, Displayable displayable) {
        if (command == toggle && displayable == this) {
            full = !full;
            setFullScreenMode(full);
            heightAfterCall = getHeight();
            setFullScreenMode(full);
        }
    }

    protected void sizeChanged(int width, int height) {
        heightSeen = height;
        changes++;
        if (changes == 2) {
            try {
                Thread.sleep(10);
            } catch (InterruptedException interrupted) {
                badOrder++;
            }
        }
    }

    public void paint(Graphics graphics) {
        paints++;
        if (heightSeen != getHeight()) {
            badOrder++;
        }
        graphics.setClip(0, 0, 128, 128);
        clipHeight = graphics.getClipHeight();
        graphics.setColor(0x315579);
        graphics.fillRect(0, 0, 128, 128);

        Graphics back = getGraphics();
        back.setColor(0x92714f);
        back.fillRect(0, 0, 128, 128);
        flushGraphics(0, getHeight() - 1, getWidth(), 2);
    }
}
