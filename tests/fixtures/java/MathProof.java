// SPDX-License-Identifier: GPL-3.0-only

public final class MathProof {
    private static Class owner;
    private static Math[] empty;
    private static int intMinimum;
    private static long longMinimum;
    private static float floatNegativeZero;
    private static double doublePositiveZero;

    public static int answer() throws ClassNotFoundException {
        owner = Class.forName("java.lang.Math");
        empty = new Math[1];
        intMinimum = Math.abs(-2147483648);
        longMinimum = Math.abs(-9223372036854775808L);
        floatNegativeZero = Math.min(0.0f, -0.0f);
        doublePositiveZero = Math.max(-0.0, 0.0);
        return verify();
    }

    private static int verify() throws ClassNotFoundException {
        if (owner != Class.forName("java.lang.Math") || empty[0] != null
                || empty.getClass() != Class.forName("[Ljava.lang.Math;")
                || Math.min(intMinimum, 7) != intMinimum
                || Math.max(intMinimum, -17) != -17
                || Math.min(91L, longMinimum) != longMinimum
                || Math.max(longMinimum, 4294967297L) != 4294967297L) {
            return -1;
        }
        if (Math.abs(-41) != 41 || Math.abs(-4294967297L) != 4294967297L
                || Math.abs(-2.25f) != 2.25f || Math.abs(-2.25) != 2.25
                || 1.0f / Math.abs(floatNegativeZero) != 1.0f / 0.0f
                || 1.0 / Math.abs(-0.0) != 1.0 / 0.0) {
            return -2;
        }
        if (1.0f / floatNegativeZero != -1.0f / 0.0f
                || 1.0 / doublePositiveZero != 1.0 / 0.0
                || 1.0f / Math.max(0.0f, -0.0f) != 1.0f / 0.0f
                || 1.0 / Math.min(-0.0, 0.0) != -1.0 / 0.0) {
            return -3;
        }
        float nanFloat = 0.0f / 0.0f;
        double nanDouble = 0.0 / 0.0;
        if (Math.min(4.0f, nanFloat) == 4.0f || Math.max(nanFloat, 3.0f) == 3.0f
                || Math.min(nanDouble, -4.0) == -4.0 || Math.max(-3.0, nanDouble) == -3.0) {
            return -4;
        }
        if (Math.floor(-1.25) != -2.0 || Math.ceil(1.25) != 2.0
                || 1.0 / Math.ceil(-0.25) != -1.0 / 0.0
                || Math.sqrt(2.0) != 1.4142135623730951
                || 1.0 / Math.sqrt(-0.0) != -1.0 / 0.0) {
            return -5;
        }
        if (1.0 / Math.sin(-0.0) != -1.0 / 0.0
                || 1.0 / Math.tan(-0.0) != -1.0 / 0.0
                || Math.cos(0.0) != 1.0
                || Math.abs(Math.sin(Math.PI / 6.0) - 0.5) > 0.00000000000001
                || Math.abs(Math.toDegrees(Math.toRadians(180.0)) - 180.0) > 0.00000000001) {
            return -6;
        }
        return 42;
    }
}
