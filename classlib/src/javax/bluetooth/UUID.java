// SPDX-License-Identifier: GPL-3.0-only
package javax.bluetooth;

/**
 * Clean-room JSR-82 UUID.
 */
public class UUID {
    private static final String BASE_UUID = "00001000800000805F9B34FB";
    private final String value;

    public UUID(long uuidValue) {
        if (uuidValue < 0 || uuidValue > 0xFFFFFFFFL) {
            throw new IllegalArgumentException();
        }
        String hex = Long.toString(uuidValue, 16).toUpperCase();
        StringBuffer sb = new StringBuffer(32);
        for (int i = hex.length(); i < 8; i++) {
            sb.append('0');
        }
        sb.append(hex);
        sb.append(BASE_UUID);
        this.value = sb.toString();
    }

    public UUID(String uuidValue, boolean shortUUID) {
        if (uuidValue == null) {
            throw new NullPointerException();
        }
        String upper = uuidValue.toUpperCase();
        if (shortUUID) {
            if (upper.length() < 1 || upper.length() > 8) {
                throw new IllegalArgumentException();
            }
            StringBuffer sb = new StringBuffer(32);
            for (int i = upper.length(); i < 8; i++) {
                sb.append('0');
            }
            sb.append(upper);
            sb.append(BASE_UUID);
            this.value = sb.toString();
        } else {
            if (upper.length() < 1 || upper.length() > 32) {
                throw new IllegalArgumentException();
            }
            StringBuffer sb = new StringBuffer(32);
            for (int i = upper.length(); i < 32; i++) {
                sb.append('0');
            }
            sb.append(upper);
            this.value = sb.toString();
        }
    }

    public String toString() {
        return value;
    }

    public boolean equals(Object other) {
        if (other == this) {
            return true;
        }
        if (!(other instanceof UUID)) {
            return false;
        }
        return value.equals(((UUID) other).value);
    }

    public int hashCode() {
        return value.hashCode();
    }
}
