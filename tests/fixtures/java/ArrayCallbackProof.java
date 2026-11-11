// SPDX-License-Identifier: GPL-3.0-only
// Original independent callbacks sharing a checkpointed primitive array.
import org.j2mevm.probe.SessionClock;

public final class ArrayCallbackProof {
    private byte[] state;

    public ArrayCallbackProof() {
        super();
        state = new byte[3];
        state[0] = (byte) 127;
    }

    public void enter() {
        state[1] = (byte) 1;
        SessionClock.delayNanos(5);
        state[1] = (byte) 2;
    }

    public void follow() {
        state[2] = (byte) 1;
        SessionClock.delayNanos(10);
        state[2] = (byte) 2;
    }
}
