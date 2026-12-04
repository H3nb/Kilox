// SPDX-License-Identifier: GPL-3.0-only
package javax.microedition.midlet;

/** Compile-time stub matching Kilox VM's built-in javax.microedition.midlet.MIDlet. */
public abstract class MIDlet {
    protected MIDlet() {}
    protected abstract void startApp();
    protected abstract void pauseApp();
    protected abstract void destroyApp(boolean unconditional);
    public final void notifyDestroyed() {}
    public final int checkPermission(String permission) { return 0; }
}
