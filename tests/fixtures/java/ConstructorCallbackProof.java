// SPDX-License-Identifier: GPL-3.0-only
import org.j2mevm.probe.SessionClock;
public class ConstructorCallbackProof {
    private ConstructorDerived constructed;
    private Object savedAlias;
    private int result;

    public ConstructorCallbackProof() {
        super();
    }

    public void constructAndWait(int value) {
        Object alias = new Object();
        int[] samples = new int[] { value, 29 };
        constructed = new ConstructorDerived(
                value, 0x1122334455667788L, alias, samples);
        savedAlias = alias;
        SessionClock.delayNanos(10);
        result = constructed.value() == value
                && constructed.wide() == 0x1122334455667788L
                && constructed.reference() == savedAlias
                && constructed.samples() == samples
                && constructed.baseInt() == value + 1
                && constructed.baseLong() == 0x1122334455667788L
                && constructed.baseReference() == savedAlias
                ? 42 : 0;
    }

    public ConstructorDerived constructed() {
        return constructed;
    }

    public Object savedAlias() {
        return savedAlias;
    }

    public int result() {
        return result;
    }
}
