// SPDX-License-Identifier: GPL-3.0-only
import org.j2mevm.probe.SessionClock;

public final class GcSessionProof {
    public GcNode retained;
    public GcNode alias;
    public int[] values;
    public GcNode discarded;
    public long retainedWide;
    public int marker;

    public GcSessionProof() {
        retained = new GcNode(null, 7);
        alias = retained;
        values = new int[] { 7, 11 };
        retainedWide = 0x1122334455667788L;

        GcNode first = new GcNode(null, 13);
        discarded = new GcNode(first, 17);
        first.next = discarded;
    }

    public void tick(int count) {
        discarded = null;
        for (int i = 0; i < count; i++) {
            new GcNode(null, i);
        }
        retained.value = values[0] + values[1];
        SessionClock.delayNanos(10);
        marker = retained.value + 24;
    }

    public long readRetainedWide() {
        return retainedWide;
    }
}
