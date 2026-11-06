// SPDX-License-Identifier: GPL-3.0-only
public class BundleLeft extends BundleBase implements BundleAction {
    private int item;
    public static int count;

    public BundleLeft() {
        super();
        item = 20;
        count++;
    }

    public int value() {
        return item + super.value();
    }

    public int act(int value) {
        return this.value() + value;
    }

    public long wide(long value) {
        return value + 2L;
    }

    public void mark(int value) {
        item = value;
    }

    public int privateAndSuper(int value) {
        try {
            return scale(value) + super.value();
        } catch (Throwable failure) {
            return -1;
        }
    }

    private int scale(int value) {
        return value + 3;
    }

    public int rewrittenReceiver() {
        int prefix = 41;
        BundleBase replacement = new BundleMiddle();
        return prefix + replacement.value();
    }
}
