// SPDX-License-Identifier: GPL-3.0-only
// Original Form subclass used by the bounded MIDP fixture.
import javax.microedition.lcdui.Form;
import javax.microedition.lcdui.Item;

public final class FormProbeScreen extends Form {
    public int constructorCount;
    public int virtualSizeCalls;
    public String lifecycleNote;

    public FormProbeScreen(String title, Item[] items) {
        super(title, items);
        constructorCount = 1;
        lifecycleNote = "constructed";
    }

    public int size() {
        virtualSizeCalls++;
        return super.size();
    }
}
