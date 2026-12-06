// SPDX-License-Identifier: GPL-3.0-only
package com.nokia.mid.ui;

import javax.microedition.lcdui.Image;

/**
 * Clean-room Nokia UI CategoryBar OS-specific boundary stub.
 *
 * System property `com.nokia.mid.ui.categorybar` honestly reports `"false"`.
 */
public class CategoryBar {
    public static final int IMAGE_TYPE_BACKGROUND = 1;
    public static final int IMAGE_TYPE_ICON = 2;
    public static final int DEFAULT_HIGHLIGHT_COLOUR = 0;
    public static final int DEFAULT_BACKGROUND = 0;

    private int selectedIndex;

    public CategoryBar(Image[] unselectedIcons, Image[] selectedIcons, String[] labels) {
        this.selectedIndex = 0;
    }

    public static int getMaxElements() {
        return 0;
    }

    public static int getBestImageWidth(int imageType) {
        return 0;
    }

    public static int getBestImageHeight(int imageType) {
        return 0;
    }

    public static int[] getDefaultBoundingBox() {
        return new int[] { 0, 0, 0, 0 };
    }

    public static void suppressSizeChanged(boolean suppressSizeChange) {
    }

    public boolean getVisibility() {
        return false;
    }

    public void setVisibility(boolean visibility) {
    }

    public int getSelectedIndex() {
        return this.selectedIndex;
    }

    public void setSelectedIndex(int index) {
        if (index >= 0) {
            this.selectedIndex = index;
        }
    }

    public void setElementListener(ElementListener listener) {
    }

    public void setElementProperties(int index, Image unselectedIcon, Image selectedIcon, String label) {
    }

    public void setBackgroundColour(int colour) {
    }

    public void setBackgroundImage(Image image) {
    }

    public void setHighlightColour(int colour) {
    }

    public void setTransitionSupport(boolean transitionSupport) {
    }
}
