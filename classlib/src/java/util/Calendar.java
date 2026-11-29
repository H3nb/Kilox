// SPDX-License-Identifier: GPL-3.0-only
package java.util;

/** Clean-room CLDC 1.1 Calendar implementation. */
public abstract class Calendar {
    public static final int YEAR = 1;
    public static final int MONTH = 2;
    public static final int DATE = 5;
    public static final int DAY_OF_MONTH = 5;
    public static final int DAY_OF_WEEK = 7;
    public static final int AM_PM = 9;
    public static final int HOUR = 10;
    public static final int HOUR_OF_DAY = 11;
    public static final int MINUTE = 12;
    public static final int SECOND = 13;
    public static final int MILLISECOND = 14;

    public static final int SUNDAY = 1;
    public static final int MONDAY = 2;
    public static final int TUESDAY = 3;
    public static final int WEDNESDAY = 4;
    public static final int THURSDAY = 5;
    public static final int FRIDAY = 6;
    public static final int SATURDAY = 7;

    public static final int JANUARY = 0;
    public static final int FEBRUARY = 1;
    public static final int MARCH = 2;
    public static final int APRIL = 3;
    public static final int MAY = 4;
    public static final int JUNE = 5;
    public static final int JULY = 6;
    public static final int AUGUST = 7;
    public static final int SEPTEMBER = 8;
    public static final int OCTOBER = 9;
    public static final int NOVEMBER = 10;
    public static final int DECEMBER = 11;

    public static final int AM = 0;
    public static final int PM = 1;

    private static final int FIELD_COUNT = 15;

    protected int[] fields;
    protected boolean[] isSet;
    protected long time;
    protected boolean isTimeSet;
    private TimeZone zone;
    private boolean areFieldsSet;

    protected Calendar() {
        this.fields = new int[FIELD_COUNT];
        this.isSet = new boolean[FIELD_COUNT];
        this.zone = TimeZone.getDefault();
        setTimeInMillis(System.currentTimeMillis());
    }

    public static synchronized Calendar getInstance() {
        return new GregorianCalendar(TimeZone.getDefault());
    }

    public static synchronized Calendar getInstance(TimeZone zone) {
        if (zone == null) {
            throw new NullPointerException();
        }
        return new GregorianCalendar(zone);
    }

    public final Date getTime() {
        return new Date(getTimeInMillis());
    }

    public final void setTime(Date date) {
        if (date == null) {
            throw new NullPointerException();
        }
        setTimeInMillis(date.getTime());
    }

    protected long getTimeInMillis() {
        if (!this.isTimeSet) {
            computeTime();
            this.isTimeSet = true;
        }
        return this.time;
    }

    protected void setTimeInMillis(long millis) {
        this.time = millis;
        this.isTimeSet = true;
        this.areFieldsSet = false;
        computeFields();
        this.areFieldsSet = true;
    }

    public final int get(int field) {
        if (field < 0 || field >= FIELD_COUNT) {
            throw new ArrayIndexOutOfBoundsException();
        }
        complete();
        return this.fields[field];
    }

    public final void set(int field, int value) {
        if (field < 0 || field >= FIELD_COUNT) {
            throw new ArrayIndexOutOfBoundsException();
        }
        if (!this.areFieldsSet && this.isTimeSet) {
            computeFields();
            this.areFieldsSet = true;
        }
        this.fields[field] = value;
        this.isSet[field] = true;
        this.isTimeSet = false;
    }

    public void setTimeZone(TimeZone value) {
        if (value == null) {
            throw new NullPointerException();
        }
        this.zone = value;
        this.areFieldsSet = false;
    }

    public TimeZone getTimeZone() {
        return this.zone;
    }

    public boolean equals(Object obj) {
        if (this == obj) {
            return true;
        }
        if (!(obj instanceof Calendar)) {
            return false;
        }
        Calendar other = (Calendar) obj;
        return getTimeInMillis() == other.getTimeInMillis();
    }

    public boolean before(Object when) {
        if (!(when instanceof Calendar)) {
            return false;
        }
        return getTimeInMillis() < ((Calendar) when).getTimeInMillis();
    }

    public boolean after(Object when) {
        if (!(when instanceof Calendar)) {
            return false;
        }
        return getTimeInMillis() > ((Calendar) when).getTimeInMillis();
    }

    private void complete() {
        if (!this.isTimeSet) {
            computeTime();
            this.isTimeSet = true;
        }
        if (!this.areFieldsSet) {
            computeFields();
            this.areFieldsSet = true;
        }
    }

    protected abstract void computeTime();

    protected abstract void computeFields();
}
