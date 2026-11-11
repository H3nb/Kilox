// SPDX-License-Identifier: GPL-3.0-only
public abstract class ProtectedCallbackBase {
    private int trace;

    public final void append(int digit) {
        trace = trace * 10 + digit;
    }

    protected abstract void enter();

    protected void suspend() {
        append(3);
    }

    protected final void close() {
        append(4);
    }

    protected static void staticHook() {
    }
}
