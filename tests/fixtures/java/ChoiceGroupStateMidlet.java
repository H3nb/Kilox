// SPDX-License-Identifier: GPL-3.0-only
// Original MIDP ChoiceGroup, Choice interface and ItemStateListener fixture.
import javax.microedition.lcdui.Choice;
import javax.microedition.lcdui.ChoiceGroup;
import javax.microedition.lcdui.Display;
import javax.microedition.lcdui.Form;
import javax.microedition.lcdui.Graphics;
import javax.microedition.lcdui.Image;
import javax.microedition.lcdui.Item;
import javax.microedition.lcdui.ItemStateListener;
import javax.microedition.midlet.MIDlet;

public final class ChoiceGroupStateMidlet extends MIDlet implements ItemStateListener {
    public Form form;
    public ChoiceGroup exclusive;
    public ChoiceGroup multiple;
    public ChoiceGroup popup;
    public Image mutableChoiceImage;
    public boolean[] selectedFlags;
    public int diagnostic;
    public int itemChanges;
    public Item lastChanged;
    public int observedIndex = -2;
    public int callbackStage;
    private Display display;

    public ChoiceGroupStateMidlet() {
        super();
    }

    protected void startApp() {
        if (form != null) return;

        display = Display.getDisplay(this);
        form = new Form("Choice Group Probe");
        mutableChoiceImage = Image.createImage(2, 2);
        Graphics imageGraphics = mutableChoiceImage.getGraphics();
        imageGraphics.setColor(0xff00ff);
        imageGraphics.fillRect(0, 0, 2, 2);

        String[] exclusiveStrings = new String[] {"Red", "Green", "Blue"};
        Image[] exclusiveImages = new Image[] {mutableChoiceImage, null, null};
        exclusive = new ChoiceGroup("Exclusive", Choice.EXCLUSIVE,
                exclusiveStrings, exclusiveImages);
        multiple = new ChoiceGroup("Multiple", Choice.MULTIPLE,
                new String[] {"One", "Two"}, null);
        popup = new ChoiceGroup("Popup", Choice.POPUP);
        int exclusiveItem = form.append(exclusive);
        int multipleItem = form.append(multiple);
        int popupItem = form.append(popup);
        form.setItemStateListener(this);
        display.setCurrent(form);

        imageGraphics.setColor(0xff0000);
        imageGraphics.fillRect(0, 0, 1, 1);
        int[] sourcePixels = new int[4];
        mutableChoiceImage.getRGB(sourcePixels, 0, 2, 0, 0, 2, 2);
        boolean sourceChanged = sourcePixels[0] == 0xffff0000
                && sourcePixels[1] == 0xffff00ff && sourcePixels[2] == 0xffff00ff
                && sourcePixels[3] == 0xffff00ff;

        Choice exclusiveChoice = exclusive;
        int temporaryIndex = exclusiveChoice.append("Temporary", null);
        exclusiveChoice.setSelectedIndex(0, true);
        exclusiveChoice.insert(1, "Amber", null);
        boolean inserted = exclusiveChoice.size() == 5
                && same(exclusiveChoice.getString(0), "Red")
                && same(exclusiveChoice.getString(1), "Amber")
                && same(exclusiveChoice.getString(2), "Green")
                && same(exclusiveChoice.getString(3), "Blue")
                && same(exclusiveChoice.getString(4), "Temporary");
        exclusiveChoice.set(1, "Yellow", null);
        boolean set = same(exclusiveChoice.getString(1), "Yellow");
        exclusiveChoice.delete(1);
        boolean deleteInserted = exclusiveChoice.size() == 4
                && same(exclusiveChoice.getString(0), "Red")
                && same(exclusiveChoice.getString(1), "Green")
                && same(exclusiveChoice.getString(2), "Blue")
                && same(exclusiveChoice.getString(3), "Temporary");
        exclusiveChoice.delete(3);

        boolean[] exclusiveFlags = new boolean[3];
        int exclusiveSelected = exclusiveChoice.getSelectedFlags(exclusiveFlags);
        boolean exclusiveInitialSelection = exclusiveSelected == 1
                && exclusiveFlags[0] && !exclusiveFlags[1] && !exclusiveFlags[2]
                && exclusiveChoice.getSelectedIndex() == 0;
        exclusiveChoice.setSelectedFlags(new boolean[] {false, true, false});
        boolean movedSelection = exclusiveChoice.getSelectedIndex() == 1
                && !exclusiveChoice.isSelected(0) && exclusiveChoice.isSelected(1)
                && !exclusiveChoice.isSelected(2);
        exclusiveChoice.setSelectedFlags(new boolean[] {true, false, false});
        selectedFlags = new boolean[3];
        int finalExclusiveSelected = exclusiveChoice.getSelectedFlags(selectedFlags);

        boolean[] multipleFlags = new boolean[2];
        int initiallySelected = multiple.getSelectedFlags(multipleFlags);
        boolean multipleInitiallyEmpty = initiallySelected == 0 && !multipleFlags[0]
                && !multipleFlags[1] && multiple.getSelectedIndex() == -1;
        multiple.setSelectedIndex(1, true);
        int oneSelected = multiple.getSelectedFlags(multipleFlags);
        boolean multipleIndexSelection = oneSelected == 1 && !multipleFlags[0]
                && multipleFlags[1] && multiple.getSelectedIndex() == -1;
        multiple.setSelectedFlags(new boolean[] {true, true});
        int twoSelected = multiple.getSelectedFlags(multipleFlags);
        boolean multipleFlagsSelection = twoSelected == 2
                && multipleFlags[0] && multipleFlags[1];
        multiple.setSelectedFlags(new boolean[] {false, false});
        int noneSelected = multiple.getSelectedFlags(multipleFlags);
        boolean multipleReset = noneSelected == 0 && !multipleFlags[0]
                && !multipleFlags[1] && multiple.getSelectedIndex() == -1;

        Choice popupChoice = popup;
        int compactIndex = popupChoice.append("Compact", null);
        int comfortIndex = popupChoice.append("Comfort", null);
        popupChoice.setSelectedIndex(0, true);
        boolean popupSelection = compactIndex == 0 && comfortIndex == 1
                && popupChoice.size() == 2 && popupChoice.getSelectedIndex() == 0
                && popupChoice.isSelected(0) && !popupChoice.isSelected(1);
        boolean originalImage = exclusiveChoice.getImage(0) == mutableChoiceImage;

        boolean invalidTypeRejected = false;
        try {
            new ChoiceGroup("Invalid Type", Choice.IMPLICIT);
        } catch (IllegalArgumentException expected) {
            invalidTypeRejected = true;
        }
        boolean nullArrayRejected = false;
        try {
            new ChoiceGroup("Null Array", Choice.EXCLUSIVE, null, null);
        } catch (NullPointerException expected) {
            nullArrayRejected = true;
        }
        boolean nullElementRejected = false;
        try {
            new ChoiceGroup("Null Element", Choice.EXCLUSIVE, new String[] {null}, null);
        } catch (NullPointerException expected) {
            nullElementRejected = true;
        }

        boolean appendNullRejected = false;
        try {
            exclusiveChoice.append(null, null);
        } catch (NullPointerException expected) {
            appendNullRejected = true;
        }
        boolean insertNullRejected = false;
        try {
            exclusiveChoice.insert(0, null, null);
        } catch (NullPointerException expected) {
            insertNullRejected = true;
        }
        boolean setNullRejected = false;
        try {
            exclusiveChoice.set(0, null, null);
        } catch (NullPointerException expected) {
            setNullRejected = true;
        }
        boolean invalidGetRejected = false;
        try {
            exclusiveChoice.getString(-1);
        } catch (IndexOutOfBoundsException expected) {
            invalidGetRejected = true;
        }
        boolean invalidInsertRejected = false;
        try {
            exclusiveChoice.insert(4, "Outside", null);
        } catch (IndexOutOfBoundsException expected) {
            invalidInsertRejected = true;
        }
        boolean invalidSetRejected = false;
        try {
            exclusiveChoice.set(3, "Outside", null);
        } catch (IndexOutOfBoundsException expected) {
            invalidSetRejected = true;
        }
        boolean invalidDeleteRejected = false;
        try {
            exclusiveChoice.delete(3);
        } catch (IndexOutOfBoundsException expected) {
            invalidDeleteRejected = true;
        }
        boolean invalidSelectionRejected = false;
        try {
            exclusiveChoice.setSelectedIndex(3, true);
        } catch (IndexOutOfBoundsException expected) {
            invalidSelectionRejected = true;
        }
        boolean shortFlagsRejected = false;
        try {
            exclusiveChoice.setSelectedFlags(new boolean[2]);
        } catch (IllegalArgumentException expected) {
            shortFlagsRejected = true;
        }

        boolean shown = display.getCurrent() == form && form.isShown()
                && same(form.getTitle(), "Choice Group Probe");
        boolean formItems = form.size() == 3 && form.get(0) == exclusive
                && form.get(1) == multiple && form.get(2) == popup
                && exclusiveItem == 0 && multipleItem == 1 && popupItem == 2;
        boolean finalExclusive = exclusiveChoice.size() == 3
                && same(exclusiveChoice.getString(0), "Red")
                && same(exclusiveChoice.getString(1), "Green")
                && same(exclusiveChoice.getString(2), "Blue")
                && exclusiveChoice.getSelectedIndex() == 0
                && finalExclusiveSelected == 1 && selectedFlags[0]
                && !selectedFlags[1] && !selectedFlags[2];
        boolean untouchedListener = itemChanges == 0 && lastChanged == null
                && observedIndex == -2 && callbackStage == 0;
        diagnostic = shown && formItems && sourceChanged && temporaryIndex == 3
                && inserted && set && deleteInserted && exclusiveInitialSelection
                && movedSelection && finalExclusive && multipleInitiallyEmpty
                && multipleIndexSelection && multipleFlagsSelection && multipleReset
                && popupSelection && originalImage && invalidTypeRejected
                && nullArrayRejected && nullElementRejected && appendNullRejected
                && insertNullRejected && setNullRejected && invalidGetRejected
                && invalidInsertRejected && invalidSetRejected && invalidDeleteRejected
                && invalidSelectionRejected && shortFlagsRejected && untouchedListener ? 42 : 0;
    }

    public void itemStateChanged(Item item) {
        itemChanges++;
        callbackStage = 1;
        lastChanged = item;
        if (item == exclusive) observedIndex = exclusive.getSelectedIndex();
        else if (item == multiple) observedIndex = multiple.getSelectedIndex();
        else if (item == popup) observedIndex = popup.getSelectedIndex();
        else observedIndex = -2;
        callbackStage = 2;
    }

    protected void pauseApp() {
    }

    protected void destroyApp(boolean unconditional) {
    }

    private static boolean same(String value, String expected) {
        return value != null && value.equals(expected);
    }
}
