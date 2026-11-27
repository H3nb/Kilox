// SPDX-License-Identifier: GPL-3.0-only
import java.io.IOException;
import java.util.Vector;

public final class ObjectStringProof {
    static int hashCalls;

    public static int answer() {
        Object key = new ObjectStringKey();
        if (!key.toString().equals("ObjectStringKey@ffffffff") || hashCalls != 1) return -1;
        Object custom = new ObjectStringOverride();
        ObjectStringOverride constructed = (ObjectStringOverride) custom;
        if (!custom.toString().equals("override")
                || !constructed.baseDescription().equals("ObjectStringOverride@a")
                || !constructed.constructorDescription.equals("ObjectStringOverride@a")
                || !constructed.constructorTypeCheck) return -2;
        Object failure = new IOException("detail");
        if (!failure.toString().equals("java.io.IOException: detail")) return -3;
        Object string = new String("text");
        if (string.toString() != string) return -4;
        Object number = new Integer(-99);
        Object longNumber = new Long(-9000000000L);
        if (!number.toString().equals("-99") || !longNumber.toString().equals("-9000000000")) return -5;
        Object array = new int[0];
        if (!array.toString().equals("[I@".concat(Integer.toHexString(array.hashCode())))) return -6;
        Object classObject = key.getClass();
        if (!classObject.toString().equals("class ObjectStringKey")) return -7;
        Object buffer = new StringBuffer("abc");
        if (!buffer.toString().equals("abc")) return -8;
        return 42;
    }

    public static int unboundVectorDescription() {
        Vector vector = new Vector();
        return vector.toString().length();
    }
}

final class ObjectStringKey {
    public int hashCode() {
        ObjectStringProof.hashCalls++;
        return -1;
    }
}

final class ObjectStringOverride {
    final String constructorDescription;
    final boolean constructorTypeCheck;

    ObjectStringOverride() {
        constructorDescription = super.toString();
        constructorTypeCheck = getClass().isInstance(this);
    }

    public int hashCode() {
        return 10;
    }

    public String baseDescription() {
        return super.toString();
    }

    public String toString() {
        return "override";
    }
}
