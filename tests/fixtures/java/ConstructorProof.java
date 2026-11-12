// SPDX-License-Identifier: GPL-3.0-only
public class ConstructorProof {
    public static int constructorArgumentsRoot() {
        Object alias = new Object();
        int[] samples = new int[] { 3, 5 };
        ConstructorDerived explicit = new ConstructorDerived(
                11, 0x1122334455667788L, alias, samples);
        if (explicit.value() != 11
                || explicit.wide() != 0x1122334455667788L
                || explicit.reference() != alias
                || explicit.samples() != samples
                || explicit.baseInt() != 12
                || explicit.baseLong() != 0x1122334455667788L
                || explicit.baseReference() != alias
                || samples[1] != 5) {
            return 0;
        }

        ConstructorDerived fromInt = new ConstructorDerived(13);
        if (fromInt.value() != 13
                || fromInt.wide() != 0x1122334455667788L
                || fromInt.baseInt() != 14
                || fromInt.samples()[0] != 13) {
            return 0;
        }

        ConstructorDerived fromNoArg = new ConstructorDerived();
        if (fromNoArg.value() != 7
                || fromNoArg.wide() != 0x1122334455667788L
                || fromNoArg.baseInt() != 8
                || fromNoArg.samples()[1] != 19) {
            return 0;
        }
        return 42;
    }

    public static int throwableConstructorRoot() {
        ConstructorFailure failure = new ConstructorFailure();
        Object alias = failure;
        try {
            throw failure;
        } catch (RuntimeException caught) {
            if (caught != alias) {
                return 0;
            }
            return failure.marker() == 73 ? 42 : 0;
        }
    }
}
