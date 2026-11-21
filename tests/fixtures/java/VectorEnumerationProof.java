// SPDX-License-Identifier: GPL-3.0-only
import java.util.Enumeration;
import java.util.NoSuchElementException;
import java.util.Vector;

public final class VectorEnumerationProof {
    public static int answer() {
        Vector vector = new Vector(1);
        Object token = new Object();
        vector.addElement(token);
        Enumeration one = vector.elements();
        Enumeration two = vector.elements();
        if (one == two || !one.hasMoreElements() || one.nextElement() != token
                || one.hasMoreElements()) {
            return -1;
        }

        vector.addElement(null);
        vector.addElement("last");
        if (!one.hasMoreElements() || two.nextElement() != token) {
            return -2;
        }

        vector = null;
        System.gc();
        if (one.nextElement() != null || one.nextElement() != "last"
                || one.hasMoreElements() || two.nextElement() != null
                || !two.hasMoreElements() || two.nextElement() != "last"
                || two.hasMoreElements()) {
            return -3;
        }
        try {
            one.nextElement();
            return -4;
        } catch (NoSuchElementException expected) {
            return 42;
        }
    }

    public static int idle() {
        return 17;
    }
}
