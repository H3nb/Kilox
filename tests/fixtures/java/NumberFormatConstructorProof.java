// SPDX-License-Identifier: GPL-3.0-only
// Original no-double fixture for the CLDC NumberFormatException constructor.
public final class NumberFormatConstructorProof {
    private static NumberFormatException retained;

    public static int answer() {
        try {
            throw new NumberFormatException();
        } catch (NumberFormatException expected) {
            retained = expected;
        }
        return retained == null ? 0 : 42;
    }

    public static int observer() {
        return 17;
    }
}
