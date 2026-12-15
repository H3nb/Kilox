// SPDX-License-Identifier: GPL-3.0-only
package com.nokia.mid.ui;

import javax.microedition.lcdui.Canvas;
import javax.microedition.lcdui.CustomItem;
import javax.microedition.lcdui.Graphics;

/**
 * Clean-room Nokia UI 1.4+ CanvasItem base class for Canvas/CustomItem overlays.
 */
public abstract class CanvasItem {
    public static final int SCALE_NOT_ALLOWED = 0;
    public static final int SCALE_NEAREST = 1;
    public static final int SCALE_AVERAGE = 2;

    private static int nextAutoZPosition = 1;

    private Object parent;
    private int x;
    private int y;
    private int width;
    private int height;
    private boolean visible;
    private int zPosition;
    private int scaleMode;
    private boolean aspectRatioPreserved;
    private int anchor;

    protected CanvasItem() {
        this.scaleMode = SCALE_NOT_ALLOWED;
        this.anchor = Graphics.TOP | Graphics.LEFT;
    }

    public void setParent(Object theParent) {
        if (theParent == null) {
            Object oldParent = this.parent;
            this.parent = null;
            if (oldParent != null) {
                CanvasItemRegistry.detach(this, oldParent);
            }
            return;
        }
        if (!(theParent instanceof Canvas) && !(theParent instanceof CustomItem)) {
            throw new IllegalArgumentException();
        }
        if (this.parent != null && this.parent != theParent) {
            throw new IllegalArgumentException();
        }
        if (this.parent == null) {
            this.zPosition = nextAutoZPosition++;
        }
        this.parent = theParent;
        CanvasItemRegistry.attach(this, theParent);
    }

    public Object getParent() {
        return this.parent;
    }

    public void setSize(int width, int height) {
        if (width < 1 || height < 1) {
            throw new IllegalArgumentException();
        }
        this.width = width;
        this.height = height;
        CanvasItemRegistry.onItemChanged(this);
    }

    public void setSize(int x, int y, int width, int height) {
        setSize(width, height);
        setPosition(x, y);
    }

    public void scale(int width, int height) {
        if (width < 1 || height < 1) {
            throw new IllegalArgumentException();
        }
        if (this.scaleMode == SCALE_NOT_ALLOWED) {
            return;
        }
        if (this.aspectRatioPreserved && this.width > 0 && this.height > 0) {
            int scaledW = width;
            int scaledH = (int) (((long) this.height * (long) width) / (long) this.width);
            if (scaledH > height) {
                scaledH = height;
                scaledW = (int) (((long) this.width * (long) height) / (long) this.height);
            }
            this.width = scaledW < 1 ? 1 : scaledW;
            this.height = scaledH < 1 ? 1 : scaledH;
        } else {
            this.width = width;
            this.height = height;
        }
    }

    public void scale(int x, int y, int width, int height) {
        scale(width, height);
        setPosition(x, y);
    }

    public void setScalingMode(int scaleMode, boolean aspectRatioPreserved, int anchor) {
        if (scaleMode != SCALE_NOT_ALLOWED
                && scaleMode != SCALE_NEAREST
                && scaleMode != SCALE_AVERAGE) {
            throw new IllegalArgumentException();
        }
        int validAnchorBits = Graphics.TOP
            | Graphics.BOTTOM
            | Graphics.VCENTER
            | Graphics.LEFT
            | Graphics.RIGHT
            | Graphics.HCENTER;
        if (anchor != 0 && (anchor & ~validAnchorBits) != 0) {
            throw new IllegalArgumentException();
        }
        this.scaleMode = scaleMode;
        this.aspectRatioPreserved = aspectRatioPreserved;
        this.anchor = anchor == 0 ? (Graphics.TOP | Graphics.LEFT) : anchor;
    }

    public int getWidth() {
        return this.width;
    }

    public int getHeight() {
        return this.height;
    }

    public void setPosition(int x, int y) {
        this.x = x;
        this.y = y;
        CanvasItemRegistry.onItemChanged(this);
    }

    public int getPositionX() {
        return this.x;
    }

    public int getPositionY() {
        return this.y;
    }

    public void setVisible(boolean visible) {
        boolean changed = this.visible != visible;
        this.visible = visible;
        if (changed) {
            CanvasItemRegistry.onVisibilityChanged(this, visible);
        }
    }

    public boolean isVisible() {
        return this.visible;
    }

    public void setZPosition(int z) {
        if (z < 0) {
            throw new IllegalArgumentException();
        }
        this.zPosition = z;
        CanvasItemRegistry.onItemChanged(this);
    }

    public int getZPosition() {
        return this.zPosition;
    }

    protected int getAnchor() {
        return this.anchor;
    }
}
