// SPDX-License-Identifier: GPL-3.0-only
package com.samsung.util;

/**
 * Clean-room Samsung MIDP Vibration extension stub.
 */
public class Vibration {
    // Some MIDlets construct this utility before querying its static API.
    // Samsung API 1.0 documents no public constructor or instance state.
    public Vibration() {
    }

    public static boolean isSupported() {
        return false;
    }

    public static void start(int duration, int strength) {
    }

    public static void stop() {
    }
}
