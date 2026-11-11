// SPDX-License-Identifier: GPL-3.0-only
// Original compile-only notification contract; excluded from application JARs.
package javax.microedition.midlet;

public abstract class MIDlet {
    protected MIDlet() {
    }

    protected abstract void startApp() throws MIDletStateChangeException;
    protected abstract void pauseApp();
    protected abstract void destroyApp(boolean unconditional) throws MIDletStateChangeException;
    public final void notifyPaused() {
    }
    public final void notifyDestroyed() {
    }
    public final void resumeRequest() {
    }
}
