// SPDX-License-Identifier: GPL-3.0-only
package java.util;

/** Clean-room CLDC 1.1 TimeZone implementation. */
public abstract class TimeZone {
    private static final TimeZone UTC = new FixedTimeZone("GMT", 0);

    public TimeZone() {
    }

    public abstract int getOffset(int era, int year, int month, int day, int dayOfWeek, int millis);

    public abstract int getRawOffset();

    public abstract boolean useDaylightTime();

    public String getID() {
        return "GMT";
    }

    public static synchronized TimeZone getDefault() {
        return UTC;
    }

    public static synchronized TimeZone getTimeZone(String ID) {
        if (ID == null) {
            throw new NullPointerException();
        }
        if ("GMT".equals(ID) || "UTC".equals(ID) || "GMT+0".equals(ID) || "GMT-0".equals(ID)) {
            return UTC;
        }
        if (ID.startsWith("GMT+") || ID.startsWith("GMT-")) {
            int offset = parseGmtOffsetMillis(ID);
            if (offset != Integer.MIN_VALUE) {
                return new FixedTimeZone(ID, offset);
            }
        }
        return UTC;
    }

    public static String[] getAvailableIDs() {
        return new String[] { "GMT", "UTC" };
    }

    private static int parseGmtOffsetMillis(String id) {
        int sign = id.charAt(3) == '-' ? -1 : 1;
        int len = id.length();
        int pos = 4;
        int hours = 0;
        int hourDigits = 0;
        while (pos < len && hourDigits < 2) {
            char ch = id.charAt(pos);
            if (ch < '0' || ch > '9') {
                break;
            }
            hours = hours * 10 + (ch - '0');
            hourDigits++;
            pos++;
        }
        if (hourDigits == 0 || hours > 23) {
            return Integer.MIN_VALUE;
        }
        int minutes = 0;
        if (pos < len) {
            if (id.charAt(pos) == ':') {
                pos++;
            }
            int minDigits = 0;
            while (pos < len && minDigits < 2) {
                char ch = id.charAt(pos);
                if (ch < '0' || ch > '9') {
                    return Integer.MIN_VALUE;
                }
                minutes = minutes * 10 + (ch - '0');
                minDigits++;
                pos++;
            }
            if (minDigits != 2 || minutes > 59 || pos != len) {
                return Integer.MIN_VALUE;
            }
        }
        return sign * ((hours * 60) + minutes) * 60000;
    }
}
