// SPDX-License-Identifier: GPL-3.0-only
package javax.microedition.sensor;

/**
 * Clean-room JSR-256 Data interface.
 */
public interface Data {
    double[] getDoubleValues();
    int[] getIntValues();
    Object[] getObjectValues();
    long getTimestamp(int index);
    float getUncertainty(int index);
    boolean isValid(int index);
}
