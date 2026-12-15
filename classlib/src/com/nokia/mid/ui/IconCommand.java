// SPDX-License-Identifier: GPL-3.0-only
package com.nokia.mid.ui;

import javax.microedition.lcdui.Command;
import javax.microedition.lcdui.Image;

/**
 * Clean-room Nokia UI 1.6 IconCommand extending MIDP Command with optional
 * unselected and selected icons.
 */
public class IconCommand extends Command {
    private final Image icon;
    private final Image selectedIcon;

    public IconCommand(String shortLabel, Image icon, int commandType, int priority) {
        this(shortLabel, null, icon, null, commandType, priority);
    }

    public IconCommand(
            String shortLabel,
            String longLabel,
            Image icon,
            int commandType,
            int priority) {
        this(shortLabel, longLabel, icon, null, commandType, priority);
    }

    public IconCommand(
            String shortLabel,
            Image icon,
            Image selectedIcon,
            int commandType,
            int priority) {
        this(shortLabel, null, icon, selectedIcon, commandType, priority);
    }

    public IconCommand(
            String shortLabel,
            String longLabel,
            Image icon,
            Image selectedIcon,
            int commandType,
            int priority) {
        super(shortLabel, longLabel, commandType, priority);
        this.icon = icon;
        this.selectedIcon = selectedIcon;
    }

    public Image getIcon() {
        return this.icon;
    }

    public Image getSelectedIcon() {
        return this.selectedIcon;
    }
}
