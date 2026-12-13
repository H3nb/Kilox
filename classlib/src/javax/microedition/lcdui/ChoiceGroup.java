// SPDX-License-Identifier: GPL-3.0-only
package javax.microedition.lcdui;

/**
 * Clean-room MIDP 2.0 (JSR-118) ChoiceGroup item.
 */
public class ChoiceGroup extends Item implements Choice {
    final ChoiceData choices;

    private static int validateChoiceType(int choiceType) {
        if (choiceType != Choice.EXCLUSIVE
                && choiceType != Choice.MULTIPLE
                && choiceType != Choice.POPUP) {
            throw new IllegalArgumentException();
        }
        return choiceType;
    }

    public ChoiceGroup(String label, int choiceType) {
        this.choices = new ChoiceData(validateChoiceType(choiceType));
        super.setLabel(label);
    }

    public ChoiceGroup(String label, int choiceType, String[] stringElements, Image[] imageElements) {
        this.choices = new ChoiceData(validateChoiceType(choiceType), stringElements, imageElements);
        super.setLabel(label);
    }

    public int size() {
        return this.choices.size();
    }

    public String getString(int elementNum) {
        return this.choices.getString(elementNum);
    }

    public Image getImage(int elementNum) {
        return this.choices.getImage(elementNum);
    }

    public int append(String stringPart, Image imagePart) {
        int index = this.choices.append(stringPart, imagePart);
        LcduiBridge.notifyItemDirty(this);
        return index;
    }

    public void insert(int elementNum, String stringPart, Image imagePart) {
        this.choices.insert(elementNum, stringPart, imagePart);
        LcduiBridge.notifyItemDirty(this);
    }

    public void delete(int elementNum) {
        this.choices.delete(elementNum);
        LcduiBridge.notifyItemDirty(this);
    }

    public void deleteAll() {
        this.choices.deleteAll();
        LcduiBridge.notifyItemDirty(this);
    }

    public void set(int elementNum, String stringPart, Image imagePart) {
        this.choices.set(elementNum, stringPart, imagePart);
        LcduiBridge.notifyItemDirty(this);
    }

    public boolean isSelected(int elementNum) {
        return this.choices.isSelected(elementNum);
    }

    public int getSelectedIndex() {
        return this.choices.getSelectedIndex();
    }

    public int getSelectedFlags(boolean[] selectedArray_return) {
        return this.choices.getSelectedFlags(selectedArray_return);
    }

    public void setSelectedIndex(int elementNum, boolean selected) {
        this.choices.setSelectedIndex(elementNum, selected);
        LcduiBridge.notifyItemDirty(this);
    }

    public void setSelectedFlags(boolean[] selectedArray) {
        this.choices.setSelectedFlags(selectedArray);
        LcduiBridge.notifyItemDirty(this);
    }

    public void setFitPolicy(int fitPolicy) {
        this.choices.setFitPolicy(fitPolicy);
        LcduiBridge.notifyItemDirty(this);
    }

    public int getFitPolicy() {
        return this.choices.getFitPolicy();
    }

    public void setFont(int elementNum, Font font) {
        this.choices.setFont(elementNum, font);
        LcduiBridge.notifyItemDirty(this);
    }

    public Font getFont(int elementNum) {
        return this.choices.getFont(elementNum);
    }

    public void setPreferredSize(int width, int height) {
        super.setPreferredSize(width, height);
    }
}
