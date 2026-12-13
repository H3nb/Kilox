// SPDX-License-Identifier: GPL-3.0-only
package com.siemens.mp.media;

public class MediaException extends Exception {
    public MediaException() {}
    public MediaException(String reason) { super(reason); }
}
