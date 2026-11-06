// SPDX-License-Identifier: GPL-3.0-only
import org.j2mevm.probe.SessionHost;

public class ConstructingHostProof {
    private int value;

    public ConstructingHostProof() {
        value = SessionHost.echo(11);
    }
}
