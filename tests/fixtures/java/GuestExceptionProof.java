// SPDX-License-Identifier: GPL-3.0-only
// Original W19 bounded guest exception hierarchy and null-fault fixture.
public final class GuestExceptionProof {
    private long payload;
    private static Throwable saved;
    private static Throwable published;
    private static int ready;

    public GuestExceptionProof() {
        super();
        GuestExceptionProof alias = this;
        payload = 48L;
        saved = new NullPointerException();
        if (alias != this) payload = 0L;
    }

    private static NullPointerException newNull() {
        return new NullPointerException();
    }

    private static Exception newBase() {
        return new Exception();
    }

    private static Exception consume(Exception value) {
        return value;
    }

    private static int acceptRuntime(RuntimeException value) {
        return value == null ? 0 : 47;
    }

    public static int handlerPass() {
        try {
            throw null;
        } catch (NullPointerException error) {
            return acceptRuntime(error);
        }
    }

    public static int constructorTrace() {
        GuestExceptionProof value = new GuestExceptionProof();
        try {
            throw saved;
        } catch (RuntimeException error) {
            return value.payload == 48L ? 48 : -1;
        } catch (Exception error) {
            return -2;
        } catch (Throwable error) {
            return -3;
        }
    }

    public static int orderedCatch() {
        try {
            throw newNull();
        } catch (NullPointerException error) {
            return 47;
        } catch (Exception error) {
            return 46;
        } catch (Throwable error) {
            return 45;
        }
    }

    public static int baseCatch() {
        try {
            throw newBase();
        } catch (Exception error) {
            return 46;
        } catch (Throwable error) {
            return 45;
        }
    }

    public static int ancestorJoin() {
        Exception value;
        if (ready == -1) value = newNull();
        else value = newBase();
        return consume(value) == null ? 0 : 42;
    }

    public static int nullThrowCatch() {
        try {
            throw null;
        } catch (RuntimeException error) {
            return 43;
        } catch (Exception error) {
            return 44;
        } catch (Throwable error) {
            return 45;
        }
    }

    public static int nullGetField() {
        GuestExceptionProof value = null;
        try {
            return (int) value.payload;
        } catch (RuntimeException error) {
            return 51;
        } catch (Exception error) {
            return 52;
        } catch (Throwable error) {
            return 53;
        }
    }

    public static int nullPutLongField() {
        GuestExceptionProof value = null;
        try {
            value.payload = 73L;
            return 0;
        } catch (RuntimeException error) {
            return 61;
        } catch (Exception error) {
            return 62;
        } catch (Throwable error) {
            return 63;
        }
    }


    public static int nullThrowUncaught() {
        throw null;
    }

    public static int objectLimitNull() {
        int count = 0;
        while (count < 64) {
            new Object();
            count++;
        }
        throw null;
    }

    public static int checkpointCaughtNpe() {
        try {
            throw null;
        } catch (NullPointerException error) {
            saved = error;
            ready = 41;
        }
        int count = 0;
        while (count < 10) count++;
        return ready;
    }

    public static int schedulerReader() {
        while (ready == 0) { }
        return published == null ? -1 : ready;
    }

    public static int schedulerThrower() {
        throw null;
    }

    public static int schedulerPublisher() {
        GuestExceptionProof value = null;
        try {
            value.payload = 73L;
        } catch (NullPointerException error) {
            published = error;
            ready = 41;
        }
        return ready;
    }

    public static int schedulerBusy() {
        int count = 0;
        while (count < 50) count++;
        return 1;
    }
}