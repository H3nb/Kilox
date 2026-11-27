// SPDX-License-Identifier: GPL-3.0-only

public final class ReflectionExceptionProof extends IllegalAccessException {
    private static InstantiationException unavailable;
    private static IllegalAccessException denied;
    private static NoClassDefFoundError missing;
    private static String detail;

    public ReflectionExceptionProof(String message) {
        super(message);
    }

    public static int answer() {
        detail = new String("denied");
        try {
            throw new InstantiationException();
        } catch (InstantiationException caught) {
            unavailable = caught;
        }
        try {
            throw new IllegalAccessException(detail);
        } catch (Exception caught) {
            denied = (IllegalAccessException) caught;
        }
        try {
            throw new NoClassDefFoundError(detail);
        } catch (Error caught) {
            missing = (NoClassDefFoundError) caught;
        }
        Throwable subclass = new ReflectionExceptionProof(detail);
        if (subclass.getMessage() != detail
                || new InstantiationException(detail).getMessage() != detail
                || new IllegalAccessException().getMessage() != null
                || new Error(detail).getMessage() != detail
                || new NoClassDefFoundError().getMessage() != null) {
            return -1;
        }
        return verify();
    }

    private static int verify() {
        return unavailable.getMessage() == null && denied.getMessage() == detail
                && missing.getMessage() == detail ? 42 : -2;
    }
}
