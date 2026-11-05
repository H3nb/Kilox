// SPDX-License-Identifier: GPL-3.0-only
public class BundleRight extends BundleBase implements BundleAction {
    private int item;

    public BundleRight() {
        item = 30;
    }

    public int value() {
        return item;
    }

    public int act(int value) {
        return this.value() - value;
    }

    public long wide(long value) {
        return value - 2L;
    }

    public void mark(int value) {
        item = value;
    }
}
