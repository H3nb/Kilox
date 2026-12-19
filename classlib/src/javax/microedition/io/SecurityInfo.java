// SPDX-License-Identifier: MPL-2.0
package javax.microedition.io;

/**
 * Clean-room MIDP 2.0 SecurityInfo interface.
 */
public interface SecurityInfo {
    String getProtocolName();
    String getProtocolVersion();
    String getCipherSuite();
}
