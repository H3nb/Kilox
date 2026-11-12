// SPDX-License-Identifier: GPL-3.0-only
public class ConstructorBase {
    private int baseInt;
    private long baseLong;
    private Object baseReference;

    protected ConstructorBase(int value, long wide, Object reference) {
        baseInt = value;
        baseLong = wide;
        baseReference = reference;
    }

    public int baseInt() {
        return baseInt;
    }

    public long baseLong() {
        return baseLong;
    }

    public Object baseReference() {
        return baseReference;
    }
}
