// SPDX-License-Identifier: GPL-3.0-only
import org.j2mevm.probe.SessionClock;

public final class SwitchCallbackProof {
    private int seen;
    private int result;

    public SwitchCallbackProof() {
        super();
    }

    public void select(int key) {
        int marker;
        switch (key) {
            case -2: marker = 12; break;
            case -1: marker = 11; break;
            case 0: marker = 10; break;
            case 1: marker = 21; break;
            case 2: marker = 22; break;
            default: marker = -1;
        }
        seen = marker;

        SessionClock.delayNanos(10);

        int weight;
        switch (key) {
            case Integer.MIN_VALUE: weight = 100; break;
            case -10000: weight = 200; break;
            case 17: weight = 300; break;
            case Integer.MAX_VALUE: weight = 400; break;
            default: weight = 5;
        }
        result = marker + weight;
    }
}
