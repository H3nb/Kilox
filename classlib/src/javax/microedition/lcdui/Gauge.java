// SPDX-License-Identifier: GPL-3.0-only
package javax.microedition.lcdui;

/** Clean-room MIDP 2.0 Gauge implementation. */
public class Gauge extends Item {
    public static final int INDEFINITE = -1;
    public static final int CONTINUOUS_IDLE = 0;
    public static final int INCREMENTAL_IDLE = 1;
    public static final int CONTINUOUS_RUNNING = 2;
    public static final int INCREMENTAL_UPDATING = 3;

    private final boolean interactive;
    private int maxValue;
    private int value;
    Alert ownerAlert;
    private java.util.Vector attachedCommands;
    private boolean hasListener;
    private boolean hasDefaultCommand;
    private boolean hasLockedPreferredSize;

    public Gauge(String label, boolean interactive, int maxValue, int initialValue) {
        super();
        if (!isValidMax(interactive, maxValue)) {
            throw new IllegalArgumentException();
        }
        this.interactive = interactive;
        this.maxValue = maxValue;
        this.value = normalizeValue(maxValue, initialValue);
        super.setLabel(label);
    }

    boolean hasAlertForbiddenState() {
        return (this.attachedCommands != null && this.attachedCommands.size() > 0)
                || this.hasListener
                || this.hasDefaultCommand
                || this.hasLockedPreferredSize;
    }

    private void requireNotAlertIndicator() {
        if (this.ownerAlert != null) {
            throw new IllegalStateException();
        }
    }

    private void trackCommand(Command cmd) {
        if (this.attachedCommands == null) {
            this.attachedCommands = new java.util.Vector(2);
        }
        if (!this.attachedCommands.contains(cmd)) {
            this.attachedCommands.addElement(cmd);
        }
    }

    public void setLabel(String label) {
        requireNotAlertIndicator();
        super.setLabel(label);
    }

    public void setLayout(int layout) {
        requireNotAlertIndicator();
        super.setLayout(layout);
    }

    public int getLayout() {
        return super.getLayout();
    }

    public void addCommand(Command cmd) {
        requireNotAlertIndicator();
        super.addCommand(cmd);
        if (cmd != null) {
            trackCommand(cmd);
        }
    }

    public void removeCommand(Command cmd) {
        super.removeCommand(cmd);
        if (cmd != null && this.attachedCommands != null) {
            this.attachedCommands.removeElement(cmd);
        }
    }

    public void setItemCommandListener(ItemCommandListener l) {
        requireNotAlertIndicator();
        super.setItemCommandListener(l);
        this.hasListener = (l != null);
    }

    public void setPreferredSize(int width, int height) {
        requireNotAlertIndicator();
        super.setPreferredSize(width, height);
        this.hasLockedPreferredSize = (width != -1 || height != -1);
    }

    public void setDefaultCommand(Command cmd) {
        requireNotAlertIndicator();
        super.setDefaultCommand(cmd);
        this.hasDefaultCommand = (cmd != null);
        if (cmd != null) {
            trackCommand(cmd);
        }
    }

    public void setValue(int value) {
        this.value = normalizeValue(this.maxValue, value);
        LcduiBridge.notifyItemDirty(this);
    }

    public int getValue() {
        return this.value;
    }

    public void setMaxValue(int maxValue) {
        if (!isValidMax(this.interactive, maxValue)) {
            throw new IllegalArgumentException();
        }
        int previousMax = this.maxValue;
        this.maxValue = maxValue;
        if (previousMax == INDEFINITE && maxValue > 0) {
            this.value = 0;
        } else if (maxValue == INDEFINITE && previousMax > 0) {
            this.value = CONTINUOUS_IDLE;
        } else if (maxValue > 0 && this.value > maxValue) {
            this.value = maxValue;
        }
        LcduiBridge.notifyItemDirty(this);
    }

    public int getMaxValue() {
        return this.maxValue;
    }

    public boolean isInteractive() {
        return this.interactive;
    }

    private static boolean isValidMax(boolean interactive, int maxValue) {
        if (maxValue > 0) {
            return true;
        }
        return !interactive && maxValue == INDEFINITE;
    }

    private static int normalizeValue(int maxValue, int value) {
        if (maxValue == INDEFINITE) {
            if (value < CONTINUOUS_IDLE || value > INCREMENTAL_UPDATING) {
                throw new IllegalArgumentException();
            }
            return value;
        }
        if (value < 0) {
            return 0;
        }
        if (value > maxValue) {
            return maxValue;
        }
        return value;
    }
}
