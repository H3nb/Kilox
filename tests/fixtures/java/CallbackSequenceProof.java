// SPDX-License-Identifier: GPL-3.0-only
import org.j2mevm.probe.SessionClock;

public final class CallbackSequenceProof {
    private int trace;

    public void enter() {
        trace += 1;
        SessionClock.delayNanos(5);
        trace += 2;
    }

    public void suspend() {
        trace += 4;
    }

    public void close() {
        trace += 8;
    }
}
