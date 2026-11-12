// SPDX-License-Identifier: GPL-3.0-only
public class ConstructorDerived extends ConstructorBase {
    private int value;
    private long wide;
    private Object reference;
    private int[] samples;

    public ConstructorDerived() {
        this(7, 0x1122334455667788L, new Object(), new int[] { 7, 19 });
    }

    public ConstructorDerived(int value) {
        this(value, 0x1122334455667788L, new Object(),
                new int[] { value, 19 });
    }

    public ConstructorDerived(int value, long wide, Object reference,
            int[] samples) {
        super(value + 1, wide, reference);
        this.value = value;
        this.wide = wide;
        this.reference = reference;
        this.samples = samples;
    }

    public int value() {
        return value;
    }

    public long wide() {
        return wide;
    }

    public Object reference() {
        return reference;
    }

    public int[] samples() {
        return samples;
    }
}
