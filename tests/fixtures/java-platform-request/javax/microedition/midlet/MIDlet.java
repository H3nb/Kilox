// SPDX-License-Identifier: GPL-3.0-only
package javax.microedition.midlet;

import javax.microedition.io.ConnectionNotFoundException;

public abstract class MIDlet {
    protected MIDlet() {
    }

    protected abstract void startApp();
    protected abstract void pauseApp();
    protected abstract void destroyApp(boolean unconditional);

    public final boolean platformRequest(String url) throws ConnectionNotFoundException {
        return false;
    }
}
