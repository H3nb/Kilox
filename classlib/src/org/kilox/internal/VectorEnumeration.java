// SPDX-License-Identifier: GPL-3.0-only
package org.kilox.internal;

import java.util.Enumeration;
import java.util.NoSuchElementException;
import java.util.Vector;

/**
 * Live cursor {@link Enumeration} backed by a {@link Vector}.
 */
public final class VectorEnumeration implements Enumeration {
    private final Vector vector;
    private int count;

    public VectorEnumeration(Vector vector) {
        this.vector = vector;
    }

    public boolean hasMoreElements() {
        return count < vector.size();
    }

    public Object nextElement() {
        synchronized (vector) {
            if (count < vector.size()) {
                return vector.elementAt(count++);
            }
        }
        throw new NoSuchElementException();
    }
}
