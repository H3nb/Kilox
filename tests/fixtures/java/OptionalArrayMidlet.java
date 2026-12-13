// SPDX-License-Identifier: GPL-3.0-only
import javax.microedition.midlet.MIDlet;

// Absent is a compile-time dependency only. It is omitted from the suite.
final class Absent {}

public final class OptionalArrayMidlet extends MIDlet {
    private Absent[] optional;
    private static Absent[] shared;
    public int result;

    private static Absent[] choose(Absent[] input) {
        return input == null ? shared : input;
    }

    protected void startApp() {
        if (optional != null && optional.length > 0 && optional[0] != null) {
            result = -1;
            return;
        }
        try {
            Object item = choose(optional)[0];
        } catch (NullPointerException expected) {
            result = 1;
        }
        try {
            shared = new Absent[1];
        } catch (Error expected) {
            result += 2;
        }
    }

    protected void pauseApp() {}
    protected void destroyApp(boolean unconditional) {}
}
