// SPDX-License-Identifier: GPL-3.0-only
public final class ScalarArrayProof {
    private static byte staticByte;
    private static short staticShort;
    private static char staticChar;
    private static boolean staticBoolean;

    public ScalarArrayProof() {
        super();
    }

    private static byte echoByte(byte value) {
        return value;
    }

    private static short echoShort(short value) {
        return value;
    }

    private static char echoChar(char value) {
        return value;
    }

    private static boolean echoBoolean(boolean value) {
        return value;
    }

    private static byte narrowByte(int value) {
        return (byte) value;
    }

    private static short narrowShort(int value) {
        return (short) value;
    }

    private static char narrowChar(int value) {
        return (char) value;
    }

    static int combine(byte b, short s, char c, boolean z) {
        return echoByte(b) + echoShort(s) + echoChar(c) + (echoBoolean(z) ? 1 : 0);
    }

    public static int staticFields() {
        staticByte = narrowByte(128);
        staticShort = narrowShort(32769);
        staticChar = narrowChar(-10240);
        staticBoolean = true;
        int result = 0;
        if (echoByte(staticByte) == -128) result += 1;
        if (echoShort(staticShort) == -32767) result += 2;
        if (echoChar(staticChar) == 55296) result += 4;
        if (echoBoolean(staticBoolean)) result += 8;
        if (combine(staticByte, staticShort, staticChar, staticBoolean) == 22402) result += 16;
        return result;
    }

    public static int falseBooleanField() {
        staticBoolean = false;
        return combine((byte) 0, (short) 0, (char) 0, staticBoolean);
    }

    public static int constructAndCallback() {
        char[] units = new char[3];
        units[1] = narrowChar(-1);
        units[2] = narrowChar(-10240);
        ScalarArrayCell cell = new ScalarArrayCell(
                narrowByte(128), narrowShort(32769), narrowChar(-10240), true, units);
        return cell.callback(units);
    }

}

final class ScalarArrayCell {
    private byte byteValue;
    private short shortValue;
    private char charValue;
    private boolean booleanValue;
    private char[] units;

    public ScalarArrayCell(byte b, short s, char c, boolean z, char[] value) {
        super();
        byteValue = b;
        shortValue = s;
        charValue = c;
        booleanValue = z;
        units = value;
    }

    int callback(char[] expectedAlias) {
        if (units != expectedAlias) {
            return -1;
        }
        int result = 0;
        if (byteValue == -128) result += 1;
        if (shortValue == -32767) result += 2;
        if (charValue == 55296) result += 4;
        if (booleanValue) result += 8;
        if (units[0] == 0) result += 16;
        if (units[1] == 65535) result += 32;
        if (units[2] == 55296) result += 64;
        if (ScalarArrayProof.combine(byteValue, shortValue, charValue, booleanValue) == 22402) {
            result += 128;
        }
        return result;
    }
}
