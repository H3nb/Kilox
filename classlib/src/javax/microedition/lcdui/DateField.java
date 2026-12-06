// SPDX-License-Identifier: GPL-3.0-only
package javax.microedition.lcdui;

import java.util.Date;
import java.util.TimeZone;

/**
 * Clean-room MIDP 2.0 DateField item.
 */
public class DateField extends Item {
    public static final int DATE = 1;
    public static final int TIME = 2;
    public static final int DATE_TIME = 3;

    private int mode;
    private Date date;
    private final TimeZone timeZone;

    public DateField(String label, int mode) {
        this(label, mode, null);
    }

    public DateField(String label, int mode, TimeZone timeZone) {
        super();
        setLabel(label);
        setInputMode(mode);
        this.timeZone = timeZone != null ? timeZone : TimeZone.getDefault();
    }

    public Date getDate() {
        return date != null ? new Date(date.getTime()) : null;
    }

    public void setDate(Date date) {
        this.date = date != null ? new Date(date.getTime()) : null;
        LcduiBridge.notifyItemDirty(this);
    }

    public int getInputMode() {
        return mode;
    }

    public void setInputMode(int mode) {
        if (mode != DATE && mode != TIME && mode != DATE_TIME) {
            throw new IllegalArgumentException();
        }
        this.mode = mode;
        LcduiBridge.notifyItemDirty(this);
    }
}
