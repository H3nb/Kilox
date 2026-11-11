// SPDX-License-Identifier: GPL-3.0-only
import org.j2mevm.probe.SessionClock;

public final class BooleanCallbackProof {
    private int trace;

    protected void select(boolean enabled) {
        SessionClock.delayNanos(5);
        if (enabled) {
            trace = trace * 10 + 1;
        } else {
            trace = trace * 10 + 2;
        }
    }

    protected void select(int value) {
        trace = trace * 10 + 3;
    }
}
