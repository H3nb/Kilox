// SPDX-License-Identifier: GPL-3.0-only

public final class ReflectiveNewProof {
    static int initialized;
    private static ReflectiveProduct retained;

    public static int answer() throws Exception {
        Class type = Class.forName("ReflectiveProduct");
        ReflectiveProduct first = (ReflectiveProduct) type.newInstance();
        ReflectiveProduct second = (ReflectiveProduct) type.newInstance();
        retained = first;
        if (first == second || first.serial != 11 || second.serial != 12 || initialized != 1) {
            return -1;
        }
        if (Class.forName("java.lang.String").newInstance().getClass()
                != Class.forName("java.lang.String")) {
            return -2;
        }
        if (canInstantiate(Class.forName("java.lang.Runnable"))
                || canInstantiate(new int[1].getClass())
                || canInstantiate(Class.forName("ReflectiveNoDefault"))) {
            return -3;
        }
        try {
            Class.forName("ReflectivePrivate").newInstance();
            return -4;
        } catch (IllegalAccessException denied) {
            if (ReflectivePrivate.constructed != 0) {
                return -5;
            }
        }
        try {
            Class.forName("ReflectiveThrowing").newInstance();
            return -6;
        } catch (IllegalAccessException thrownByConstructor) {
            if (thrownByConstructor.getMessage() != "constructor") {
                return -7;
            }
        }
        Class missing = null;
        try {
            missing.newInstance();
            return -8;
        } catch (NullPointerException expected) {
            return 42;
        }
    }

    private static boolean canInstantiate(Class type) throws IllegalAccessException {
        try {
            type.newInstance();
            return true;
        } catch (InstantiationException absent) {
            return false;
        }
    }

    public static int observer() {
        return initialized;
    }
}

final class ReflectiveProduct {
    static int next;
    final int serial;

    static {
        next = 10;
        ReflectiveNewProof.initialized++;
    }

    ReflectiveProduct() {
        serial = ++next;
    }
}

final class ReflectiveNoDefault {
    ReflectiveNoDefault(int ignored) {}
}

final class ReflectivePrivate {
    static int constructed;

    private ReflectivePrivate() {
        constructed++;
    }
}

final class ReflectiveThrowing {
    ReflectiveThrowing() throws IllegalAccessException {
        throw new IllegalAccessException("constructor");
    }
}
