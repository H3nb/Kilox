// SPDX-License-Identifier: GPL-3.0-only
package javax.microedition.io;

/**
 * Clean-room SecurityInfo value returned by HttpsConnection and SecureConnection.
 */
final class KiloxSecurityInfo implements SecurityInfo {
    private final String protocolName;
    private final String protocolVersion;
    private final String cipherSuite;

    KiloxSecurityInfo(String protocolName, String protocolVersion, String cipherSuite) {
        this.protocolName = protocolName;
        this.protocolVersion = protocolVersion;
        this.cipherSuite = cipherSuite;
    }

    static SecurityInfo parseEncoded(String encoded) {
        if (encoded == null) {
            return null;
        }
        int first = indexOfChar(encoded, '\n', 0);
        if (first < 0) {
            return null;
        }
        int second = indexOfChar(encoded, '\n', first + 1);
        if (second < 0) {
            return null;
        }
        return new KiloxSecurityInfo(
            encoded.substring(0, first),
            encoded.substring(first + 1, second),
            encoded.substring(second + 1)
        );
    }

    private static int indexOfChar(String s, char ch, int from) {
        for (int i = from; i < s.length(); i++) {
            if (s.charAt(i) == ch) {
                return i;
            }
        }
        return -1;
    }

    public String getProtocolName() {
        return protocolName;
    }

    public String getProtocolVersion() {
        return protocolVersion;
    }

    public String getCipherSuite() {
        return cipherSuite;
    }
}
