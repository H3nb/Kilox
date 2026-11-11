// SPDX-License-Identifier: GPL-3.0-only
// Compilation-only contract for original fixtures. Excluded from application JARs.
package javax.microedition.midlet;

public abstract class MIDlet {
    protected MIDlet() {
    }

    protected abstract void startApp();
    protected abstract void pauseApp();
    protected abstract void destroyApp(boolean unconditional);
}
