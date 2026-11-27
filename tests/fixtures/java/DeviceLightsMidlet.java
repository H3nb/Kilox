// SPDX-License-Identifier: GPL-3.0-only
import com.nokia.mid.ui.DeviceControl;
import javax.microedition.midlet.MIDlet;

public final class DeviceLightsMidlet extends MIDlet {
    private static int rejected;
    private static IllegalArgumentException lastFault;

    protected void startApp() {
        DeviceControl.setLights(0, 75);
        reject(1, 10);
        reject(0, 101);
        reject(0, -1);
    }

    private static void reject(int light, int level) {
        try {
            DeviceControl.setLights(light, level);
        } catch (IllegalArgumentException fault) {
            rejected++;
            lastFault = fault;
        }
    }

    protected void pauseApp() {
        DeviceControl.setLights(0, 0);
    }

    protected void destroyApp(boolean unconditional) {
    }
}
