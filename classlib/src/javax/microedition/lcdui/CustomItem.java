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

    private int _kiloxW;
    private int _kiloxH;
    private boolean _kiloxMeasured;
    private boolean _kiloxDirty = true;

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
        return KEY_PRESS | KEY_RELEASE | KEY_REPEAT | POINTER_PRESS | POINTER_RELEASE | POINTER_DRAG;
    }

    protected final void _kiloxMeasure(int availWidth, int availHeight) {
        int maxW = availWidth > 0 ? availWidth : 1;
        int maxH = availHeight > 0 ? availHeight : 1;
        int minW = getMinContentWidth();
        int minH = getMinContentHeight();
        int prefW = getPrefContentWidth(-1);
        int w = prefW > minW ? prefW : minW;
        if (w < 1) {
            w = 1;
        }
        if (w > maxW) {
            w = maxW;
        }
        int prefH = getPrefContentHeight(w);
        int h = prefH > minH ? prefH : minH;
        if (h < 1) {
            h = 1;
        }
        if (h > maxH) {
            h = maxH;
        }
        boolean changed = !_kiloxMeasured || w != _kiloxW || h != _kiloxH;
        _kiloxW = w;
        _kiloxH = h;
        _kiloxMeasured = true;
        _kiloxDirty = true;
        if (changed) {
            sizeChanged(w, h);
        }
    }

    protected abstract int getMinContentWidth();
    protected abstract int getMinContentHeight();
    protected abstract int getPrefContentWidth(int height);
    protected abstract int getPrefContentHeight(int width);

    protected void sizeChanged(int w, int h) {}

    protected final void invalidate() {
        _kiloxMeasured = false;
        _kiloxDirty = true;
        LcduiBridge.notifyItemDirty(this);
    }

    protected abstract void paint(Graphics g, int w, int h);

    protected final void repaint() {
        _kiloxDirty = true;
        LcduiBridge.notifyItemDirty(this);
    }

    protected final void repaint(int x, int y, int w, int h) {
        _kiloxDirty = true;
        LcduiBridge.notifyItemDirty(this);
    }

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
