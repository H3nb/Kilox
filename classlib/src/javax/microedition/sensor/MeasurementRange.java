// SPDX-License-Identifier: MPL-2.0
package javax.microedition.sensor;

/** Clean-room JSR-256 MeasurementRange. */
public class MeasurementRange {
    private final double smallest;
    private final double largest;
    private final double resolution;

    public MeasurementRange(double smallest, double largest, double resolution) {
        this.smallest = smallest;
        this.largest = largest;
        this.resolution = resolution;
    }

    public double getLargestValue() { return largest; }
    public double getResolution() { return resolution; }
    public double getSmallestValue() { return smallest; }
}
