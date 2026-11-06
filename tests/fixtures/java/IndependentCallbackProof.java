// SPDX-License-Identifier: GPL-3.0-only
import org.j2mevm.probe.SessionClock;
import org.j2mevm.probe.SessionHost;

public class IndependentCallbackProof {
    private int timerValue;
    private int hostValue;

    public void delayed(int nanos) {
        SessionClock.delayNanos(nanos);
        timerValue = nanos;
    }

    public void echo(int value) {
        hostValue = SessionHost.echo(value);
    }
}
