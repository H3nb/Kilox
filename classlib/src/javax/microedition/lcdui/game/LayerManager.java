// SPDX-License-Identifier: GPL-3.0-only
package javax.microedition.lcdui.game;

import javax.microedition.lcdui.Graphics;

/**
 * Clean-room MIDP 2.0 LayerManager implementation in pure Java.
 */
public class LayerManager {
    private Layer[] layers;
    private int count;
    private int viewX;
    private int viewY;
    private int viewWidth;
    private int viewHeight;

    public LayerManager() {
        this.layers = new Layer[4];
        this.count = 0;
        this.viewX = 0;
        this.viewY = 0;
        this.viewWidth = 0x7fffffff;
        this.viewHeight = 0x7fffffff;
    }

    public void append(Layer l) {
        if (l == null) {
            throw new NullPointerException();
        }
        removeInternal(l);
        insertInternal(l, this.count);
    }

    public void insert(Layer l, int index) {
        if (l == null) {
            throw new NullPointerException();
        }
        int existing = indexOf(l);
        int targetCount = existing >= 0 ? this.count - 1 : this.count;
        if (index < 0 || index > targetCount) {
            throw new IndexOutOfBoundsException();
        }
        if (existing >= 0) {
            removeAt(existing);
        }
        insertInternal(l, index);
    }

    public Layer getLayerAt(int index) {
        if (index < 0 || index >= this.count) {
            throw new IndexOutOfBoundsException();
        }
        return this.layers[index];
    }

    public int getSize() {
        return this.count;
    }

    public void remove(Layer l) {
        if (l == null) {
            throw new NullPointerException();
        }
        removeInternal(l);
    }

    public void setViewWindow(int x, int y, int width, int height) {
        if (width < 0 || height < 0) {
            throw new IllegalArgumentException();
        }
        this.viewX = x;
        this.viewY = y;
        this.viewWidth = width;
        this.viewHeight = height;
    }

    public void paint(Graphics g, int x, int y) {
        if (g == null) {
            throw new NullPointerException();
        }
        int clipX = g.getClipX();
        int clipY = g.getClipY();
        int clipW = g.getClipWidth();
        int clipH = g.getClipHeight();
        int dx = x - this.viewX;
        int dy = y - this.viewY;

        g.clipRect(x, y, this.viewWidth, this.viewHeight);
        g.translate(dx, dy);
        try {
            for (int i = this.count - 1; i >= 0; i--) {
                Layer layer = this.layers[i];
                if (layer.isVisible()) {
                    layer.paint(g);
                }
            }
        } finally {
            g.translate(-dx, -dy);
            g.setClip(clipX, clipY, clipW, clipH);
        }
    }

    private int indexOf(Layer l) {
        for (int i = 0; i < this.count; i++) {
            if (this.layers[i] == l) {
                return i;
            }
        }
        return -1;
    }

    private void removeInternal(Layer l) {
        int existing = indexOf(l);
        if (existing >= 0) {
            removeAt(existing);
        }
    }

    private void removeAt(int index) {
        int last = this.count - 1;
        for (int i = index; i < last; i++) {
            this.layers[i] = this.layers[i + 1];
        }
        this.layers[last] = null;
        this.count = last;
    }

    private void insertInternal(Layer l, int index) {
        if (this.count == this.layers.length) {
            Layer[] grown = new Layer[this.layers.length * 2];
            for (int i = 0; i < this.count; i++) {
                grown[i] = this.layers[i];
            }
            this.layers = grown;
        }
        for (int i = this.count; i > index; i--) {
            this.layers[i] = this.layers[i - 1];
        }
        this.layers[index] = l;
        this.count++;
    }
}
