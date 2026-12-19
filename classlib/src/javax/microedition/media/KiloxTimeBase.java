// SPDX-License-Identifier: MPL-2.0
package javax.microedition.media;

/**
 * Clean-room JSR-135 TimeBase backed by the VM virtual clock (in microseconds).
 */
public final class KiloxTimeBase implements TimeBase {
    public long getTime() {
        return System.currentTimeMillis() * 1000L;
    }
}
