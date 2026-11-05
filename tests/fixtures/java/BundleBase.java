// SPDX-License-Identifier: GPL-3.0-only
public abstract class BundleBase {
    private int item;
    public static int count;

    public BundleBase() {
        item = 10;
        count++;
    }

    public int value() {
        return item;
    }

    public int baseValue() {
        return item;
    }

    public void setBaseValue(int value) {
        item = value;
    }
}
