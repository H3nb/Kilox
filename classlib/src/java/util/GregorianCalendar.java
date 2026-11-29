// SPDX-License-Identifier: GPL-3.0-only
package java.util;

/** Package-private proleptic Gregorian Calendar backing CLDC 1.1 Calendar. */
final class GregorianCalendar extends Calendar {
    private static final long MILLIS_PER_DAY = 86400000L;

    GregorianCalendar(TimeZone zone) {
        super();
        setTimeZone(zone);
        setTimeInMillis(System.currentTimeMillis());
    }

    protected void computeFields() {
        long localMillis = this.time + (long) getTimeZone().getRawOffset();
        long days = floorDiv(localMillis, MILLIS_PER_DAY);
        int millisOfDay = (int) (localMillis - days * MILLIS_PER_DAY);

        int hourOfDay = millisOfDay / 3600000;
        int rem = millisOfDay - hourOfDay * 3600000;
        int minute = rem / 60000;
        rem -= minute * 60000;
        int second = rem / 1000;
        int millisecond = rem - second * 1000;

        // Civil date from days since 1970-01-01 (Howard Hinnant's public-domain algorithm).
        long z = days + 719468L;
        long era = (z >= 0L ? z : z - 146096L) / 146097L;
        long doe = z - era * 146097L;
        long yoe = (doe - doe / 1460L + doe / 36524L - doe / 146096L) / 365L;
        long year = yoe + era * 400L;
        long doy = doe - (365L * yoe + yoe / 4L - yoe / 100L);
        long mp = (5L * doy + 2L) / 153L;
        int day = (int) (doy - (153L * mp + 2L) / 5L + 1L);
        int month1 = (int) (mp + (mp < 10L ? 3L : -9L));
        if (month1 <= 2) {
            year += 1L;
        }

        // 1970-01-01 was Thursday (THURSDAY = 5; SUNDAY = 1 .. SATURDAY = 7).
        int dow = (int) floorMod(days + 4L, 7L) + 1;

        this.fields[YEAR] = (int) year;
        this.fields[MONTH] = month1 - 1;
        this.fields[DATE] = day;
        this.fields[DAY_OF_WEEK] = dow;
        this.fields[HOUR_OF_DAY] = hourOfDay;
        this.fields[AM_PM] = hourOfDay >= 12 ? PM : AM;
        this.fields[HOUR] = hourOfDay % 12;
        this.fields[MINUTE] = minute;
        this.fields[SECOND] = second;
        this.fields[MILLISECOND] = millisecond;

        for (int i = 0; i < this.isSet.length; i++) {
            this.isSet[i] = true;
        }
    }

    protected void computeTime() {
        long year = (long) this.fields[YEAR];
        int month = this.fields[MONTH];
        int day = this.fields[DATE];

        int hourOfDay = this.fields[HOUR_OF_DAY];
        if (!this.isSet[HOUR_OF_DAY] && (this.isSet[HOUR] || this.isSet[AM_PM])) {
            hourOfDay = (this.fields[HOUR] % 12) + (this.fields[AM_PM] == PM ? 12 : 0);
        }
        int minute = this.fields[MINUTE];
        int second = this.fields[SECOND];
        int millisecond = this.fields[MILLISECOND];

        // Normalize month into [0, 11]
        if (month < 0 || month >= 12) {
            long yearDelta = floorDiv((long) month, 12L);
            year += yearDelta;
            month = (int) ((long) month - yearDelta * 12L);
        }
        int month1 = month + 1;

        // Days since 1970-01-01 from civil date (Howard Hinnant's public-domain algorithm).
        long y = month1 <= 2 ? year - 1L : year;
        long era = (y >= 0L ? y : y - 399L) / 400L;
        long yoe = y - era * 400L;
        long doy = (153L * (long) (month1 + (month1 > 2 ? -3 : 9)) + 2L) / 5L + (long) day - 1L;
        long doe = yoe * 365L + yoe / 4L - yoe / 100L + doy;
        long days = era * 146097L + doe - 719468L;

        long localMillis = days * MILLIS_PER_DAY
                + (long) hourOfDay * 3600000L
                + (long) minute * 60000L
                + (long) second * 1000L
                + (long) millisecond;
        this.time = localMillis - (long) getTimeZone().getRawOffset();
    }

    private static long floorDiv(long a, long b) {
        long q = a / b;
        if ((a ^ b) < 0L && (q * b != a)) {
            q -= 1L;
        }
        return q;
    }

    private static long floorMod(long a, long b) {
        return a - floorDiv(a, b) * b;
    }
}
