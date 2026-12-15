// SPDX-License-Identifier: GPL-3.0-only
import com.nokia.mid.midlet.InvocationListener;
import com.nokia.mid.midlet.InvocationManager;
import javax.microedition.midlet.MIDlet;

public class NokiaMidletInvocationProbe extends MIDlet implements InvocationListener {
    public static int initialNullOk;
    public static int registeredSameOk;
    public static int callbackCount;
    public static int clearedNullOk;

    public void onArgsUpdated() {
        callbackCount++;
    }

    protected void startApp() {
        initialNullOk = InvocationManager.getInvocationListener() == null ? 1 : 0;
        InvocationManager.setInvocationListener(this);
        InvocationListener current = InvocationManager.getInvocationListener();
        registeredSameOk = current == this ? 1 : 0;
        if (current != null) {
            current.onArgsUpdated();
        }
        InvocationManager.setInvocationListener(null);
        clearedNullOk = InvocationManager.getInvocationListener() == null ? 1 : 0;
    }

    protected void pauseApp() {}

    protected void destroyApp(boolean unconditional) {}
}
