// SPDX-License-Identifier: GPL-3.0-only
package javax.microedition.lcdui;

/**
 * Clean-room MIDP 2.0 (JSR-118) List screen.
 */
public class List extends Screen implements Choice {
    public static final Command SELECT_COMMAND = new Command("", 1, 0);

    final ChoiceData choices;
    final boolean implicit;
    Command selectCommand;
    int focus;

    private static int choiceKindForListType(int listType) {
        if (listType == Choice.EXCLUSIVE || listType == Choice.IMPLICIT) {
            return Choice.EXCLUSIVE;
        }
        if (listType == Choice.MULTIPLE) {
            return Choice.MULTIPLE;
        }
        throw new IllegalArgumentException();
    }

    public List(String title, int listType) {
        int kind = choiceKindForListType(listType);
        this.choices = new ChoiceData(kind);
        this.implicit = (listType == Choice.IMPLICIT);
        this.selectCommand = this.implicit ? SELECT_COMMAND : null;
        this.focus = 0;
        super.setTitle(title);
    }

    public List(String title, int listType, String[] stringElements, Image[] imageElements) {
        int kind = choiceKindForListType(listType);
        this.choices = new ChoiceData(kind, stringElements, imageElements);
        this.implicit = (listType == Choice.IMPLICIT);
        this.selectCommand = this.implicit ? SELECT_COMMAND : null;
        this.focus = 0;
        super.setTitle(title);
        syncFocus();
    }

    private void syncFocus() {
        if (this.implicit) {
            int selected = this.choices.getSelectedIndex();
            this.focus = selected >= 0 ? selected : 0;
        } else if (this.choices.size == 0) {
            this.focus = 0;
        } else if (this.focus >= this.choices.size) {
            this.focus = this.choices.size - 1;
        }
    }

    private void choicesChanged() {
        syncFocus();
        LcduiBridge.notifyScreenDirty(this, false, false);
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
        choicesChanged();
        return index;
    }

    public void insert(int elementNum, String stringPart, Image imagePart) {
        this.choices.insert(elementNum, stringPart, imagePart);
        choicesChanged();
    }

    public void delete(int elementNum) {
        this.choices.delete(elementNum);
        choicesChanged();
    }

    public void deleteAll() {
        this.choices.deleteAll();
        choicesChanged();
    }

    public void set(int elementNum, String stringPart, Image imagePart) {
        this.choices.set(elementNum, stringPart, imagePart);
        choicesChanged();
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
        choicesChanged();
    }

    public void setSelectedFlags(boolean[] selectedArray) {
        this.choices.setSelectedFlags(selectedArray);
        choicesChanged();
    }

    public void setFitPolicy(int fitPolicy) {
        this.choices.setFitPolicy(fitPolicy);
        LcduiBridge.notifyScreenDirty(this, false, false);
    }

    public int getFitPolicy() {
        return this.choices.getFitPolicy();
    }

    public void setFont(int elementNum, Font font) {
        this.choices.setFont(elementNum, font);
        LcduiBridge.notifyScreenDirty(this, false, false);
    }

    public Font getFont(int elementNum) {
        return this.choices.getFont(elementNum);
    }

    public void setSelectCommand(Command command) {
        if (!this.implicit) {
            return;
        }
        if (command != null && command != SELECT_COMMAND) {
            super.addCommand(command);
        }
        this.selectCommand = command;
        LcduiBridge.notifyScreenDirty(this, false, false);
    }

    public void removeCommand(Command cmd) {
        super.removeCommand(cmd);
        if (cmd != null && cmd == this.selectCommand) {
            this.selectCommand = null;
        }
    }

    public void setTitle(String s) {
        super.setTitle(s);
    }

    public void setTicker(Ticker ticker) {
        super.setTicker(ticker);
    }
}
