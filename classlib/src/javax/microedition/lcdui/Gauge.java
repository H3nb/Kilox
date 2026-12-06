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
    private int layout;

    public Gauge(String label, boolean interactive, int maxValue, int initialValue) {
        super();
        if (!isValidMax(interactive, maxValue)) {
            throw new IllegalArgumentException();
        }
        this.interactive = interactive;
        this.maxValue = maxValue;
        this.value = normalizeValue(maxValue, initialValue);
        setLabel(label);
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

    public void setLayout(int layout) {
        if ((layout & ~0x7F33) != 0) {
            throw new IllegalArgumentException();
        }
        this.layout = layout;
    }

    public int getLayout() {
        return this.layout;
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
