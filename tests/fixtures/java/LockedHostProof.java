// SPDX-License-Identifier: GPL-3.0-only
import org.j2mevm.probe.SessionHost;

public class LockedHostProof {
    private static Object shared;

    public static int locked() {
        Object lock = new Object();
        shared = lock;
        synchronized (lock) {
            return SessionHost.echo(9);
        }
    }

    public static int peer() {
        synchronized (shared) {
            return 40;
        }
    }
}
