// SPDX-License-Identifier: GPL-3.0-only
// Compile-only MIDP API declarations; never packaged as guest classes.
package javax.microedition.midlet;

public abstract class MIDlet {
    protected MIDlet() {
    }

    protected abstract void startApp() throws MIDletStateChangeException;
    protected abstract void pauseApp();
    protected abstract void destroyApp(boolean unconditional) throws MIDletStateChangeException;

    public final String getAppProperty(String key) {
        return null;
    }
}
