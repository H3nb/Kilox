// SPDX-License-Identifier: GPL-3.0-only
import com.nokia.mid.sound.Sound;
import com.nokia.mid.ui.DirectGraphics;
import com.nokia.mid.ui.DirectUtils;
import com.nokia.mid.ui.FullCanvas;
import java.io.InterruptedIOException;
import java.io.UnsupportedEncodingException;
import javax.microedition.lcdui.Display;
import javax.microedition.lcdui.Graphics;
import javax.microedition.lcdui.Image;
import javax.microedition.midlet.MIDlet;

/**
 * Original MIDlet proof exercising classlib Nokia UI (FullCanvas, DirectUtils,
 * DirectGraphics), Nokia Sound, and CLDC Character/Boolean/Short/exceptions.
 */
public class ClasslibNokiaMidlet extends MIDlet {
    public int checksPassed;
    private NokiaScene canvas;

    public ClasslibNokiaMidlet() {
        this.checksPassed = 0;
    }

    protected void startApp() {
        if (this.canvas == null) {
            this.canvas = new NokiaScene(this);
        }
        Display.getDisplay(this).setCurrent(this.canvas);
    }

    protected void pauseApp() {}

    protected void destroyApp(boolean unconditional) {}

    public static final class NokiaScene extends FullCanvas {
        private final Image redSprite;

        public NokiaScene(ClasslibNokiaMidlet owner) {
            int ok = 1;

            // Verify CLDC Character / Boolean / Short / exceptions from classlib
            if (!Character.isDigit('7')
                    || Character.toUpperCase('a') != 'A'
                    || Character.toLowerCase('Z') != 'z'
                    || Character.digit('f', 16) != 15) {
                ok = 0;
            }
            if (!Boolean.TRUE.booleanValue() || Boolean.FALSE.booleanValue()) {
                ok = 0;
            }
            if (Short.parseShort("1234") != 1234 || Short.parseShort("-10", 16) != -16) {
                ok = 0;
            }
            boolean caughtEnc = false;
            try {
                throw new UnsupportedEncodingException("test");
            } catch (UnsupportedEncodingException e) {
                caughtEnc = true;
            }
            InterruptedIOException iio = new InterruptedIOException("io");
            iio.bytesTransferred = 7;
            if (!caughtEnc || iio.bytesTransferred != 7) {
                ok = 0;
            }

            // Verify live Nokia Sound playback state machine
            Sound snd = new Sound(440, 100L);
            if (snd.getState() != Sound.SOUND_STOPPED || Sound.getConcurrentSoundCount(Sound.FORMAT_TONE) != 1) {
                ok = 0;
            }
            snd.setGain(128);
            snd.play(1);
            if (snd.getGain() != 128 || snd.getState() != Sound.SOUND_PLAYING) {
                ok = 0;
            }
            snd.stop();
            if (snd.getState() != Sound.SOUND_STOPPED) {
                ok = 0;
            }

            // Create a 2x2 mutable ARGB image via DirectUtils
            this.redSprite = DirectUtils.createImage(2, 2, 0xffff0000);
            if (this.redSprite.getWidth() != 2 || this.redSprite.getHeight() != 2) {
                ok = 0;
            }

            // FullCanvas must forbid addCommand with IllegalStateException
            boolean caughtCmd = false;
            try {
                addCommand(null);
            } catch (IllegalStateException e) {
                caughtCmd = true;
            }
            if (!caughtCmd) {
                ok = 0;
            }

            owner.checksPassed = ok;
        }

        protected void paint(Graphics g) {
            g.setColor(0x00000000);
            g.fillRect(0, 0, getWidth(), getHeight());

            DirectGraphics dg = DirectUtils.getDirectGraphics(g);
            dg.setARGBColor(0x8000ff00);
            if (dg.getAlphaComponent() != 0x80) {
                return;
            }

            // Draw 2x2 red image at (0, 0) via DirectGraphics.drawImage
            dg.drawImage(this.redSprite, 0, 0, Graphics.TOP | Graphics.LEFT, DirectGraphics.FLIP_HORIZONTAL);

            // Draw 2x2 green pixels via short[] TYPE_USHORT_4444_ARGB at (2, 0)
            short[] green4444 = new short[] {
                (short) 0xf0f0, (short) 0xf0f0, (short) 0xf0f0, (short) 0xf0f0
            };
            dg.drawPixels(
                green4444,
                true,
                0,
                2,
                2,
                0,
                2,
                2,
                0,
                DirectGraphics.TYPE_USHORT_4444_ARGB
            );

            // Fill a 2x2 blue square at (2, 2) via DirectGraphics.fillPolygon
            int[] xs = new int[] { 2, 3, 3, 2 };
            int[] ys = new int[] { 2, 2, 3, 3 };
            dg.fillPolygon(xs, 0, ys, 0, 4, 0xff0000ff);
        }
    }
}
