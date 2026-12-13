// SPDX-License-Identifier: GPL-3.0-only
package java.util;

/**
 * Clean-room CLDC 1.1 {@code java.util.Vector} implementation.
 */
public class Vector {
    protected Object[] elementData;
    protected int elementCount;
    protected int capacityIncrement;

    public Vector() {
        this(10, 0);
    }

    public Vector(int initialCapacity) {
        this(initialCapacity, 0);
    }

    public Vector(int initialCapacity, int capacityIncrement) {
        if (initialCapacity < 0) {
            throw new IllegalArgumentException();
        }
        this.elementData = new Object[initialCapacity];
        this.capacityIncrement = capacityIncrement;
    }

    public synchronized void copyInto(Object[] anArray) {
        System.arraycopy(elementData, 0, anArray, 0, elementCount);
    }

    public synchronized void trimToSize() {
        if (elementCount < elementData.length) {
            Object[] next = new Object[elementCount];
            System.arraycopy(elementData, 0, next, 0, elementCount);
            elementData = next;
        }
    }

    public synchronized void ensureCapacity(int minCapacity) {
        if (minCapacity > elementData.length) {
            ensureCapacityHelper(minCapacity);
        }
    }

    private void ensureCapacityHelper(int minCapacity) {
        int oldCapacity = elementData.length;
        int newCapacity = capacityIncrement > 0 ? oldCapacity + capacityIncrement : oldCapacity * 2;
        if (newCapacity < minCapacity) {
            newCapacity = minCapacity;
        }
        Object[] next = new Object[newCapacity];
        System.arraycopy(elementData, 0, next, 0, elementCount);
        elementData = next;
    }

    public synchronized void setSize(int newSize) {
        if (newSize < 0) {
            throw new ArrayIndexOutOfBoundsException();
        }
        if (newSize > elementCount) {
            if (newSize > elementData.length) {
                ensureCapacityHelper(newSize);
            }
        } else {
            for (int i = newSize; i < elementCount; i++) {
                elementData[i] = null;
            }
        }
        elementCount = newSize;
    }

    public int capacity() {
        return elementData.length;
    }

    public int size() {
        return elementCount;
    }

    public boolean isEmpty() {
        return elementCount == 0;
    }

    public synchronized Enumeration elements() {
        return new org.kilox.internal.VectorEnumeration(this);
    }

    public synchronized boolean contains(Object elem) {
        if (elem == null) {
            for (int i = 0; i < elementCount; i++) {
                if (elementData[i] == null) {
                    return true;
                }
            }
        } else {
            for (int i = 0; i < elementCount; i++) {
                if (elem.equals(elementData[i])) {
                    return true;
                }
            }
        }
        return false;
    }

    public int indexOf(Object elem) {
        return indexOf(elem, 0);
    }

    public synchronized int indexOf(Object elem, int index) {
        if (index < 0) {
            throw new ArrayIndexOutOfBoundsException();
        }
        if (elem == null) {
            for (int i = index; i < elementCount; i++) {
                if (elementData[i] == null) {
                    return i;
                }
            }
        } else {
            for (int i = index; i < elementCount; i++) {
                if (elem.equals(elementData[i])) {
                    return i;
                }
            }
        }
        return -1;
    }

    public synchronized int lastIndexOf(Object elem) {
        if (elem == null) {
            for (int i = elementCount - 1; i >= 0; i--) {
                if (elementData[i] == null) {
                    return i;
                }
            }
        } else {
            for (int i = elementCount - 1; i >= 0; i--) {
                if (elem.equals(elementData[i])) {
                    return i;
                }
            }
        }
        return -1;
    }

    public synchronized int lastIndexOf(Object elem, int index) {
        if (index >= elementCount) {
            throw new IndexOutOfBoundsException();
        }
        if (index < 0) {
            return -1;
        }
        if (elem == null) {
            for (int i = index; i >= 0; i--) {
                if (elementData[i] == null) {
                    return i;
                }
            }
        } else {
            for (int i = index; i >= 0; i--) {
                if (elem.equals(elementData[i])) {
                    return i;
                }
            }
        }
        return -1;
    }

    public synchronized Object elementAt(int index) {
        if (index < 0 || index >= elementCount) {
            throw new ArrayIndexOutOfBoundsException();
        }
        return elementData[index];
    }

    public synchronized Object firstElement() {
        if (elementCount == 0) {
            throw new NoSuchElementException();
        }
        return elementData[0];
    }

    public synchronized Object lastElement() {
        if (elementCount == 0) {
            throw new NoSuchElementException();
        }
        return elementData[elementCount - 1];
    }

    public synchronized void setElementAt(Object obj, int index) {
        if (index < 0 || index >= elementCount) {
            throw new ArrayIndexOutOfBoundsException();
        }
        elementData[index] = obj;
    }

    public synchronized void removeElementAt(int index) {
        if (index < 0 || index >= elementCount) {
            throw new ArrayIndexOutOfBoundsException();
        }
        int tail = elementCount - index - 1;
        if (tail > 0) {
            System.arraycopy(elementData, index + 1, elementData, index, tail);
        }
        elementCount--;
        elementData[elementCount] = null;
    }

    public synchronized void insertElementAt(Object obj, int index) {
        if (index < 0 || index > elementCount) {
            throw new ArrayIndexOutOfBoundsException();
        }
        if (elementCount + 1 > elementData.length) {
            ensureCapacityHelper(elementCount + 1);
        }
        int tail = elementCount - index;
        if (tail > 0) {
            System.arraycopy(elementData, index, elementData, index + 1, tail);
        }
        elementData[index] = obj;
        elementCount++;
    }

    public synchronized void addElement(Object obj) {
        int count = elementCount;
        if (count >= elementData.length) {
            ensureCapacityHelper(count + 1);
        }
        elementData[count] = obj;
        elementCount = count + 1;
    }

    public synchronized boolean removeElement(Object obj) {
        if (obj == null) {
            for (int i = 0; i < elementCount; i++) {
                if (elementData[i] == null) {
                    removeElementAt(i);
                    return true;
                }
            }
        } else {
            for (int i = 0; i < elementCount; i++) {
                Object candidate = elementData[i];
                if (obj.equals(candidate)) {
                    if (i < elementCount && elementData[i] == candidate) {
                        removeElementAt(i);
                        return true;
                    }
                    return false;
                }
            }
        }
        return false;
    }

    public synchronized void removeAllElements() {
        for (int i = 0; i < elementCount; i++) {
            elementData[i] = null;
        }
        elementCount = 0;
    }

    public synchronized String toString() {
        StringBuffer sb = new StringBuffer();
        sb.append('[');
        for (int i = 0; i < elementCount; i++) {
            if (i > 0) {
                sb.append(", ");
            }
            Object elem = elementData[i];
            sb.append(elem == this ? "(this Collection)" : (elem == null ? "null" : elem.toString()));
        }
        sb.append(']');
        return sb.toString();
    }
}
