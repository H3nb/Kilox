// SPDX-License-Identifier: GPL-3.0-only
import javax.microedition.midlet.MIDlet;
import javax.microedition.rms.*;

public final class RmsOwnerProbe extends MIDlet {
    public static int result;

    protected void startApp() {
        try {
            result = OwnerCheck.check();
        } catch (RecordStoreException unexpected) {
            result = -1;
        }
    }
    protected void pauseApp() {}
    protected void destroyApp(boolean unconditional) {}
}
