// SPDX-License-Identifier: GPL-3.0-only
import com.samsung.util.Vibration;
import javax.microedition.midlet.MIDlet;

public final class SamsungVibrationMidlet extends MIDlet {
    public int result;

    protected void startApp() {
        Vibration instance = new Vibration();
        if (instance != null && !Vibration.isSupported()) result = 1;
    }

    protected void pauseApp() {}
    protected void destroyApp(boolean unconditional) {}
}
