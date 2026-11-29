// SPDX-License-Identifier: GPL-3.0-only
package java.util;

/** Package-private fixed-offset TimeZone backing CLDC 1.1 TimeZone. */
final class FixedTimeZone extends TimeZone {
    private final String id;
    private final int rawOffset;

    FixedTimeZone(String id, int rawOffset) {
        this.id = id;
        this.rawOffset = rawOffset;
    }

    public int getOffset(int era, int year, int month, int day, int dayOfWeek, int millis) {
        return this.rawOffset;
    }

    public int getRawOffset() {
        return this.rawOffset;
    }

    public boolean useDaylightTime() {
        return false;
    }

    public String getID() {
        return this.id;
    }
}
