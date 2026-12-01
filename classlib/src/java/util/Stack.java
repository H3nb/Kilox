// SPDX-License-Identifier: GPL-3.0-only
package java.util;

/**
 * Clean-room CLDC 1.1 {@code java.util.Stack} implementation.
 */
public class Stack extends Vector {
    public Stack() {}

    public Object push(Object item) {
        addElement(item);
        return item;
    }

    public synchronized Object pop() {
        int len = size();
        if (len == 0) {
            throw new EmptyStackException();
        }
        Object obj = elementAt(len - 1);
        removeElementAt(len - 1);
        return obj;
    }

    public synchronized Object peek() {
        int len = size();
        if (len == 0) {
            throw new EmptyStackException();
        }
        return elementAt(len - 1);
    }

    public boolean empty() {
        return size() == 0;
    }

    public synchronized int search(Object o) {
        int i = lastIndexOf(o);
        if (i >= 0) {
            return size() - i;
        }
        return -1;
    }
}
