// SPDX-License-Identifier: MPL-2.0
package java.util;

/**
 * Package-visible snapshot {@link Enumeration} used by {@link Hashtable}.
 */
final class HashtableEnumeration implements Enumeration {
    private final Object[] items;
    private int index;

    HashtableEnumeration(Object[] items) {
        this.items = items;
    }

    public boolean hasMoreElements() {
        return index < items.length;
    }

    public Object nextElement() {
        if (index >= items.length) {
            throw new NoSuchElementException();
        }
        return items[index++];
    }
}
