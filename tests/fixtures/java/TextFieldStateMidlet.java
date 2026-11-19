// SPDX-License-Identifier: GPL-3.0-only
// Original MIDP TextField and ItemStateListener fixture.
import javax.microedition.lcdui.Display;
import javax.microedition.lcdui.Form;
import javax.microedition.lcdui.Item;
import javax.microedition.lcdui.ItemStateListener;
import javax.microedition.lcdui.StringItem;
import javax.microedition.lcdui.TextField;
import javax.microedition.midlet.MIDlet;

public final class TextFieldStateMidlet extends MIDlet implements ItemStateListener {
    public Form form;
    public TextField anyField;
    public TextField numericField;
    public TextField lockedField;
    public StringItem callbackStatus;
    public int initialDiagnostic;
    public int programmaticDiagnostic;
    public int itemStateChangedCalls;
    public Item lastChangedItem;
    public String lastChangedText;
    public int callbackDiagnostic;
    public int callbackStage;
    private Display display;

    public TextFieldStateMidlet() {
        super();
    }

    protected void startApp() {
        if (form != null) return;

        display = Display.getDisplay(this);
        form = new Form("TextField Probe");
        anyField = new TextField("Any", null, 10, TextField.ANY);
        numericField = new TextField("Digits", "12", 6, TextField.NUMERIC);
        lockedField = new TextField("Locked", null, 6,
                TextField.ANY | TextField.PASSWORD | TextField.UNEDITABLE);
        callbackStatus = new StringItem("Callback", "Ready");
        form.append(anyField);
        form.append(numericField);
        form.append(lockedField);
        form.append(callbackStatus);
        form.setItemStateListener(this);
        display.setCurrent(form);

        boolean invalidConstructorRejected = false;
        try {
            new TextField("Invalid", null, 0, TextField.ANY);
        } catch (IllegalArgumentException expected) {
            invalidConstructorRejected = true;
        }

        boolean shown = display.getCurrent() == form && form.isShown()
                && same(form.getTitle(), "TextField Probe");
        boolean initialValues = form.size() == 4 && form.get(0) == anyField
                && form.get(1) == numericField && form.get(2) == lockedField
                && form.get(3) == callbackStatus
                && same(anyField.getString(), "") && anyField.getMaxSize() == 10
                && anyField.getConstraints() == TextField.ANY && anyField.size() == 0
                && same(numericField.getString(), "12") && numericField.getMaxSize() == 6
                && numericField.getConstraints() == TextField.NUMERIC && numericField.size() == 2
                && same(lockedField.getString(), "") && lockedField.getMaxSize() == 6
                && lockedField.size() == 0
                && lockedField.getConstraints()
                        == (TextField.ANY | TextField.PASSWORD | TextField.UNEDITABLE)
                && same(callbackStatus.getText(), "Ready");
        initialDiagnostic = shown && initialValues ? 42 : 0;

        anyField.setString(null);
        boolean nullClearedAny = same(anyField.getString(), "");
        anyField.setString("abcdefghi");
        int assignedMax = anyField.setMaxSize(6);
        boolean truncated = assignedMax == 6 && anyField.getMaxSize() == 6
                && same(anyField.getString(), "abcdef");
        anyField.setString(null);
        boolean nullClearedAgain = same(anyField.getString(), "");
        anyField.setString("ready");
        anyField.setConstraints(TextField.NUMERIC);
        boolean incompatibleTextCleared = anyField.getConstraints() == TextField.NUMERIC
                && same(anyField.getString(), "") && anyField.size() == 0;
        anyField.setConstraints(TextField.ANY);
        boolean constraintsRestored = anyField.getConstraints() == TextField.ANY;
        anyField.setString("ready");

        numericField.setString(null);
        boolean nullClearedNumeric = same(numericField.getString(), "");
        numericField.setString("-7");
        int originalNumericMax = numericField.getMaxSize();
        boolean invalidTruncationRejected = false;
        try {
            numericField.setMaxSize(1);
        } catch (IllegalArgumentException expected) {
            invalidTruncationRejected = true;
        }
        boolean invalidTruncationPreservedState = numericField.getMaxSize() == originalNumericMax
                && same(numericField.getString(), "-7");
        numericField.setString(null);
        numericField.setString("42");
        lockedField.setString("secret");
        boolean finalValues = same(anyField.getString(), "ready") && anyField.size() == 5
                && anyField.getMaxSize() == 6 && anyField.getConstraints() == TextField.ANY
                && same(numericField.getString(), "42") && numericField.size() == 2
                && numericField.getConstraints() == TextField.NUMERIC
                && same(lockedField.getString(), "secret") && lockedField.getMaxSize() == 6
                && lockedField.size() == 6
                && same(callbackStatus.getText(), "Ready");
        programmaticDiagnostic = invalidConstructorRejected && nullClearedAny && truncated
                && nullClearedAgain && incompatibleTextCleared && constraintsRestored
                && nullClearedNumeric && invalidTruncationRejected
                && invalidTruncationPreservedState && finalValues && itemStateChangedCalls == 0
                && callbackStage == 0
                && lastChangedItem == null && lastChangedText == null ? 42 : 0;
    }

    public void itemStateChanged(Item item) {
        itemStateChangedCalls++;
        callbackStage = 1;
        lastChangedItem = item;
        if (item == anyField) {
            lastChangedText = anyField.getString();
            callbackStatus.setText("Any changed");
            callbackDiagnostic = itemStateChangedCalls == 1
                    && same(lastChangedText, "edit") ? 42 : 0;
        } else if (item == numericField) {
            lastChangedText = numericField.getString();
            callbackStatus.setText("Digits changed");
            callbackDiagnostic = 0;
        } else if (item == lockedField) {
            lastChangedText = lockedField.getString();
            callbackStatus.setText("Locked changed");
            callbackDiagnostic = 0;
        } else {
            lastChangedText = null;
            callbackStatus.setText("Unknown item");
            callbackDiagnostic = 0;
        }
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
