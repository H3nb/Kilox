// SPDX-License-Identifier: GPL-3.0-only
package javax.microedition.lcdui;

/** Clean-room MIDP 2.0 Alert implementation. */
public class Alert extends Screen {
    public static final int FOREVER = -2;
    public static final Command DISMISS_COMMAND = new Command("", 4, 0);
    private static final int DEFAULT_TIMEOUT = 2000;

    private String text;
    private Image image;
    private Image imageSnapshot;
    private AlertType alertType;
    private int timeout;
    private Gauge indicator;

    public Alert(String title) {
        this(title, null, null, null);
    }

    public Alert(String title, String alertText, Image alertImage, AlertType alertType) {
        super();
        this.text = alertText;
        this.image = alertImage;
        this.imageSnapshot = alertImage != null ? LcduiBridge.snapshotImage(alertImage) : null;
        this.alertType = alertType;
        this.timeout = DEFAULT_TIMEOUT;
        setTitle(title);
    }

    public int getDefaultTimeout() {
        return DEFAULT_TIMEOUT;
    }

    public int getTimeout() {
        return LcduiBridge.effectiveAlertTimeout(this, this.timeout);
    }

    public void setTimeout(int time) {
        if (time != FOREVER && time <= 0) {
            throw new IllegalArgumentException();
        }
        this.timeout = time;
        LcduiBridge.notifyScreenDirty(this, false, true);
    }

    public String getString() {
        return this.text;
    }

    public void setString(String str) {
        this.text = str;
        LcduiBridge.notifyScreenDirty(this, true, false);
    }

    public Image getImage() {
        return this.image;
    }

    public void setImage(Image img) {
        this.image = img;
        this.imageSnapshot = img != null ? LcduiBridge.snapshotImage(img) : null;
        LcduiBridge.notifyScreenDirty(this, true, false);
    }

    public AlertType getType() {
        return this.alertType;
    }

    public void setType(AlertType type) {
        this.alertType = type;
        LcduiBridge.notifyScreenDirty(this, false, false);
    }

    public Gauge getIndicator() {
        return this.indicator;
    }

    public void setIndicator(Gauge indicator) {
        if (indicator != null && indicator.isInteractive()) {
            throw new IllegalArgumentException();
        }
        this.indicator = indicator;
        LcduiBridge.notifyScreenDirty(this, false, false);
    }
}
