// SPDX-License-Identifier: GPL-3.0-only
// Original separate reader compiled against non-final field declarations.
public final class ConstantValueReader {
    public static int answer() {
        int result = 0;
        if (ConstantValueProof.INT_VALUE == 42) result += 1;
        if (ConstantValueProof.LONG_VALUE == 0x1122334455667788L) result += 2;
        if (1.0f / ConstantValueProof.FLOAT_VALUE < 0.0f) result += 4;
        if (ConstantValueProof.BOOLEAN_VALUE) result += 35;
        return result;
    }
}
