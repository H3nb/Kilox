// SPDX-License-Identifier: GPL-3.0-only
// Original MIDP Form lifecycle and Item ownership fixture.
import javax.microedition.lcdui.Display;
import javax.microedition.lcdui.Form;
import javax.microedition.lcdui.Item;
import javax.microedition.lcdui.StringItem;
import javax.microedition.midlet.MIDlet;

public final class FormLifecycleMidlet extends MIDlet {
    public Display display;
    public Form form;
    public Form transferForm;
    public StringItem status;
    public StringItem phase;
    public StringItem appendedTextItem;
    public int startCalls;
    public int pauseCalls;
    public int initialDiagnostic;
    public int pauseDiagnostic;
    public int resumeDiagnostic;

    public FormLifecycleMidlet() {
        super();
    }

    protected void startApp() {
        startCalls++;
        if (startCalls == 1) startFirst();
        else if (startCalls == 2) resumeAfterPause();
    }

    private void startFirst() {
        display = Display.getDisplay(this);
        status = new StringItem("Status", "Ready");
        phase = new StringItem("Phase", "Initial");
        Item[] items = {status};
        form = new FormProbeScreen("Form Probe", items);
        items[0] = phase;
        transferForm = new Form("Transfer", null);
        int phaseIndex = form.append(phase);
        display.setCurrent(form);

        boolean duplicateInForm = false;
        try {
            form.append(status);
        } catch (IllegalStateException expected) {
            duplicateInForm = true;
        }
        boolean duplicateInOtherForm = false;
        try {
            transferForm.append(status);
        } catch (IllegalStateException expected) {
            duplicateInOtherForm = true;
        }
        boolean nullRejected = false;
        try {
            form.append((Item) null);
        } catch (NullPointerException expected) {
            nullRejected = true;
        }
        boolean negativeGetRejected = false;
        try {
            form.get(-1);
        } catch (IndexOutOfBoundsException expected) {
            negativeGetRejected = true;
        }
        boolean upperGetRejected = false;
        try {
            form.get(2);
        } catch (IndexOutOfBoundsException expected) {
            upperGetRejected = true;
        }
        boolean upperDeleteRejected = false;
        try {
            form.delete(2);
        } catch (IndexOutOfBoundsException expected) {
            upperDeleteRejected = true;
        }

        Item first = form.get(0);
        Item second = form.get(1);
        boolean visible = display.getCurrent() == form && form.isShown()
                && same(form.getTitle(), "Form Probe");
        boolean contents = phaseIndex == 1
                && form.size() == 2 && first == status && second == phase
                && same(first.getLabel(), "Status") && same(status.getText(), "Ready")
                && same(second.getLabel(), "Phase") && same(phase.getText(), "Initial");
        FormProbeScreen probe = (FormProbeScreen) form;
        boolean subclassState = probe.constructorCount == 1
                && probe.virtualSizeCalls > 0 && same(probe.lifecycleNote, "constructed");
        boolean unchanged = form.size() == 2 && transferForm.size() == 0;
        initialDiagnostic = visible && contents && subclassState && unchanged && duplicateInForm
                && duplicateInOtherForm && nullRejected && negativeGetRejected
                && upperGetRejected && upperDeleteRejected
                && arrayFaultsAreAtomic() ? 42 : 0;
    }

    private boolean arrayFaultsAreAtomic() {
        StringItem spare = new StringItem(null, "spare");
        try {
            new Form(null, new Item[] {spare, status});
            return false;
        } catch (IllegalStateException expected) {
        }
        try {
            new Form(null, new Item[] {spare, null});
            return false;
        } catch (NullPointerException expected) {
        }
        try {
            new Form(null, new Item[] {spare, spare});
            return false;
        } catch (IllegalStateException expected) {
        }
        Form recovered = new Form(null, new Item[] {spare});
        return recovered.getTitle() == null && recovered.size() == 1 && recovered.get(0) == spare;
    }

    protected void pauseApp() {
        pauseCalls++;
        if (pauseCalls != 1 || form == null) return;

        Item visibleStatus = form.get(0);
        Item visiblePhase = form.get(1);
        FormProbeScreen probe = (FormProbeScreen) form;
        probe.lifecycleNote = "paused";
        visibleStatus.setLabel("Paused status");
        visiblePhase.setLabel("Pause phase");
        status.setText("Paused: awaiting resume");
        phase.setText("Paused");
        pauseDiagnostic = display.getCurrent() == form && form.size() == 2
                && probe.constructorCount == 1 && probe.virtualSizeCalls > 0
                && same(probe.lifecycleNote, "paused")
                && form.get(0) == status && form.get(1) == phase
                && same(visibleStatus.getLabel(), "Paused status")
                && same(status.getText(), "Paused: awaiting resume")
                && same(visiblePhase.getLabel(), "Pause phase")
                && same(phase.getText(), "Paused") ? 42 : 0;
    }

    private void resumeAfterPause() {
        FormProbeScreen probe = (FormProbeScreen) form;
        boolean pausedContents = display.getCurrent() == form && form.isShown()
                && same(form.getTitle(), "Form Probe") && form.size() == 2
                && probe.constructorCount == 1 && probe.virtualSizeCalls > 0
                && same(probe.lifecycleNote, "paused")
                && form.get(0) == status && form.get(1) == phase
                && same(status.getLabel(), "Paused status")
                && same(status.getText(), "Paused: awaiting resume")
                && same(phase.getLabel(), "Pause phase") && same(phase.getText(), "Paused");

        int appendedIndex = transferForm.append("Transfer text");
        Item appendedItem = transferForm.get(appendedIndex);
        boolean stringOverload = appendedIndex == 0 && appendedItem instanceof StringItem;
        if (stringOverload) {
            appendedTextItem = (StringItem) appendedItem;
            stringOverload = appendedTextItem.getLabel() == null
                    && same(appendedTextItem.getText(), "Transfer text");
        }

        form.delete(1);
        transferForm.set(0, phase);
        boolean setReplaced = transferForm.size() == 1 && transferForm.get(0) == phase;
        int detachedItemIndex = transferForm.append(appendedItem);
        boolean setDetachedOldItem = detachedItemIndex == 1
                && transferForm.get(1) == appendedItem;

        form.delete(0);
        transferForm.insert(1, status);
        boolean insertOrder = transferForm.size() == 3
                && transferForm.get(0) == phase && transferForm.get(1) == status
                && transferForm.get(2) == appendedItem;

        boolean duplicateMovedItem = false;
        try {
            transferForm.append(phase);
        } catch (IllegalStateException expected) {
            duplicateMovedItem = true;
        }
        boolean stillOwned = false;
        try {
            form.append(status);
        } catch (IllegalStateException expected) {
            stillOwned = true;
        }

        transferForm.deleteAll();
        boolean deleteAllCleared = transferForm.size() == 0;
        int statusIndex = form.append(status);
        int phaseIndex = form.append(phase);
        Item finalStatus = form.get(statusIndex);
        Item finalPhase = form.get(phaseIndex);
        finalStatus.setLabel("Status");
        finalPhase.setLabel("Phase");
        status.setText("Resumed: verified");
        phase.setText("Complete");
        probe.lifecycleNote = "resumed";
        boolean finalContents = statusIndex == 0 && phaseIndex == 1 && form.size() == 2
                && probe.constructorCount == 1 && probe.virtualSizeCalls > 0
                && same(probe.lifecycleNote, "resumed")
                && finalStatus == status && finalPhase == phase
                && same(form.getTitle(), "Form Probe") && display.getCurrent() == form
                && form.isShown() && same(finalStatus.getLabel(), "Status")
                && same(status.getText(), "Resumed: verified")
                && same(finalPhase.getLabel(), "Phase") && same(phase.getText(), "Complete");
        resumeDiagnostic = pausedContents && stringOverload && setReplaced
                && setDetachedOldItem && insertOrder && duplicateMovedItem && stillOwned
                && deleteAllCleared && finalContents ? 42 : 0;
    }

    protected void destroyApp(boolean unconditional) {
    }

    private static boolean same(String value, String expected) {
        return value != null && value.equals(expected);
    }
}
