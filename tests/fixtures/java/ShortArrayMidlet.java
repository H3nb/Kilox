// SPDX-License-Identifier: GPL-3.0-only
import javax.microedition.midlet.MIDlet;

public final class ShortArrayMidlet extends MIDlet {
    private short[] source;
    static short[] saved;
    static int stage;

    protected void startApp() {
        source = new short[4];
        source[0] = -32768;
        source[1] = 32767;
        saved = move(source);
        if (saved != null) stage = 2;
    }

    private short[] move(short[] original) {
        short[] copy = new short[original.length];
        System.arraycopy(original, 0, copy, 0, copy.length);
        System.arraycopy(copy, 0, copy, 1, 3);
        stage = 1;
        if (copy[0] != -32768 || copy[1] != -32768 || copy[2] != 32767 || copy[3] != 0) {
            return null;
        }
        try {
            System.arraycopy(copy, 0, new char[4], 0, 0);
        } catch (ArrayStoreException expected) {
            return copy;
        }
        return null;
    }

    protected void pauseApp() {
        Object value = saved;
        short[] alias = (short[]) value;
        alias[2] = -1;
        if (saved[2] == -1 && source[1] == 32767 && source[2] == 0) stage = 3;
    }

    protected void destroyApp(boolean unconditional) {}
}
