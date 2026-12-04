// SPDX-License-Identifier: GPL-3.0-only
package com.motorola.funlight;

/** Fun Lights compatibility for a device with no physical regions. */
public class FunLight {
    public static final int BLACK = 0;
    public static final int BLANK = 0;
    public static final int BLUE = 0x0000ff;
    public static final int CYAN = 0x00ffff;
    public static final int GREEN = 0x00ff00;
    public static final int MAGENTA = 0xff00ff;
    public static final int OFF = BLACK;
    public static final int ON = 0xffffff;
    public static final int RED = 0xff0000;
    public static final int WHITE = 0xffffff;
    public static final int YELLOW = 0xffff00;
    public static final int SUCCESS = 0;
    public static final int QUEUED = 1;
    public static final int IGNORED = 2;

    private static final Region BLANK_REGION = new Region();

    private FunLight() {}

    public static Region getRegion(int id) { return BLANK_REGION; }
    public static Region[] getRegions() { return null; }
    public static int[] getRegionsIDs() { return null; }
    public static int getControl() { return QUEUED; }
    public static void releaseControl() {}
    public static int setColor(int color) { return QUEUED; }
    public static int setColor(byte red, byte green, byte blue) { return QUEUED; }
}
