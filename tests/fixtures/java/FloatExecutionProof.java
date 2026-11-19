// SPDX-License-Identifier: GPL-3.0-only
// Original fixture for 32-bit JVM floating-point execution.
public final class FloatExecutionProof {
    public static float staticValue;
    public float instanceValue;
    public float checkpointValue;

    public FloatExecutionProof() {
    }

    public float add(float operand) {
        return operand + instanceValue;
    }

    public float checkpoint(float value) {
        checkpointValue = value;
        return value;
    }

    public static int answer() {
        staticValue = 3.5f;
        FloatExecutionProof receiver = new FloatExecutionProof();
        receiver.instanceValue = 2.25f;

        float argument = staticValue + 0.5f;
        float returned = receiver.add(argument);
        float sum = returned + staticValue;
        float difference = sum - 1.25f;
        float product = difference * 2.0f;
        float quotient = product / 4.0f;
        float remainder = product % 3.0f;

        float throughCheckpoint = receiver.checkpoint(quotient);
        int result = 0;
        if (returned == 6.25f && staticValue == 3.5f
                && receiver.instanceValue == 2.25f
                && receiver.checkpointValue == 4.25f
                && throughCheckpoint == 4.25f) {
            result += 5;
        }
        if (sum == 9.75f && difference == 8.5f && product == 17.0f
                && quotient == 4.25f && remainder == 2.0f) {
            result += 7;
        }

        int positiveNarrowing = (int) quotient;
        int negativeNarrowing = (int) -quotient;
        if (positiveNarrowing == 4 && negativeNarrowing == -4) {
            result += 3;
        }
        float negativeQuotient = -quotient;
        if (sum > difference && difference < product
                && quotient > remainder && negativeQuotient < 0.0f) {
            result += 5;
        }

        float zero = staticValue - staticValue;
        float notANumber = zero / zero;
        if (notANumber != notANumber && !(notANumber == notANumber)
                && !(notANumber < 0.0f) && !(notANumber > 0.0f)) {
            result += 11;
        }

        float positiveZero = zero;
        float negativeZero = -zero;
        float positiveInfinity = 1.0f / positiveZero;
        float negativeInfinity = 1.0f / negativeZero;
        if (positiveZero == negativeZero && positiveInfinity > 0.0f
                && negativeInfinity < 0.0f
                && positiveInfinity != negativeInfinity) {
            result += 11;
        }
        return result;
    }
}
