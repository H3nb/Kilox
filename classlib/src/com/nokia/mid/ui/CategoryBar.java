// SPDX-License-Identifier: GPL-3.0-only
package com.nokia.mid.ui;

import javax.microedition.lcdui.Image;

/**
 * Clean-room Nokia UI 1.6 visual interactive CategoryBar overlay.
 */
public class CategoryBar {
    public static final int IMAGE_TYPE_BACKGROUND = 1;
    public static final int IMAGE_TYPE_ICON = 2;
    public static final int DEFAULT_HIGHLIGHT_COLOUR = 0;
    public static final int DEFAULT_BACKGROUND = 0;
    public static final int ELEMENT_MODE_ICON_ONLY = 1;
    public static final int ELEMENT_MODE_ICON_AND_LABEL = 2;
    public static final int ELEMENT_MODE_LABEL_ONLY = 3;

    private final Image[] unselectedIcons;
    private final Image[] selectedIcons;
    private final String[] labels;
    private final int elementCount;
    private final int elementMode;

    private int selectedIndex;
    private boolean visible;
    private ElementListener listener;
    private int backgroundColour;
    private Image backgroundImage;
    private int highlightColour;
    private boolean transitionSupport;

    public CategoryBar(Image[] unselectedIcons, Image[] selectedIcons, String[] labels) {
        int count = -1;
        if (unselectedIcons != null) {
            count = unselectedIcons.length;
        }
        if (selectedIcons != null) {
            if (count >= 0 && selectedIcons.length != count) {
                throw new IllegalArgumentException();
            }
            count = selectedIcons.length;
        }
        if (labels != null) {
            if (count >= 0 && labels.length != count) {
                throw new IllegalArgumentException();
            }
            count = labels.length;
        }
        if (count < 0) {
            count = 0;
        }
        this.elementCount = count;
        this.unselectedIcons = new Image[count];
        this.selectedIcons = new Image[count];
        this.labels = new String[count];
        for (int i = 0; i < count; i++) {
            if (unselectedIcons != null) {
                this.unselectedIcons[i] = unselectedIcons[i];
            }
            if (selectedIcons != null) {
                this.selectedIcons[i] = selectedIcons[i];
            }
            if (labels != null) {
                this.labels[i] = labels[i];
            }
        }
        this.elementMode = ELEMENT_MODE_ICON_AND_LABEL;
        this.selectedIndex = 0;
        this.visible = false;
        this.backgroundColour = DEFAULT_BACKGROUND;
        this.highlightColour = DEFAULT_HIGHLIGHT_COLOUR;
    }

    public CategoryBar(IconCommand[] icons, boolean visible) {
        this(icons, visible, ELEMENT_MODE_ICON_AND_LABEL);
    }

    public CategoryBar(IconCommand[] icons, boolean visible, int mode) {
        if (icons == null) {
            throw new NullPointerException();
        }
        if (mode != ELEMENT_MODE_ICON_ONLY
                && mode != ELEMENT_MODE_ICON_AND_LABEL
                && mode != ELEMENT_MODE_LABEL_ONLY) {
            throw new IllegalArgumentException();
        }
        int count = icons.length;
        this.elementCount = count;
        this.unselectedIcons = new Image[count];
        this.selectedIcons = new Image[count];
        this.labels = new String[count];
        for (int i = 0; i < count; i++) {
            IconCommand cmd = icons[i];
            if (cmd == null) {
                throw new NullPointerException();
            }
            this.unselectedIcons[i] = cmd.getIcon();
            this.selectedIcons[i] = cmd.getSelectedIcon();
            this.labels[i] = cmd.getLabel();
        }
        this.elementMode = mode;
        this.selectedIndex = 0;
        this.visible = false;
        this.backgroundColour = DEFAULT_BACKGROUND;
        this.highlightColour = DEFAULT_HIGHLIGHT_COLOUR;
        if (visible) {
            setVisibility(true);
        }
    }

    public static int getMaxElements() {
        return CategoryBarOverlay.MAX_ELEMENTS;
    }

    public static int getBestImageWidth(int imageType) {
        return CategoryBarOverlay.bestImageWidth(imageType);
    }

    public static int getBestImageHeight(int imageType) {
        return CategoryBarOverlay.bestImageHeight(imageType);
    }

    public static int[] getDefaultBoundingBox() {
        return CategoryBarOverlay.defaultBoundingBox();
    }

    public static void suppressSizeChanged(boolean suppressSizeChange) {
        CategoryBarOverlay.setSizeChangedSuppressed(suppressSizeChange);
    }

    public boolean getVisibility() {
        return this.visible && this.elementCount > 0;
    }

    public void setVisibility(boolean visibility) {
        this.visible = visibility;
        if (visibility) {
            CategoryBarOverlay.activate(this);
        } else {
            CategoryBarOverlay.deactivate(this);
        }
    }

    public int getSelectedIndex() {
        return this.selectedIndex;
    }

    public void setSelectedIndex(int index) {
        if (this.elementCount == 0) {
            if (index != 0) {
                throw new IllegalArgumentException();
            }
            this.selectedIndex = 0;
            return;
        }
        if (index < 0 || index >= this.elementCount) {
            throw new IllegalArgumentException();
        }
        this.selectedIndex = index;
        CategoryBarOverlay.onBarChanged(this);
    }

    public void setElementListener(ElementListener listener) {
        this.listener = listener;
    }

    public void setElementProperties(int index, Image unselectedIcon, Image selectedIcon, String label) {
        if (index < 0 || index >= this.elementCount) {
            throw new IllegalArgumentException();
        }
        this.unselectedIcons[index] = unselectedIcon;
        this.selectedIcons[index] = selectedIcon;
        this.labels[index] = label;
        CategoryBarOverlay.onBarChanged(this);
    }

    public void setBackgroundColour(int colour) {
        this.backgroundColour = colour;
        CategoryBarOverlay.onBarChanged(this);
    }

    public void setBackgroundImage(Image image) {
        this.backgroundImage = image;
        CategoryBarOverlay.onBarChanged(this);
    }

    public void setHighlightColour(int colour) {
        this.highlightColour = colour;
        CategoryBarOverlay.onBarChanged(this);
    }

    public void setTransitionSupport(boolean transitionSupport) {
        this.transitionSupport = transitionSupport;
    }

    int getElementCountInternal() {
        return this.elementCount;
    }

    int getElementModeInternal() {
        return this.elementMode;
    }

    Image getUnselectedIconInternal(int index) {
        return this.unselectedIcons[index];
    }

    Image getSelectedIconInternal(int index) {
        return this.selectedIcons[index];
    }

    String getLabelInternal(int index) {
        return this.labels[index];
    }

    int getBackgroundColourInternal() {
        return this.backgroundColour;
    }

    Image getBackgroundImageInternal() {
        return this.backgroundImage;
    }

    int getHighlightColourInternal() {
        return this.highlightColour;
    }

    ElementListener getListenerInternal() {
        return this.listener;
    }

    void hideFromOverlay() {
        this.visible = false;
    }

    void selectFromInteraction(Object parent, int index) {
        this.selectedIndex = index;
        CanvasItemRegistry.nativeRequestRepaint(parent);
        ElementListener l = this.listener;
        if (l != null) {
            l.notifyElementSelected(this, index);
        }
    }
}
