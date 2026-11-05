// SPDX-License-Identifier: GPL-3.0-only
public class BundleFault extends RuntimeException {
    private int code;

    public BundleFault() {
        super();
        code = 73;
    }

    public int code() {
        return code;
    }
}
