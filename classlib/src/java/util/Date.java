// SPDX-License-Identifier: GPL-3.0-only
package java.util;

/**
 * Clean-room CLDC 1.1 Date implementation in pure Java.
 */
public class Date {
    private static final long MILLIS_PER_DAY = 86400000L;

    private long time;

    public Date() {
        this.time = System.currentTimeMillis();
    }

    public Date(long date) {
        this.time = date;
    }

    public long getTime() {
        return this.time;
    }

    public void setTime(long time) {
        this.time = time;
    }

    public boolean equals(Object obj) {
        return (obj instanceof Date) && ((Date) obj).time == this.time;
    }

    public int hashCode() {
        return (int) (this.time ^ (this.time >>> 32));
    }

    public String toString() {
        long days = floorDiv(this.time, MILLIS_PER_DAY);
        long rem = this.time - days * MILLIS_PER_DAY;
        int totalSeconds = (int) (rem / 1000L);
        int second = totalSeconds % 60;
        int totalMinutes = totalSeconds / 60;
        int minute = totalMinutes % 60;
        int hour = totalMinutes / 60;

        int dayOfWeek = (int) ((days + 4L) % 7L);
        if (dayOfWeek < 0) {
            dayOfWeek += 7;
        }

        // Civil date from days since 1970-01-01 (proleptic Gregorian).
        long z = days + 719468L;
        long era = (z >= 0 ? z : z - 146096L) / 146097L;
        long doe = z - era * 146097L;
        long yoe = (doe - doe / 1460L + doe / 36524L - doe / 146096L) / 365L;
        int year = (int) (yoe + era * 400L);
        long doy = doe - (365L * yoe + yoe / 4L - yoe / 100L);
        long mp = (5L * doy + 2L) / 153L;
        int day = (int) (doy - (153L * mp + 2L) / 5L + 1L);
        int month = (int) (mp < 10L ? mp + 3L : mp - 9L);
        if (month <= 2) {
            year++;
        }

        StringBuffer sb = new StringBuffer(28);
        sb.append(dayName(dayOfWeek));
        sb.append(' ');
        sb.append(monthName(month - 1));
        sb.append(' ');
        appendTwoDigits(sb, day);
        sb.append(' ');
        appendTwoDigits(sb, hour);
        sb.append(':');
        appendTwoDigits(sb, minute);
        sb.append(':');
        appendTwoDigits(sb, second);
        sb.append(" UTC ");
        sb.append(year);
        return sb.toString();
    }

    private static long floorDiv(long a, long b) {
        long q = a / b;
        long r = a % b;
        if (r != 0L && a < 0L) {
            q--;
        }
        return q;
    }

    private static void appendTwoDigits(StringBuffer sb, int value) {
        if (value < 10) {
            sb.append('0');
        }
        sb.append(value);
    }

    private static String dayName(int index) {
        if (index == 0) return "Sun";
        if (index == 1) return "Mon";
        if (index == 2) return "Tue";
        if (index == 3) return "Wed";
        if (index == 4) return "Thu";
        if (index == 5) return "Fri";
        return "Sat";
    }

    private static String monthName(int index) {
        if (index == 0) return "Jan";
        if (index == 1) return "Feb";
        if (index == 2) return "Mar";
        if (index == 3) return "Apr";
        if (index == 4) return "May";
        if (index == 5) return "Jun";
        if (index == 6) return "Jul";
        if (index == 7) return "Aug";
        if (index == 8) return "Sep";
        if (index == 9) return "Oct";
        if (index == 10) return "Nov";
        return "Dec";
    }
}
