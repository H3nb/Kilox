// SPDX-License-Identifier: GPL-3.0-only
import java.io.EOFException;
import java.io.IOException;

public final class IoExceptionProof extends IOException {
    private static IOException retained;
    static int overrideCalls;

    public IoExceptionProof(String message) {
        super(message);
    }

    public static int answer() {
        String message = new String("end");
        try {
            throw new EOFException(message);
        } catch (RuntimeException wrong) {
            return -1;
        } catch (IOException caught) {
            retained = caught;
        }
        if (retained.getMessage() != message) {
            return -2;
        }
        Throwable subclass = new IoExceptionProof("detail");
        if (subclass.getMessage() != "detail") {
            return -3;
        }
        if (new IOException("detail").getMessage() != "detail"
                || new IOException().getMessage() != null
                || new EOFException().getMessage() != null) {
            return -4;
        }
        IOException empty = null;
        try {
            empty.getMessage();
            return -5;
        } catch (NullPointerException caught) {
            return caught.getMessage() == null ? 42 : -6;
        }
    }

    public static int observer() {
        return 17;
    }

    public static int describe() {
        if (!"java.io.IOException".equals(new IOException().toString())
                || !"java.io.IOException: detail".equals(new IOException("detail").toString())
                || !"java.io.IOException: ".equals(new IOException("").toString())
                || !"java.io.EOFException: end".equals(new EOFException("end").toString())
                || !"IoExceptionProof: detail".equals(new IoExceptionProof("detail").toString())) {
            return -1;
        }
        overrideCalls = 0;
        IOException overridden = new IOExceptionMessageOverride();
        if (!"IOExceptionMessageOverride: override".equals(overridden.toString())) {
            return -2;
        }
        if (overrideCalls != 1) {
            return -3;
        }
        return 42;
    }
}

class IOExceptionMessageOverride extends IOException {
    IOExceptionMessageOverride() {
        super("stored");
    }

    public String getMessage() {
        IoExceptionProof.overrideCalls++;
        return "override";
    }
}
