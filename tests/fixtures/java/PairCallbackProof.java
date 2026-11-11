// SPDX-License-Identifier: GPL-3.0-only
import org.j2mevm.probe.SessionClock;

public final class PairCallbackProof {
    private int first;
    private int second;
    private int total;

    public PairCallbackProof() {
        super();
    }

    protected void sizeChanged(int first, int second) {
        this.first = first;
        this.second = second;
        SessionClock.delayNanos(10);
        total = first + second;
    }
}
