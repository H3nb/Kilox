// SPDX-License-Identifier: GPL-3.0-only
import javax.microedition.midlet.MIDlet;

public final class CapacityMidlet extends MIDlet {
    private static CapacityMidlet[] instances;
    private static int starts;
    private int activations;

    public CapacityMidlet() {}

    protected void startApp() {
        if (instances == null) {
            instances = new CapacityMidlet[1];
            instances[0] = this;
        } else if (instances[0] != this) {
            starts = -1;
            return;
        }
        activations += 1;
        starts = activations;
    }

    protected void pauseApp() {}
    protected void destroyApp(boolean unconditional) {}
}
