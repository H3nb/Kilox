// SPDX-License-Identifier: GPL-3.0-only
package javax.microedition.lcdui;

/** Clean-room MIDP 2.0 AlertType implementation. */
public class AlertType {
    public static final AlertType ALARM = new AlertType(0);
    public static final AlertType CONFIRMATION = new AlertType(1);
    public static final AlertType ERROR = new AlertType(2);
    public static final AlertType INFO = new AlertType(3);
    public static final AlertType WARNING = new AlertType(4);

    private final int kind;

    protected AlertType() {
        this.kind = 3;
    }

    private AlertType(int kind) {
        this.kind = kind;
    }

    public boolean playSound(Display display) {
        if (display == null) {
            throw new NullPointerException();
        }
        return LcduiBridge.playAlertSound(display, this.kind);
    }
}
