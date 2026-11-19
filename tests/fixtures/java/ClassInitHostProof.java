// SPDX-License-Identifier: GPL-3.0-only
import org.j2mevm.probe.SessionHost;

public final class ClassInitHostProof {
    public static int owner() { return InitHostGate.read(); }

    public static int waiter() {
        try {
            return InitHostGate.read();
        } catch (NoClassDefFoundError expected) {
            return 42;
        }
    }
}

final class InitHostGate {
    private static int value = SessionHost.echo(7);
    public InitHostGate() {}
    public static int read() { return value; }
}
