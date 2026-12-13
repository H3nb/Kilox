// SPDX-License-Identifier: GPL-3.0-only
import javax.microedition.lcdui.Display;
import javax.microedition.lcdui.Form;
import javax.microedition.lcdui.Graphics;
import javax.microedition.lcdui.StringItem;
import javax.microedition.midlet.MIDlet;
import javax.microedition.rms.RecordStore;
import javax.microedition.rms.RecordStoreException;

public class DisplayApiGapMidlet extends MIDlet {
    public static int results;

    private static final class SizingForm extends Form {
        SizingForm(String title) {
            super(title);
        }

        void callSuperSizeChanged() {
            super.sizeChanged(120, 160);
        }
    }

    protected void startApp() {
        int mask = 0;
        Display display = Display.getDisplay(this);

        if (display.getBorderStyle(true) == Graphics.SOLID
                && display.getBorderStyle(false) == Graphics.DOTTED) {
            mask |= 1;
        }

        try {
            display.setCurrentItem(null);
        } catch (NullPointerException expected) {
            mask |= 2;
        }

        StringItem orphan = new StringItem("Orphan", "NoForm");
        try {
            display.setCurrentItem(orphan);
        } catch (IllegalStateException expected) {
            mask |= 4;
        }

        SizingForm form = new SizingForm("Main");
        form.callSuperSizeChanged();
        mask |= 8;

        StringItem owned = new StringItem("Owned", "InForm");
        form.append(owned);
        display.setCurrentItem(owned);
        mask |= 16;

        try {
            RecordStore.openRecordStore("shared-gap", null, "DisplayApiGap");
        } catch (IllegalArgumentException expected) {
            mask |= 32;
        } catch (RecordStoreException unexpected) {
        }

        try {
            RecordStore created = RecordStore.openRecordStore(
                    "shared-gap", true, RecordStore.AUTHMODE_ANY, true);
            created.closeRecordStore();
            RecordStore shared = RecordStore.openRecordStore(
                    "shared-gap", "Kilox Tests", "DisplayApiGap");
            if (shared != null) {
                mask |= 64;
                shared.closeRecordStore();
            }
        } catch (RecordStoreException unexpected) {
        }

        results = mask;
    }

    protected void pauseApp() {}

    protected void destroyApp(boolean unconditional) {}
}
