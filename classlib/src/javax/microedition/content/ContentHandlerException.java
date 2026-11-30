// SPDX-License-Identifier: GPL-3.0-only
package javax.microedition.content;

import java.io.IOException;

/** Clean-room JSR-211 ContentHandlerException. */
public class ContentHandlerException extends IOException {
    public static final int AMBIGUOUS = 2;
    public static final int NO_REGISTERED_HANDLER = 1;
    public static final int TYPE_UNKNOWN = 3;

    private final int errorCode;

    public ContentHandlerException(String reason, int errcode) {
        super(reason);
        this.errorCode = errcode;
    }

    public int getErrorCode() {
        return errorCode;
    }
}
