// SPDX-License-Identifier: GPL-3.0-only
public class StringConstantValueProducer {
    public static String VALUE;
    public static int initSawValue;

    static {
        initSawValue = VALUE == "constant-value" ? 42 : 0;
    }
}
