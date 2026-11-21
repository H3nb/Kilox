// SPDX-License-Identifier: GPL-3.0-only
public class StringConstantValueReader {
    public static int answer() {
        String value = StringConstantValueProducer.VALUE;
        if (value == null) return 1;
        if (value != "constant-value") return 2;
        if (value.intern() != "constant-value") return 3;
        if (StringConstantValueProducer.initSawValue != 42) return 4;
        return 42;
    }
}
