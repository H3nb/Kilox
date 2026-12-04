// SPDX-License-Identifier: GPL-3.0-only
package com.motorola.multimedia;

import java.util.TimerTask;

/** Compatibility entry points for an absent handset vibrator. */
public class Vibrator extends TimerTask {
    public static final int MAX_VIBRATE_TIME = 300000;
    public static final int MIN_PAUSE_TIME = 2000;

    private Vibrator() {}

    public void run() {}
    public static void vibratorOn() {}
    public static void vibratorOff() {}
    public static void setVibrateTone(int tone) {}

    public static void vibrateFor(int timeInMs) {
        checkDuration(timeInMs);
    }

    public static void vibratePeriodically(int timeInMs) {
        if (timeInMs < MIN_PAUSE_TIME || timeInMs > MAX_VIBRATE_TIME) {
            throw new IllegalArgumentException();
        }
    }

    public static void vibratePeriodically(int timeOnInMs, int timeOffInMs) {
        checkDuration(timeOnInMs);
        if (timeOffInMs < MIN_PAUSE_TIME) {
            throw new IllegalArgumentException();
        }
    }

    private static void checkDuration(int millis) {
        if (millis <= 0 || millis > MAX_VIBRATE_TIME) {
            throw new IllegalArgumentException();
        }
    }
}
