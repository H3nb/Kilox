// SPDX-License-Identifier: GPL-3.0-only
public final class SystemPropertyProof {
    private static int phase;

    public static int answer() {
        if (!"CLDC-1.1".equals(System.getProperty("microedition.configuration"))
                || !"ISO-8859-1".equals(System.getProperty("microedition.encoding"))
                || !"Kilox".equals(System.getProperty("microedition.platform"))
                || System.getProperty("microedition.profiles") != null
                || System.getProperty("MICROEDITION.ENCODING") != null
                || System.getProperty("os.name") != null) {
            return -1;
        }
        try {
            System.getProperty(null);
            return -2;
        } catch (NullPointerException expected) {
        }
        try {
            System.getProperty("");
            return -3;
        } catch (IllegalArgumentException expected) {
        }

        new Object();
        Object retained = new Object();
        int identity = System.identityHashCode(retained);
        phase = 1;
        System.gc();
        return System.identityHashCode(retained) == identity
                && System.identityHashCode(null) == 0 ? 42 : -4;
    }
}
