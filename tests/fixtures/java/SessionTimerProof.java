// SPDX-License-Identifier: GPL-3.0-only
import org.j2mevm.probe.SessionClock;

public class SessionTimerProof {
    public static int first() {
        return SessionClock.delayNanos(10) + 10;
    }

    public static int early() {
        return SessionClock.delayNanos(5) + 20;
    }

    public static int later() {
        return SessionClock.delayNanos(10) + 30;
    }

    public static int peer() {
        return SessionClock.delayNanos(0) + 40;
    }
}
