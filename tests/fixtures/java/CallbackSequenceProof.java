// SPDX-License-Identifier: GPL-3.0-only
import org.j2mevm.probe.SessionClock;

public final class CallbackSequenceProof {
    private int trace;

    public void enter() {
        trace = trace * 10 + 1;
        SessionClock.delayNanos(5);
        trace = trace * 10 + 2;
    }

    public void suspend() {
        trace = trace * 10 + 3;
    }

    public void close() {
        trace = trace * 10 + 4;
    }
}
