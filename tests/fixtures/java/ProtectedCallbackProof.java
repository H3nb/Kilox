// SPDX-License-Identifier: GPL-3.0-only
import org.j2mevm.probe.SessionClock;

public final class ProtectedCallbackProof extends ProtectedCallbackBase {
    protected void enter() {
        append(1);
        SessionClock.delayNanos(5);
        append(2);
    }

    public static int callProtected() {
        new ProtectedCallbackProof().enter();
        return 0;
    }

    public static int callProtectedStatic() {
        staticHook();
        return 0;
    }

    public static int callProtectedSuper() {
        new ProtectedCallbackProof().callSuper();
        return 0;
    }

    public void callSuper() {
        super.suspend();
    }

    public static int peer() {
        return 0;
    }

    private void secret() {
    }
}
