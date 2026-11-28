// SPDX-License-Identifier: GPL-3.0-only
import javax.microedition.lcdui.Graphics;
import javax.microedition.lcdui.game.GameCanvas;

public final class GameCanvasProof extends GameCanvas {
    public Graphics firstGraphics;
    public Graphics secondGraphics;
    public int firstKeyStates;
    public int secondKeyStates;
    public int paintCalls;
    public int keyPressedCalls;

    public GameCanvasProof() { super(true); }

    public void prepareGraphics() {
        firstGraphics = getGraphics();
        secondGraphics = getGraphics();
        firstGraphics.translate(1, 0);
        firstGraphics.setColor(0xff0000);
        firstGraphics.fillRect(0, 0, 1, 1);
        secondGraphics.fillRect(2, 0, 1, 1);
    }

    public void pollKeysAndFlush() {
        firstKeyStates = getKeyStates();
        secondKeyStates = getKeyStates();
        secondGraphics.setColor(0x0000ff);
        secondGraphics.fillRect(0, 0, 1, 1);
        secondGraphics.setColor(0x00ff00);
        secondGraphics.fillRect(3, 0, 1, 1);
        flushGraphics(3, 0, 20, 1);
    }

    public void paint(Graphics graphics) {
        paintCalls++;
        super.paint(graphics);
    }

    protected void keyPressed(int code) {
        super.keyPressed(code);
        keyPressedCalls++;
        if (code == 49) pollKeysAndFlush();
        else if (code == 35) repaint();
        else if (code == 42) flushGraphics();
    }
}
