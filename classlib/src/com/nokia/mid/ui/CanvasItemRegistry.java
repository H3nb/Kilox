// SPDX-License-Identifier: GPL-3.0-only
package com.nokia.mid.ui;

import javax.microedition.lcdui.Canvas;
import javax.microedition.lcdui.Font;
import javax.microedition.lcdui.Graphics;

/**
 * Package-private deterministic registry and VM callback dispatcher for
 * attached {@link CanvasItem} / {@link TextEditor} overlays, visible
 * {@link CategoryBar} overlays, and passive {@link TactileFeedback} regions.
 *
 * All state lives on the Java heap so save/load state preserves the entire
 * registry automatically.
 */
final class CanvasItemRegistry {
    static final int POINTER_PRESSED = 1;
    static final int POINTER_RELEASED = 2;
    static final int POINTER_DRAGGED = 3;

    private static final int[] VIEWPORT = new int[4];

    private static CanvasItem[] items = new CanvasItem[0];
    private static CanvasItem[] paintScratch = new CanvasItem[0];
    private static TextEditor focusedEditor;
    private static TextEditor pointerCapturedEditor;

    private CanvasItemRegistry() {}

    static native void nativeSetOverlayActive(boolean active);

    static native void nativeRequestRepaint(Object parent);

    static native boolean nativeIsParentShown(Object parent);

    static native void nativeGetParentViewport(Object parent, int[] outRect);

    static native int nativeGetScreenSize();

    static void syncOverlayActive() {
        boolean active = items.length > 0
            || CategoryBarOverlay.hasVisibleBar()
            || CategoryBarOverlay.isPointerCaptured()
            || TactileFeedback.hasRegisteredAreas();
        nativeSetOverlayActive(active);
    }

    static void attach(CanvasItem item, Object parent) {
        if (item == null || parent == null) {
            return;
        }
        for (int i = 0; i < items.length; i++) {
            if (items[i] == item) {
                if (item.isVisible()) {
                    nativeRequestRepaint(parent);
                }
                syncKeyboardFor(item);
                return;
            }
        }
        CanvasItem[] next = new CanvasItem[items.length + 1];
        for (int i = 0; i < items.length; i++) {
            next[i] = items[i];
        }
        next[items.length] = item;
        items = next;
        syncOverlayActive();
        if (item.isVisible()) {
            nativeRequestRepaint(parent);
        }
        syncKeyboardFor(item);
    }

    static void detach(CanvasItem item, Object previousParent) {
        if (item == null) {
            return;
        }
        int found = -1;
        for (int i = 0; i < items.length; i++) {
            if (items[i] == item) {
                found = i;
                break;
            }
        }
        if (found >= 0) {
            CanvasItem[] next = new CanvasItem[items.length - 1];
            int dst = 0;
            for (int i = 0; i < items.length; i++) {
                if (i != found) {
                    next[dst++] = items[i];
                }
            }
            items = next;
        }
        if (focusedEditor == item) {
            focusedEditor = null;
            VirtualKeyboard.syncFocus(null);
        }
        if (pointerCapturedEditor == item) {
            pointerCapturedEditor = null;
        }
        syncOverlayActive();
        if (previousParent != null) {
            nativeRequestRepaint(previousParent);
        }
    }

    static void onVisibilityChanged(CanvasItem item, boolean visible) {
        if (item == null) {
            return;
        }
        Object parent = item.getParent();
        if (parent != null) {
            nativeRequestRepaint(parent);
        }
        if (!visible && pointerCapturedEditor == item) {
            pointerCapturedEditor = null;
        }
        if (focusedEditor == item) {
            VirtualKeyboard.syncFocus(focusedEditor);
        }
    }

    static void onItemChanged(CanvasItem item) {
        if (item == null) {
            return;
        }
        Object parent = item.getParent();
        if (parent != null && item.isVisible()) {
            nativeRequestRepaint(parent);
        }
        if (focusedEditor == item) {
            VirtualKeyboard.syncFocus(focusedEditor);
        }
    }

    static void setFocused(TextEditor editor, boolean focused) {
        if (editor == null) {
            return;
        }
        if (focused) {
            TextEditor previous = focusedEditor;
            if (previous != null && previous != editor) {
                focusedEditor = editor;
                previous.clearFocusFromRegistry();
            } else {
                focusedEditor = editor;
            }
        } else if (focusedEditor == editor) {
            focusedEditor = null;
        }
        VirtualKeyboard.syncFocus(focusedEditor);
    }

    private static void syncKeyboardFor(CanvasItem item) {
        if (focusedEditor == item) {
            VirtualKeyboard.syncFocus(focusedEditor);
        }
    }

    /**
     * VM callback invoked when a Canvas or CustomItem becomes shown or hidden
     * while overlays are active.
     */
    static void onParentVisibilityChanged(Object parent, boolean shown) {
        if (focusedEditor != null && focusedEditor.getParent() == parent) {
            VirtualKeyboard.syncFocus(shown ? focusedEditor : null);
        }
    }

    /**
     * VM callback invoked right after Canvas.paint(Graphics) or
     * CustomItem.paint(Graphics, int, int) completes.
     */
    static void paintOverlays(Object parent, Graphics g) {
        if (parent == null || g == null) {
            return;
        }
        boolean drawCategoryBar = (parent instanceof Canvas) && CategoryBarOverlay.hasVisibleBar();
        int count = items.length > 0 ? collectVisibleSorted(parent) : 0;
        if (count == 0 && !drawCategoryBar) {
            return;
        }

        int origTx = g.getTranslateX();
        int origTy = g.getTranslateY();
        int origClipX = g.getClipX();
        int origClipY = g.getClipY();
        int origClipW = g.getClipWidth();
        int origClipH = g.getClipHeight();
        int origColor = g.getColor();
        int origAlpha = DirectGraphicsImpl.getGraphicsAlphaComponent(g);
        Font origFont = g.getFont();

        nativeGetParentViewport(parent, VIEWPORT);
        int originX = VIEWPORT[0];
        int originY = VIEWPORT[1];
        int viewW = VIEWPORT[2];
        int viewH = VIEWPORT[3];

        g.translate(originX - origTx, originY - origTy);
        try {
            for (int i = 0; i < count; i++) {
                CanvasItem item = paintScratch[i];
                if (item instanceof TextEditor) {
                    g.setClip(0, 0, viewW, viewH);
                    TextEditorOverlay.paint((TextEditor) item, g);
                }
            }
            if (drawCategoryBar) {
                g.setClip(0, 0, viewW, viewH);
                CategoryBarOverlay.paint(g, viewW, viewH);
            }
        } finally {
            for (int i = 0; i < count; i++) {
                paintScratch[i] = null;
            }
            g.translate(origTx - originX, origTy - originY);
            g.setClip(origClipX, origClipY, origClipW, origClipH);
            if (origFont != null) {
                g.setFont(origFont);
            }
            if (origAlpha == 255) {
                g.setColor(origColor);
            } else {
                DirectGraphicsImpl.setGraphicsARGBColor(g, (origAlpha << 24) | (origColor & 0x00FFFFFF));
            }
        }
    }

    /**
     * VM callback routing pointer events to visible touch-enabled TextEditors.
     *
     * @return {@code true} if the pointer event was consumed by an overlay.
     */
    static boolean dispatchPointer(Object parent, int state, int x, int y) {
        if (parent == null) {
            return false;
        }
        if ((parent instanceof Canvas)
                && (CategoryBarOverlay.hasVisibleBar() || CategoryBarOverlay.isPointerCaptured())) {
            nativeGetParentViewport(parent, VIEWPORT);
            if (CategoryBarOverlay.handlePointer(parent, state, x, y, VIEWPORT[2], VIEWPORT[3])) {
                return true;
            }
        }
        if (items.length > 0) {
            if (state == POINTER_PRESSED) {
                TextEditor hit = hitTestTopmostTextEditor(parent, x, y);
                if (hit != null) {
                    pointerCapturedEditor = hit;
                    hit.setFocus(true);
                    hit.setCaretXY(x - hit.getPositionX(), y - hit.getPositionY());
                    hit.notifyListenerInternal(TextEditorListener.ACTION_PAINT_REQUEST);
                    nativeRequestRepaint(parent);
                    return true;
                }
                pointerCapturedEditor = null;
                if (focusedEditor != null && focusedEditor.getParent() == parent) {
                    focusedEditor.setFocus(false);
                }
            } else if (state == POINTER_DRAGGED) {
                TextEditor captured = pointerCapturedEditor;
                if (captured != null && captured.getParent() == parent && captured.isVisible()) {
                    captured.setCaretXY(x - captured.getPositionX(), y - captured.getPositionY());
                    nativeRequestRepaint(parent);
                    return true;
                }
            } else if (state == POINTER_RELEASED) {
                if (pointerCapturedEditor != null) {
                    pointerCapturedEditor = null;
                    return true;
                }
            }
        }
        if (state == POINTER_PRESSED) {
            TactileFeedback.onPointerPressed(parent, x, y);
        }
        return false;
    }

    /**
     * VM callback routing key press/repeat events to the focused TextEditor
     * or active CategoryBar.
     *
     * @return {@code true} if the key event was handled and consumed.
     */
    static boolean dispatchKey(Object parent, int keyCode, int gameAction) {
        TextEditor editor = focusedEditor;
        if (editor != null
                && editor.getParent() == parent
                && editor.isVisible()
                && editor.hasFocus()
                && editor.isEditable()
                && TextEditorOverlay.handleKey(editor, keyCode, gameAction)) {
            return true;
        }
        if ((parent instanceof Canvas) && CategoryBarOverlay.handleKey(keyCode)) {
            return true;
        }
        return false;
    }

    private static int collectVisibleSorted(Object parent) {
        if (paintScratch.length < items.length) {
            paintScratch = new CanvasItem[items.length];
        }
        int count = 0;
        for (int i = 0; i < items.length; i++) {
            CanvasItem item = items[i];
            if (item != null && item.getParent() == parent && item.isVisible()) {
                paintScratch[count++] = item;
            }
        }
        // Stable insertion sort by ascending zPosition (tie-breaking by insertion order).
        for (int i = 1; i < count; i++) {
            CanvasItem key = paintScratch[i];
            int keyZ = key.getZPosition();
            int j = i - 1;
            while (j >= 0 && paintScratch[j].getZPosition() > keyZ) {
                paintScratch[j + 1] = paintScratch[j];
                j--;
            }
            paintScratch[j + 1] = key;
        }
        return count;
    }

    private static TextEditor hitTestTopmostTextEditor(Object parent, int x, int y) {
        TextEditor best = null;
        int bestZ = -1;
        for (int i = 0; i < items.length; i++) {
            CanvasItem item = items[i];
            if (!(item instanceof TextEditor)) {
                continue;
            }
            TextEditor editor = (TextEditor) item;
            if (editor.getParent() != parent || !editor.isVisible() || !editor.isTouchEnabled()) {
                continue;
            }
            int ex = editor.getPositionX();
            int ey = editor.getPositionY();
            int ew = editor.getWidth();
            int eh = editor.getHeight();
            if (x >= ex && y >= ey && x < ex + ew && y < ey + eh) {
                int z = editor.getZPosition();
                // >= picks higher zPosition and breaks ties in favor of later insertion order.
                if (best == null || z >= bestZ) {
                    best = editor;
                    bestZ = z;
                }
            }
        }
        return best;
    }
}
