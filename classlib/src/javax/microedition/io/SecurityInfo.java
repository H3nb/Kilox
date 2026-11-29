// SPDX-License-Identifier: GPL-3.0-only
package javax.microedition.io;

/**
 * Clean-room MIDP 2.0 SecurityInfo interface.
 */
public interface SecurityInfo {
    String getProtocolName();
    String getProtocolVersion();
    String getCipherSuite();
}
