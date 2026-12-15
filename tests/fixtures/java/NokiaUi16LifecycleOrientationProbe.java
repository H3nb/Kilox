// SPDX-License-Identifier: GPL-3.0-only
import com.nokia.mid.ui.lcdui.DisplayStateListener;
import com.nokia.mid.ui.lcdui.ForegroundUnavailableException;
import com.nokia.mid.ui.lcdui.LCDUIUtils;
import com.nokia.mid.ui.orientation.Orientation;
import com.nokia.mid.ui.orientation.OrientationListener;
import javax.microedition.lcdui.Display;
import javax.microedition.midlet.MIDlet;

public final class NokiaUi16LifecycleOrientationProbe extends MIDlet
        implements DisplayStateListener, OrientationListener {
    public static int initialOrientation;
    public static int initialAppOrientation;
    public static int displayActiveCount;
    public static int displayInactiveCount;
    public static int displayRefMatched;
    public static int lastActiveCheckInActiveCb;
    public static int lastActiveCheckInInactiveCb;
    public static int isActiveAfterShow;
    public static int isActiveWhenBackgrounded;
    public static int isActiveAfterResume;
    public static int setCurrentNoWaitForegroundOk;
    public static int setCurrentNoWaitBackgroundThrew;
    public static int orientationChangedCount;
    public static int lastOrientationEvent;
    public static int orientationAfterSet;
    public static int appOrientationAfterSet;
    public static int invalidOrientationThrew;
    public static int sizeChangedCount;
    public static int lastSizeW;
    public static int lastSizeH;
    public static int canvasWidth;
    public static int canvasHeight;

    private Display display;
    private NokiaUi16LifecycleCanvas canvas;
    private boolean initialized;

    protected void startApp() {
        if (!this.initialized) {
            this.initialized = true;
            this.display = Display.getDisplay(this);
            this.canvas = new NokiaUi16LifecycleCanvas(this);
            initialOrientation = Orientation.getDisplayOrientation();
            initialAppOrientation = Orientation.getAppOrientation();
            LCDUIUtils.setDisplayStateListener(this.display, this);
            Orientation.addOrientationListener(this);
            this.display.setCurrent(this.canvas);
        } else {
            this.display.setCurrent(this.canvas);
        }
    }

    protected void pauseApp() {
        isActiveWhenBackgrounded = LCDUIUtils.isDisplayActive(this.display) ? 1 : 0;
        try {
            LCDUIUtils.setCurrentNoWaitForForeground(this.display, this.canvas);
        } catch (ForegroundUnavailableException expected) {
            setCurrentNoWaitBackgroundThrew = 1;
        }
    }

    protected void destroyApp(boolean unconditional) {}

    public void displayActive(Display d) {
        displayActiveCount++;
        if (d == this.display) {
            displayRefMatched = 1;
        }
        lastActiveCheckInActiveCb = LCDUIUtils.isDisplayActive(d) ? 1 : 0;
    }

    public void displayInactive(Display d) {
        displayInactiveCount++;
        lastActiveCheckInInactiveCb = LCDUIUtils.isDisplayActive(d) ? 1 : 0;
    }

    public void displayOrientationChanged(int newOrientation) {
        orientationChangedCount++;
        lastOrientationEvent = newOrientation;
    }

    void handleKey(int keyCode) {
        if (keyCode == 49) {
            isActiveAfterShow = LCDUIUtils.isDisplayActive(this.display) ? 1 : 0;
            try {
                LCDUIUtils.setCurrentNoWaitForForeground(this.display, this.canvas);
                setCurrentNoWaitForegroundOk = 1;
            } catch (ForegroundUnavailableException unexpected) {
                setCurrentNoWaitForegroundOk = -1;
            }
        } else if (keyCode == 50) {
            this.display.setCurrent(null);
        } else if (keyCode == 51) {
            Orientation.setAppOrientation(Orientation.ORIENTATION_LANDSCAPE);
            orientationAfterSet = Orientation.getDisplayOrientation();
            appOrientationAfterSet = Orientation.getAppOrientation();
        } else if (keyCode == 52) {
            Orientation.setAppOrientation(Orientation.ORIENTATION_LANDSCAPE_180);
            orientationAfterSet = Orientation.getDisplayOrientation();
            appOrientationAfterSet = Orientation.getAppOrientation();
            try {
                Orientation.setAppOrientation(99);
            } catch (IllegalArgumentException expected) {
                invalidOrientationThrew = 1;
            }
        } else if (keyCode == 53) {
            canvasWidth = this.canvas.getWidth();
            canvasHeight = this.canvas.getHeight();
            orientationAfterSet = Orientation.getDisplayOrientation();
            appOrientationAfterSet = Orientation.getAppOrientation();
            isActiveAfterResume = LCDUIUtils.isDisplayActive(this.display) ? 1 : 0;
        }
    }
}
