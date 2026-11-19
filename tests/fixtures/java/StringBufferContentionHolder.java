// SPDX-License-Identifier: GPL-3.0-only
// Holds one StringBuffer monitor across a virtual-time sleep.
public final class StringBufferContentionHolder extends Thread {
    public StringBufferContentionHolder() {
        super();
    }

    public void run() {
        StringBuffer shared = new StringBuffer();
        shared.append("hold");
        StringBufferProof.sharedBuffer = shared;
        synchronized (shared) {
            StringBufferProof.holderEntered = 1;
            try {
                Thread.sleep(1L);
            } catch (InterruptedException interrupted) {
                StringBufferProof.holderInterrupted = 1;
            }
        }
        StringBufferProof.holderCompleted = 1;
    }
}
