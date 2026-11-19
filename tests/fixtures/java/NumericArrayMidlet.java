// SPDX-License-Identifier: GPL-3.0-only
import javax.microedition.midlet.MIDlet;

public final class NumericArrayMidlet extends MIDlet {
    private long[] sequence;
    private float[][] samples;
    private double[] values;
    static int stage;

    protected void startApp() {
        sequence = new long[3];
        sequence[0] = 0x0123456789ABCDEFL;
        sequence[1] = -9223372036854775808L;
        System.arraycopy(sequence, 0, sequence, 1, 2);

        samples = new float[2][3];
        samples[0][0] = -0.0f;
        samples[0][1] = 0.0f / 0.0f;
        samples[0][2] = 1.401298464324817e-45f;
        System.arraycopy(samples[0], 0, samples[1], 0, 3);

        double[] original = new double[3];
        original[0] = -0.0d;
        original[1] = 0.0d / 0.0d;
        original[2] = 4.9406564584124654e-324d;
        values = new double[3];
        System.arraycopy(original, 0, values, 0, 3);

        if (checkOperands(sequence[1], values[0]) && verify()) stage = 2;
    }

    private static boolean checkOperands(long integer, double floating) {
        stage = 1;
        return integer == 0x0123456789ABCDEFL && 1.0d / floating == -1.0d / 0.0d;
    }

    private boolean verify() {
        return sequence[2] == -9223372036854775808L &&
            1.0f / samples[1][0] == -1.0f / 0.0f &&
            samples[1][1] != samples[1][1] && samples[1][2] == 1.401298464324817e-45f &&
            values[1] != values[1] && values[2] == 4.9406564584124654e-324d;
    }

    protected void pauseApp() {
        if (verify()) stage = 3;
    }

    protected void destroyApp(boolean unconditional) {}
}
