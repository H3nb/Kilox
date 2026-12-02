// SPDX-License-Identifier: GPL-3.0-only
import com.siemens.mp.game.Sound;
import javax.microedition.midlet.MIDlet;

public final class SiemensToneMidlet extends MIDlet {
    protected void startApp() {
        Sound.playTone(-500, 100);
        Sound.playTone(0, 100);
        Sound.playTone(500, -100);
        Sound.playTone(500, 0);
        Sound.playTone(500, 100);
    }

    protected void pauseApp() {}
    protected void destroyApp(boolean unconditional) {}
}
