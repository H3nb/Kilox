// SPDX-License-Identifier: GPL-3.0-only
import javax.microedition.lcdui.Canvas;
import javax.microedition.lcdui.Display;
import javax.microedition.lcdui.game.GameCanvas;
import javax.microedition.midlet.MIDlet;

public final class CanvasKeysMidlet extends MIDlet {
    static int verified;
    static IllegalArgumentException badAction;
    static IllegalArgumentException badKey;

    protected void startApp() {
        GameKeysCanvas canvas = new GameKeysCanvas();
        canvas.checkMapping();
        Display.getDisplay(this).setCurrent(canvas);
    }

    protected void pauseApp() {}
    protected void destroyApp(boolean unconditional) {}
}

final class GameKeysCanvas extends GameCanvas {
    int action;
    int mask;

    public GameKeysCanvas() { super(false); }

    public int getKeyCode(int value) {
        return value == UP ? KEY_NUM2 : super.getKeyCode(value);
    }

    public void checkMapping() {
        Canvas view = this;
        if (view.getKeyCode(UP) != KEY_NUM2 || super.getKeyCode(UP) != -1) return;
        int[] actions = {UP, DOWN, LEFT, RIGHT, FIRE, GAME_A, GAME_B, GAME_C, GAME_D};
        for (int index = 0; index < actions.length; index++) {
            int expected = actions[index];
            if (getGameAction(super.getKeyCode(expected)) != expected) return;
        }
        if (getGameAction(KEY_NUM2) != UP || getGameAction(KEY_NUM4) != LEFT
                || getGameAction(KEY_NUM6) != RIGHT || getGameAction(KEY_NUM8) != DOWN
                || getGameAction(KEY_NUM5) != FIRE || getGameAction(KEY_NUM0) != 0
                || getGameAction(KEY_STAR) != 0 || getGameAction(KEY_POUND) != 0) return;
        try {
            view.getKeyCode(0);
            return;
        } catch (IllegalArgumentException expected) {
            CanvasKeysMidlet.badAction = expected;
        }
        try {
            getGameAction(-1000);
            return;
        } catch (IllegalArgumentException expected) {
            CanvasKeysMidlet.badKey = expected;
        }
        CanvasKeysMidlet.verified = 1;
    }

    protected void keyPressed(int key) {
        action = getGameAction(key);
        mask = getKeyStates();
    }

    protected void keyReleased(int key) {
        action = getGameAction(key);
        mask = getKeyStates();
    }
}
