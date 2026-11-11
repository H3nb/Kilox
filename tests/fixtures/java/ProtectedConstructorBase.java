// SPDX-License-Identifier: GPL-3.0-only
public class ProtectedConstructorBase {
    private int baseValue;

    protected ProtectedConstructorBase() {
        baseValue = 7;
    }

    public int value() {
        return baseValue;
    }

    public static int create() {
        new ProtectedConstructorBase();
        return 0;
    }
}
