// SPDX-License-Identifier: GPL-3.0-only
package apppropertyprobe;

import javax.microedition.midlet.MIDlet;
import javax.microedition.midlet.MIDletStateChangeException;

public final class AppPropertyMidlet extends MIDlet {
    public int checks;

    protected void startApp() throws MIDletStateChangeException {
        int passed = 0;
        if ("descriptor title".equals(getAppProperty("Game-Title"))) passed++;
        if ("descriptor title".equals(super.getAppProperty("Game-Title"))) passed++;
        if ("manifest fallback".equals(getAppProperty("Manifest-Only"))) passed++;
        if ("manifest case".equals(getAppProperty("Case-Property"))) passed++;
        if ("descriptor lower".equals(getAppProperty("case-property"))) passed++;
        if ("manifest case".equals(getAppProperty("case-PROPERTY"))) passed++;
        if (getAppProperty("Missing-Property") == null) passed++;
        try {
            getAppProperty(null);
        } catch (NullPointerException expected) {
            passed++;
        }
        checks = passed;
    }

    protected void pauseApp() {
    }

    protected void destroyApp(boolean unconditional) throws MIDletStateChangeException {
    }
}
