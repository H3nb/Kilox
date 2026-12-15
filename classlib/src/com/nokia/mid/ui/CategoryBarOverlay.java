// SPDX-License-Identifier: GPL-3.0-only
package com.nokia.mid.ui;

import javax.microedition.lcdui.Font;
import javax.microedition.lcdui.Graphics;
import javax.microedition.lcdui.Image;

/**
 * Package-private layout, rendering, and input dispatcher for the active
 * visible {@link CategoryBar} overlay.
 */
final class CategoryBarOverlay {
    static final int MAX_ELEMENTS = 4;

    private static final int DEFAULT_BAR_HEIGHT = 36;
    private static final int DEFAULT_ICON_SIZE = 24;
    private static final int DEFAULT_BG_COLOR = 0x00222630;
    private static final int DEFAULT_HL_COLOR = 0x003377CC;
    private static final int BORDER_COLOR = 0x00555B66;
    private static final int BACK_SOFTKEY = -7;

    private static CategoryBar activeBar;
    private static boolean pointerCaptured;
    private static boolean sizeChangedSuppressed;

    private CategoryBarOverlay() {}

    static int screenWidth() {
        int packed = CanvasItemRegistry.nativeGetScreenSize();
        int w = (packed >>> 16) & 0xFFFF;
        return w > 0 ? w : 240;
    }

    static int screenHeight() {
        int packed = CanvasItemRegistry.nativeGetScreenSize();
        int h = packed & 0xFFFF;
        return h > 0 ? h : 320;
    }

    static int barHeightFor(int screenH) {
        int h = DEFAULT_BAR_HEIGHT;
        if (screenH > 0 && h > screenH) {
            h = screenH;
        }
        return h < 1 ? 1 : h;
    }

    static int[] defaultBoundingBox() {
        int sw = screenWidth();
        int sh = screenHeight();
        return new int[] { 0, 0, sw, barHeightFor(sh) };
    }

    static int bestImageWidth(int imageType) {
        if (imageType == CategoryBar.IMAGE_TYPE_BACKGROUND) {
            return screenWidth();
        }
        if (imageType == CategoryBar.IMAGE_TYPE_ICON) {
            return iconDimension();
        }
        throw new IllegalArgumentException();
    }

    static int bestImageHeight(int imageType) {
        if (imageType == CategoryBar.IMAGE_TYPE_BACKGROUND) {
            return barHeightFor(screenHeight());
        }
        if (imageType == CategoryBar.IMAGE_TYPE_ICON) {
            return iconDimension();
        }
        throw new IllegalArgumentException();
    }

    static void setSizeChangedSuppressed(boolean suppress) {
        sizeChangedSuppressed = suppress;
    }

    static boolean isSizeChangedSuppressed() {
        return sizeChangedSuppressed;
    }

    static boolean hasVisibleBar() {
        return activeBar != null && activeBar.getVisibility();
    }

    static boolean isPointerCaptured() {
        return pointerCaptured;
    }

    static void activate(CategoryBar bar) {
        if (bar == null || bar.getElementCountInternal() <= 0) {
            return;
        }
        CategoryBar prev = activeBar;
        if (prev != null && prev != bar) {
            prev.hideFromOverlay();
        }
        activeBar = bar;
        CanvasItemRegistry.syncOverlayActive();
        CanvasItemRegistry.nativeRequestRepaint(null);
    }

    static void deactivate(CategoryBar bar) {
        if (activeBar == bar) {
            activeBar = null;
            CanvasItemRegistry.syncOverlayActive();
            CanvasItemRegistry.nativeRequestRepaint(null);
        }
    }

    static void onBarChanged(CategoryBar bar) {
        if (bar != null && activeBar == bar) {
            CanvasItemRegistry.nativeRequestRepaint(null);
        }
    }

    static void paint(Graphics g, int viewW, int viewH) {
        CategoryBar bar = activeBar;
        if (bar == null || !bar.getVisibility()) {
            return;
        }
        int count = bar.getElementCountInternal();
        if (count <= 0 || viewW <= 0 || viewH <= 0) {
            return;
        }
        int barH = barHeightFor(viewH);
        int contentH = barH > 1 ? barH - 1 : barH;

        g.setClip(0, 0, viewW, barH);
        int bgRaw = bar.getBackgroundColourInternal();
        int bgColor = bgRaw == CategoryBar.DEFAULT_BACKGROUND
            ? DEFAULT_BG_COLOR
            : (bgRaw & 0x00FFFFFF);
        g.setColor(bgColor);
        g.fillRect(0, 0, viewW, barH);

        Image bgImage = bar.getBackgroundImageInternal();
        if (bgImage != null) {
            g.drawImage(bgImage, 0, 0, Graphics.TOP | Graphics.LEFT);
        }
        if (barH >= 2) {
            g.setColor(BORDER_COLOR);
            g.fillRect(0, barH - 1, viewW, 1);
        }

        int hlRaw = bar.getHighlightColourInternal();
        int hlColor = hlRaw == CategoryBar.DEFAULT_HIGHLIGHT_COLOUR
            ? DEFAULT_HL_COLOR
            : (hlRaw & 0x00FFFFFF);
        Font font = Font.getFont(Font.FACE_SYSTEM, Font.STYLE_PLAIN, Font.SIZE_SMALL);
        g.setFont(font);
        int fontH = font.getHeight();
        int selected = bar.getSelectedIndex();
        int mode = bar.getElementModeInternal();
        boolean showIcon = mode == CategoryBar.ELEMENT_MODE_ICON_ONLY
            || mode == CategoryBar.ELEMENT_MODE_ICON_AND_LABEL;
        boolean showLabel = mode == CategoryBar.ELEMENT_MODE_LABEL_ONLY
            || mode == CategoryBar.ELEMENT_MODE_ICON_AND_LABEL;

        for (int i = 0; i < count; i++) {
            int cellX = (i * viewW) / count;
            int cellW = (((i + 1) * viewW) / count) - cellX;
            if (cellW <= 0) {
                continue;
            }
            g.setClip(cellX, 0, cellW, contentH);
            boolean isSel = (i == selected);
            if (isSel) {
                g.setColor(hlColor);
                g.fillRect(cellX, 0, cellW, contentH);
            }

            Image icon = null;
            if (showIcon) {
                if (isSel) {
                    icon = bar.getSelectedIconInternal(i);
                    if (icon == null) {
                        icon = bar.getUnselectedIconInternal(i);
                    }
                } else {
                    icon = bar.getUnselectedIconInternal(i);
                }
            }
            String label = showLabel ? bar.getLabelInternal(i) : null;
            if (label != null && label.length() == 0) {
                label = null;
            }

            if (icon != null && label != null) {
                int iconW = icon.getWidth();
                int iconH = icon.getHeight();
                int totalH = iconH + 1 + fontH;
                int iy = totalH <= contentH ? (contentH - totalH) / 2 : 1;
                int ix = cellX + ((cellW - iconW) / 2);
                g.drawImage(icon, ix, iy, Graphics.TOP | Graphics.LEFT);
                int ly = iy + iconH + 1;
                if (ly + fontH > contentH) {
                    ly = contentH - fontH;
                }
                if (ly < 0) {
                    ly = 0;
                }
                g.setColor(contrastTextColor(isSel ? hlColor : bgColor));
                g.drawString(label, cellX + (cellW / 2), ly, Graphics.TOP | Graphics.HCENTER);
            } else if (icon != null) {
                int ix = cellX + ((cellW - icon.getWidth()) / 2);
                int iy = (contentH - icon.getHeight()) / 2;
                g.drawImage(icon, ix, iy, Graphics.TOP | Graphics.LEFT);
            } else if (label != null) {
                int ly = (contentH - fontH) / 2;
                if (ly < 0) {
                    ly = 0;
                }
                g.setColor(contrastTextColor(isSel ? hlColor : bgColor));
                g.drawString(label, cellX + (cellW / 2), ly, Graphics.TOP | Graphics.HCENTER);
            }
        }
    }

    static boolean handlePointer(
            Object parent,
            int state,
            int x,
            int y,
            int viewW,
            int viewH) {
        if (state == CanvasItemRegistry.POINTER_PRESSED) {
            CategoryBar bar = activeBar;
            if (bar == null || !bar.getVisibility()) {
                pointerCaptured = false;
                return false;
            }
            int barH = barHeightFor(viewH);
            int count = bar.getElementCountInternal();
            if (count > 0 && viewW > 0 && x >= 0 && y >= 0 && x < viewW && y < barH) {
                int index = (x * count) / viewW;
                if (index < 0) {
                    index = 0;
                } else if (index >= count) {
                    index = count - 1;
                }
                pointerCaptured = true;
                bar.selectFromInteraction(parent, index);
                return true;
            }
            pointerCaptured = false;
            return false;
        }
        if (state == CanvasItemRegistry.POINTER_DRAGGED) {
            return pointerCaptured;
        }
        if (state == CanvasItemRegistry.POINTER_RELEASED) {
            if (pointerCaptured) {
                pointerCaptured = false;
                CanvasItemRegistry.syncOverlayActive();
                return true;
            }
            return false;
        }
        return false;
    }

    static boolean handleKey(int keyCode) {
        CategoryBar bar = activeBar;
        if (bar == null || !bar.getVisibility()) {
            return false;
        }
        if (keyCode == BACK_SOFTKEY) {
            ElementListener l = bar.getListenerInternal();
            if (l != null) {
                l.notifyElementSelected(bar, ElementListener.BACK);
                return true;
            }
        }
        return false;
    }

    private static int iconDimension() {
        int barH = barHeightFor(screenHeight());
        int maxIcon = barH > 4 ? barH - 4 : barH;
        int dim = DEFAULT_ICON_SIZE < maxIcon ? DEFAULT_ICON_SIZE : maxIcon;
        return dim < 1 ? 1 : dim;
    }

    private static int contrastTextColor(int rgb) {
        int r = (rgb >>> 16) & 0xFF;
        int g = (rgb >>> 8) & 0xFF;
        int b = rgb & 0xFF;
        int lum = (r * 3 + g * 6 + b) / 10;
        return lum >= 140 ? 0x00000000 : 0x00FFFFFF;
    }
}
