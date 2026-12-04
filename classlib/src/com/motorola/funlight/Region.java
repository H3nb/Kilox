// SPDX-License-Identifier: GPL-3.0-only
package com.motorola.funlight;

/** The vendor API's blank region for a missing light. */
public class Region {
    Region() {}

    public int getID() { return FunLight.BLANK; }
    public int getColor() { return FunLight.BLACK; }
    public int getControl() { return FunLight.QUEUED; }
    public void releaseControl() {}
    public int setColor(int color) { return FunLight.QUEUED; }
    public int setColor(byte red, byte green, byte blue) { return FunLight.QUEUED; }
    public String toString() { return "Blank"; }
}
