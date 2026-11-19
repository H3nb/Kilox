// SPDX-License-Identifier: GPL-3.0-only
// Waits for the StringBuffer monitor owner, then attempts an append.
public final class StringBufferContentionAppender extends Thread {
    public StringBufferContentionAppender() {
        super();
    }

    public void run() {
        while (StringBufferProof.holderEntered == 0) {
            Thread.yield();
        }
        StringBufferProof.appendStarted = 1;
        StringBufferProof.sharedBuffer.append("!");
        StringBufferProof.appendCompleted = 1;
    }
}
