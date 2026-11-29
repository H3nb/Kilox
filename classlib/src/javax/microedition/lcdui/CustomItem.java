// SPDX-License-Identifier: GPL-3.0-only
package javax.microedition.lcdui;

/** Clean-room MIDP 2.0 CustomItem base class. */
public abstract class CustomItem extends Item {
    protected static final int TRAVERSE_HORIZONTAL = 1;
    protected static final int TRAVERSE_VERTICAL = 2;
    protected static final int KEY_PRESS = 4;
    protected static final int KEY_RELEASE = 8;
    protected static final int KEY_REPEAT = 16;
    protected static final int POINTER_PRESS = 32;
    protected static final int POINTER_RELEASE = 64;
    protected static final int POINTER_DRAG = 128;
    protected static final int NONE = 0;

    protected CustomItem(String label) {
        super();
        setLabel(label);
    }

    public int getGameAction(int keyCode) {
        if (keyCode == 0) {
            throw new IllegalArgumentException();
        }
        switch (keyCode) {
            case -1:
            case 50:
                return 1; // Canvas.UP
            case -2:
            case 56:
                return 6; // Canvas.DOWN
            case -3:
            case 52:
                return 2; // Canvas.LEFT
            case -4:
            case 54:
                return 5; // Canvas.RIGHT
            case -5:
            case 53:
                return 8; // Canvas.FIRE
            case 49:
                return 9; // Canvas.GAME_A
            case 51:
                return 10; // Canvas.GAME_B
            case 55:
                return 11; // Canvas.GAME_C
            case 57:
                return 12; // Canvas.GAME_D
            default:
                return 0;
        }
    }

    protected final int getInteractionModes() {
        return KEY_PRESS | KEY_RELEASE | POINTER_PRESS | POINTER_RELEASE | POINTER_DRAG;
    }

    protected abstract int getMinContentWidth();
    protected abstract int getMinContentHeight();
    protected abstract int getPrefContentWidth(int height);
    protected abstract int getPrefContentHeight(int width);

    protected void sizeChanged(int w, int h) {}

    protected final void invalidate() {}

    protected abstract void paint(Graphics g, int w, int h);

    protected final void repaint() {}

    protected final void repaint(int x, int y, int w, int h) {}

    protected boolean traverse(int dir, int viewportWidth, int viewportHeight, int[] visRect_inout) {
        return false;
    }

    protected void traverseOut() {}

    protected void keyPressed(int keyCode) {}
    protected void keyReleased(int keyCode) {}
    protected void keyRepeated(int keyCode) {}
    protected void pointerPressed(int x, int y) {}
    protected void pointerReleased(int x, int y) {}
    protected void pointerDragged(int x, int y) {}
    protected void showNotify() {}
    protected void hideNotify() {}
}
