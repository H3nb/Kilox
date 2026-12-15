// SPDX-License-Identifier: GPL-3.0-only
import com.nokia.mid.ui.CategoryBar;
import com.nokia.mid.ui.ElementListener;
import com.nokia.mid.ui.IconCommand;
import javax.microedition.lcdui.Command;
import javax.microedition.lcdui.Display;
import javax.microedition.lcdui.Form;
import javax.microedition.lcdui.Image;
import javax.microedition.midlet.MIDlet;

public class NokiaUi16CategoryBarProbe extends MIDlet implements ElementListener {
    public static int elementListenerBack;
    public static int iconCommandOk;
    public static int formAddCommandOk;
    public static int categoryBarArraysOk;
    public static int categoryBarIconsOk;
    public static int categoryBarValidationOk;
    public static int completed;

    public void startApp() {
        elementListenerBack = ElementListener.BACK;

        Image img1 = Image.createImage(8, 8);
        Image img2 = Image.createImage(8, 8);

        IconCommand c4 = new IconCommand("Short", img1, Command.OK, 1);
        IconCommand c5Long = new IconCommand("S5", "Long5", img1, Command.ITEM, 2);
        IconCommand c5Sel = new IconCommand("S5b", img1, img2, Command.BACK, 3);
        IconCommand c6 = new IconCommand("S6", "Long6", img1, img2, Command.SCREEN, 4);

        boolean icOk = "Short".equals(c4.getLabel())
                && c4.getLongLabel() == null
                && c4.getIcon() == img1
                && c4.getSelectedIcon() == null
                && c4.getCommandType() == Command.OK
                && c4.getPriority() == 1
                && "S5".equals(c5Long.getLabel())
                && "Long5".equals(c5Long.getLongLabel())
                && c5Long.getIcon() == img1
                && c5Long.getSelectedIcon() == null
                && c5Long.getCommandType() == Command.ITEM
                && c5Long.getPriority() == 2
                && "S5b".equals(c5Sel.getLabel())
                && c5Sel.getLongLabel() == null
                && c5Sel.getIcon() == img1
                && c5Sel.getSelectedIcon() == img2
                && c5Sel.getCommandType() == Command.BACK
                && c5Sel.getPriority() == 3
                && "S6".equals(c6.getLabel())
                && "Long6".equals(c6.getLongLabel())
                && c6.getIcon() == img1
                && c6.getSelectedIcon() == img2
                && c6.getCommandType() == Command.SCREEN
                && c6.getPriority() == 4;
        iconCommandOk = icOk ? 1 : 0;

        Form form = new Form("Icons");
        form.addCommand(c4);
        form.addCommand(c6);
        Display.getDisplay(this).setCurrent(form);
        formAddCommandOk = 1;

        CategoryBar arrBar = new CategoryBar(
                new Image[] { img1, img2 },
                new Image[] { img2, img1 },
                new String[] { "One", "Two" });
        boolean arrOk = !arrBar.getVisibility() && arrBar.getSelectedIndex() == 0;
        arrBar.setVisibility(true);
        arrOk = arrOk && arrBar.getVisibility();
        arrBar.setVisibility(false);
        arrOk = arrOk && !arrBar.getVisibility();
        arrBar.setSelectedIndex(1);
        arrOk = arrOk && arrBar.getSelectedIndex() == 1;
        arrBar.setElementProperties(0, img2, img1, "Updated");
        arrBar.setElementListener(this);
        arrBar.setBackgroundColour(0x00112233);
        arrBar.setBackgroundImage(img1);
        arrBar.setHighlightColour(0x00445566);
        arrBar.setTransitionSupport(true);
        categoryBarArraysOk = arrOk ? 1 : 0;

        CategoryBar iconBar = new CategoryBar(new IconCommand[] { c4, c6 }, true);
        boolean iconsOk = iconBar.getVisibility() && iconBar.getSelectedIndex() == 0;
        iconBar.setSelectedIndex(1);
        iconsOk = iconsOk && iconBar.getSelectedIndex() == 1;
        CategoryBar modeBar = new CategoryBar(
                new IconCommand[] { c4 },
                false,
                CategoryBar.ELEMENT_MODE_ICON_ONLY);
        iconsOk = iconsOk && !modeBar.getVisibility();
        categoryBarIconsOk = iconsOk ? 1 : 0;

        boolean valOk = true;
        try {
            new CategoryBar(new Image[] { img1 }, new Image[] { img1, img2 }, null);
            valOk = false;
        } catch (IllegalArgumentException expected) {
        }
        try {
            new CategoryBar((IconCommand[]) null, true);
            valOk = false;
        } catch (NullPointerException expected) {
        }
        try {
            new CategoryBar(new IconCommand[] { c4, null }, true);
            valOk = false;
        } catch (NullPointerException expected) {
        }
        try {
            new CategoryBar(new IconCommand[] { c4 }, true, 99);
            valOk = false;
        } catch (IllegalArgumentException expected) {
        }
        try {
            arrBar.setSelectedIndex(-1);
            valOk = false;
        } catch (IllegalArgumentException expected) {
        }
        try {
            arrBar.setSelectedIndex(2);
            valOk = false;
        } catch (IllegalArgumentException expected) {
        }
        try {
            arrBar.setElementProperties(2, img1, img2, "OOB");
            valOk = false;
        } catch (IllegalArgumentException expected) {
        }
        categoryBarValidationOk = valOk ? 1 : 0;

        completed = 1;
    }

    public void pauseApp() {
    }

    public void destroyApp(boolean unconditional) {
    }

    public void notifyElementSelected(CategoryBar bar, int selectedIndex) {
    }
}
