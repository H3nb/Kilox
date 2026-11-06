// SPDX-License-Identifier: GPL-3.0-only
import org.j2mevm.probe.SessionHost;

public class SessionHostProof {
    public static int first() {
        return (int) (0x100000010L + SessionHost.echo(7));
    }

    public static int second() {
        return SessionHost.echo(-3) + 20;
    }

    public static int peer() {
        return 40;
    }
}
