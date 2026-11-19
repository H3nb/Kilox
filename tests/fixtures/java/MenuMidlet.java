// SPDX-License-Identifier: GPL-3.0-only
package menus;

import javax.microedition.lcdui.Choice;
import javax.microedition.lcdui.Command;
import javax.microedition.lcdui.CommandListener;
import javax.microedition.lcdui.Display;
import javax.microedition.lcdui.Displayable;
import javax.microedition.lcdui.Graphics;
import javax.microedition.lcdui.Image;
import javax.microedition.lcdui.List;
import javax.microedition.midlet.MIDlet;

public final class MenuMidlet extends MIDlet implements CommandListener {
    private List menu;
    private List options;
    private Command open;
    private Command settings;
    static int initialChecks;
    static int defaultHits;
    static int customHits;
    static int selectedIndex;
    static int selectedWhileHandling;

    protected void startApp() {
        Image icon = Image.createImage(2, 2);
        Graphics graphics = icon.getGraphics();
        graphics.setColor(0x3366cc);
        graphics.fillRect(0, 0, 2, 2);
        menu = new List("Menu", List.IMPLICIT, new String[] {"First", "Second"},
                        new Image[] {null, icon});
        graphics.setColor(0xcc6633);
        graphics.fillRect(0, 0, 2, 2);
        menu.setTitle("Main menu");
        menu.setFitPolicy(1);
        open = new Command("Open", Command.ITEM, 1);
        settings = new Command("Settings", Command.SCREEN, 2);
        menu.addCommand(settings);
        menu.setCommandListener(this);

        options = new List("Options", List.MULTIPLE);
        options.append("Sound", null);
        options.append("Vibration", null);
        options.setSelectCommand(open);
        boolean[] flags = {true, false};
        Choice choices = options;
        choices.setSelectedFlags(flags);
        flags[0] = false;
        flags[1] = true;
        if (choices.getSelectedFlags(flags) == 1 && flags[0] && !flags[1] &&
            choices.getSelectedIndex() == -1 &&
            menu.getFitPolicy() == 1 && menu.getImage(1) == icon &&
            List.SELECT_COMMAND.getCommandType() == Command.SCREEN &&
            List.SELECT_COMMAND.getPriority() == 0 &&
            List.SELECT_COMMAND.getLabel().length() == 0) initialChecks += 1;

        List single = new List("", List.EXCLUSIVE);
        single.append("Old", null);
        single.insert(0, "First", null);
        single.set(1, "New", null);
        boolean initial = single.getSelectedIndex() == 1 && "New".equals(single.getString(1));
        single.delete(1);
        if (initial && single.getSelectedIndex() == 0 && single.size() == 1) initialChecks += 2;
        Display.getDisplay(this).setCurrent(menu);
    }

    protected void pauseApp() {}
    protected void destroyApp(boolean unconditional) {}

    public void commandAction(Command command, Displayable display) {
        if (display != menu) return;
        if (command == List.SELECT_COMMAND) {
            defaultHits++;
            Choice choices = menu;
            selectedIndex = choices.getSelectedIndex();
            if (choices.isSelected(selectedIndex)) selectedWhileHandling++;
            menu.setSelectCommand(open);
        } else if (command == open) {
            customHits++;
            selectedIndex = menu.getSelectedIndex();
            menu.removeCommand(open);
            menu.setSelectCommand(List.SELECT_COMMAND);
            menu.deleteAll();
        } else if (command == settings) {
            Display.getDisplay(this).setCurrent(options);
        }
    }
}
