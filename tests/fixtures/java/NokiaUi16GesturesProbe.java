// SPDX-License-Identifier: GPL-3.0-only
import com.nokia.mid.ui.gestures.GestureEvent;
import com.nokia.mid.ui.gestures.GestureInteractiveZone;
import com.nokia.mid.ui.gestures.GestureListener;
import com.nokia.mid.ui.gestures.GestureRegistrationManager;
import javax.microedition.lcdui.Display;
import javax.microedition.lcdui.Form;
import javax.microedition.midlet.MIDlet;

public final class NokiaUi16GesturesProbe extends MIDlet implements GestureListener {
    public static int mptVersionOk;
    public static int longPressRepeatedSupported;
    public static int defaultZonePresent;
    public static int defaultZoneExplicitRegisterOk;

    public static int canvasTapCount;
    public static int canvasLongPressCount;
    public static int canvasLongPressRepeatedCount;
    public static int canvasDragCount;
    public static int canvasStartRecog;
    public static int canvasEndRecog;
    public static int canvasZoneWasDefault;

    public static int customTapCount;
    public static int customLongPressCount;
    public static int customStartRecog;
    public static int customEndRecog;
    public static int customPointerEvents;

    private NokiaUi16GesturesCanvas canvas;
    private GestureInteractiveZone defaultZone;
    private Form form;
    private NokiaUi16GesturesCustomItem customItem;

    protected void startApp() {
        String ver = System.getProperty("com.nokia.mid.ui.multipointtouch.version");
        if ("1.0".equals(ver)) {
            mptVersionOk = 1;
        } else if (ver == null) {
            mptVersionOk = -1;
        } else {
            mptVersionOk = 0;
        }

        longPressRepeatedSupported = GestureInteractiveZone.isSupported(
            GestureInteractiveZone.GESTURE_LONG_PRESS_REPEATED
        ) ? 1 : 0;

        this.canvas = new NokiaUi16GesturesCanvas(this);
        GestureRegistrationManager.setListener(this.canvas, this);
        this.defaultZone = GestureRegistrationManager.getInteractiveZone(this.canvas);
        if (this.defaultZone != null) {
            defaultZonePresent = 1;
            this.defaultZone.setLongPressTimeInterval(300);
        }

        this.form = new Form(null);
        this.customItem = new NokiaUi16GesturesCustomItem();
        this.form.append(this.customItem);
        GestureRegistrationManager.setListener(this.customItem, this);
        GestureInteractiveZone ciZone = GestureRegistrationManager.getInteractiveZone(this.customItem);
        if (ciZone != null) {
            ciZone.setLongPressTimeInterval(300);
        }

        Display.getDisplay(this).setCurrent(this.canvas);
    }

    protected void pauseApp() {}

    protected void destroyApp(boolean unconditional) {}

    void registerDefaultZoneExplicitly() {
        if (this.defaultZone != null) {
            defaultZoneExplicitRegisterOk =
                GestureRegistrationManager.register(this.canvas, this.defaultZone) ? 1 : 0;
        }
    }

    void showCustomItemForm() {
        Display.getDisplay(this).setCurrent(this.form);
    }

    public void gestureAction(Object container, GestureInteractiveZone zone, GestureEvent event) {
        int type = event.getType();
        if (container == this.canvas) {
            if (zone == this.defaultZone) {
                canvasZoneWasDefault = 1;
            }
            if (type == GestureInteractiveZone.GESTURE_RECOGNITION_START) {
                canvasStartRecog++;
            } else if (type == GestureInteractiveZone.GESTURE_RECOGNITION_END) {
                canvasEndRecog++;
            } else if (type == GestureInteractiveZone.GESTURE_TAP) {
                canvasTapCount++;
            } else if (type == GestureInteractiveZone.GESTURE_LONG_PRESS) {
                canvasLongPressCount++;
            } else if (type == GestureInteractiveZone.GESTURE_LONG_PRESS_REPEATED) {
                canvasLongPressRepeatedCount++;
            } else if (type == GestureInteractiveZone.GESTURE_DRAG) {
                canvasDragCount++;
            }
        } else if (container == this.customItem) {
            if (type == GestureInteractiveZone.GESTURE_RECOGNITION_START) {
                customStartRecog++;
            } else if (type == GestureInteractiveZone.GESTURE_RECOGNITION_END) {
                customEndRecog++;
            } else if (type == GestureInteractiveZone.GESTURE_TAP) {
                customTapCount++;
            } else if (type == GestureInteractiveZone.GESTURE_LONG_PRESS) {
                customLongPressCount++;
            }
        }
    }
}
