// SPDX-License-Identifier: GPL-3.0-only
import java.util.NoSuchElementException;
import java.util.Vector;

public final class VectorProof {
    public static int answer() {
        InspectableVector owned = new InspectableVector(1, 2);
        Vector vector = owned;
        Object[] original = owned.backing();
        if (!vector.isEmpty() || original.length != 1 || owned.increment() != 2) {
            return -1;
        }
        vector.addElement("a");
        if (original[0] != "a" || vector.firstElement() != "a") {
            return -2;
        }
        vector.insertElementAt("b", 0);
        if (owned.backing() == original || vector.capacity() != 3
                || vector.firstElement() != "b" || vector.lastElement() != "a") {
            return -3;
        }
        vector.setSize(4);
        vector.setElementAt("c", 3);
        if (vector.capacity() != 5 || vector.elementAt(2) != null || owned.count() != 4) {
            return -4;
        }
        vector.removeElementAt(1);
        Object[] snapshot = new Object[3];
        vector.copyInto(snapshot);
        if (snapshot[0] != "b" || snapshot[1] != null || snapshot[2] != "c"
                || owned.backing()[3] != null) {
            return -5;
        }
        try {
            vector.elementAt(3);
            return -6;
        } catch (ArrayIndexOutOfBoundsException expected) {
        }
        try {
            new Vector(-1);
            return -7;
        } catch (IllegalArgumentException expected) {
        }
        vector.trimToSize();
        vector.ensureCapacity(6);
        if (vector.size() != 3 || vector.capacity() != 6) {
            return -8;
        }
        vector.removeAllElements();
        if (!vector.isEmpty() || snapshot[2] != "c" || owned.backing()[2] != null) {
            return -9;
        }
        try {
            vector.lastElement();
            return -10;
        } catch (NoSuchElementException expected) {
        }
        Vector empty = new Vector(0);
        empty.addElement("z");
        return empty.capacity() == 1 && empty.lastElement() == "z"
                && new Vector().capacity() == 10 ? 42 : -11;
    }

    public static int idle() {
        return 17;
    }
}

class InspectableVector extends Vector {
    InspectableVector(int capacity, int increment) {
        super(capacity, increment);
    }

    Object[] backing() {
        return elementData;
    }

    int count() {
        return elementCount;
    }

    int increment() {
        return capacityIncrement;
    }
}
