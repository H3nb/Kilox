// SPDX-License-Identifier: GPL-3.0-only
import javax.microedition.midlet.MIDlet;

public final class ArrayPolicyMidlet extends MIDlet {
    static int[] values;
    static int[][] nested;
    static int[] child;

    protected void startApp() {
        values = new int[1048577];
        values[1048576] = 17;
        nested = new int[1][1048577];
        nested[0][1048576] = 29;
        child = nested[0];
    }

    protected void pauseApp() {}
    protected void destroyApp(boolean unconditional) {}
}
