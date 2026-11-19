// SPDX-License-Identifier: GPL-3.0-only
// Original CLDC 1.1 double arithmetic and lifecycle fixture.
import javax.microedition.midlet.MIDlet;
import javax.microedition.midlet.MIDletStateChangeException;

public final class DoubleExecutionProof extends MIDlet {
    public static double staticValue;
    public double instanceValue;
    public double checkpointValue;
    public double mixedResult;
    public int phase;
    public int diagnostic;

    public DoubleExecutionProof() {
    }

    public double storeCheckpoint(double value) {
        checkpointValue = value;
        return value;
    }

    public double mixedInstance(long first, double left, int middle,
            double right, long last) {
        return left + first - middle + right + last;
    }

    public static double mixedStatic(long first, double left, int middle,
            double right) {
        return left + first - middle + right;
    }

    public static double nestedCombine(double left, double right) {
        double sum = left + right;
        double difference = sum - right;
        return difference + right;
    }

    public int finishPhase(double seed) {
        double first = seed + checkpointValue;
        double combined = nestedCombine(first, instanceValue);
        if (combined == 15.25d && staticValue == 2.25d
                && mixedResult == 14.75d) {
            return answer();
        }
        return 0;
    }

    public int answer() {
        staticValue = 2.25d;
        double added = instanceValue + staticValue;
        double subtracted = added - 4.5d;
        double multiplied = (added - 5.75d) * 2.5d;
        double divided = (added - 0.25d) / 2.0d;
        double remainder = (added + 0.75d) % 3.0d;
        double negated = -divided;
        double stored = storeCheckpoint(5.25d);
        double staticMixed = mixedStatic(3L, 2.25d, 1, 6.5d);
        double instanceMixed = mixedInstance(3L, 2.25d, 1, 6.5d, 5L);

        if (added != 8.75d || subtracted != 4.25d
                || multiplied != 7.5d || divided != 4.25d
                || remainder != 0.5d || negated != -4.25d
                || stored != 5.25d || checkpointValue != 5.25d
                || staticMixed != 10.75d || instanceMixed != 15.75d) {
            return 0;
        }

        if (!(added > subtracted && subtracted < added
                && multiplied >= divided && remainder <= divided
                && added != subtracted && divided == 4.25d)) {
            return 0;
        }

        return specialAndNarrowing(0.0d, 1.0d, added, 3000000000.75d)
                && widening(3L, 4, 16777217.0d) ? 42 : 0;
    }

    private static boolean specialAndNarrowing(double zero, double one,
            double small, double longInput) {
        double positiveZero = zero;
        double negativeZero = -positiveZero;
        double notANumber = zero / zero;
        double positiveInfinity = one / positiveZero;
        double negativeInfinity = one / negativeZero;
        if (positiveZero != negativeZero || !(positiveInfinity > zero)
                || !(negativeInfinity < zero)
                || positiveInfinity == negativeInfinity
                || notANumber == notANumber
                || notANumber < one || notANumber <= one
                || notANumber > one || notANumber >= one) {
            return false;
        }

        double largePositive = 1.0e300d;
        double largeNegative = -1.0e300d;
        int positiveInt = (int) small;
        int negativeInt = (int) -small;
        int saturatedPositiveInt = (int) largePositive;
        int saturatedNegativeInt = (int) largeNegative;
        int nanInt = (int) notANumber;
        int infinityInt = (int) positiveInfinity;
        long positiveLong = (long) longInput;
        long negativeLong = (long) -longInput;
        long saturatedPositiveLong = (long) largePositive;
        long saturatedNegativeLong = (long) largeNegative;
        long nanLong = (long) notANumber;
        long infinityLong = (long) negativeInfinity;
        if (positiveInt != 8 || negativeInt != -8
                || saturatedPositiveInt != 2147483647
                || saturatedNegativeInt != -2147483648
                || nanInt != 0 || infinityInt != 2147483647
                || positiveLong != 3000000000L
                || negativeLong != -3000000000L
                || saturatedPositiveLong != 9223372036854775807L
                || saturatedNegativeLong != -9223372036854775808L
                || nanLong != 0L || infinityLong != -9223372036854775808L) {
            return false;
        }
        return true;
    }

    private static boolean widening(long longValue, int intValue, double singleSource) {
        double fromLong = longValue;
        double fromInt = intValue;
        float roundedSingle = (float) singleSource;
        double widenedSingle = roundedSingle;
        if (fromLong != 3.0d || fromInt != 4.0d
                || roundedSingle != 16777216.0f
                || widenedSingle != 16777216.0d) {
            return false;
        }
        return true;
    }

    protected void startApp() throws MIDletStateChangeException {
        if (phase == 0) {
            staticValue = 2.25d;
            instanceValue = 6.5d;
            storeCheckpoint(7.25d);
            mixedResult = mixedInstance(3L, instanceValue, 2,
                    staticValue, 5L);
            phase = 1;
            return;
        }
        if (phase == 1) {
            diagnostic = finishPhase(1.5d);
            phase = 2;
        }
    }

    protected void pauseApp() {
    }

    protected void destroyApp(boolean unconditional)
            throws MIDletStateChangeException {
    }
}
