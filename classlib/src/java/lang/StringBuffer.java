// SPDX-License-Identifier: GPL-3.0-only
package java.lang;

public final class StringBuffer {
    private char[] chars;
    private int length;

    public StringBuffer() {
        chars = new char[16];
    }

    public StringBuffer(int capacity) {
        chars = new char[capacity];
    }

    public StringBuffer(String text) {
        length = text.length();
        chars = new char[checkedAdd(length, 16)];
        text.getChars(0, length, chars, 0);
    }

    public synchronized int length() { return length; }
    public synchronized int capacity() { return chars.length; }

    public synchronized void ensureCapacity(int minimum) {
        grow(minimum);
    }

    private static int checkedAdd(int left, int right) {
        if (right > 2147483647 - left) throw new OutOfMemoryError();
        return left + right;
    }

    private void grow(int minimum) {
        if (minimum <= chars.length) return;
        int doubled = chars.length > 1073741822 ? 2147483647 : chars.length * 2 + 2;
        char[] expanded = new char[minimum > doubled ? minimum : doubled];
        System.arraycopy(chars, 0, expanded, 0, length);
        chars = expanded;
    }

    public synchronized void setLength(int newLength) {
        if (newLength < 0) throw new IndexOutOfBoundsException();
        grow(newLength);
        for (int index = length; index < newLength; index++) chars[index] = 0;
        length = newLength;
    }

    public synchronized char charAt(int index) {
        if (index < 0 || index >= length) throw new StringIndexOutOfBoundsException();
        return chars[index];
    }

    public synchronized void setCharAt(int index, char value) {
        if (index < 0 || index >= length) throw new StringIndexOutOfBoundsException();
        chars[index] = value;
    }

    public synchronized void getChars(int start, int end, char[] dst, int offset) {
        if (start < 0 || end > length || start > end) throw new IndexOutOfBoundsException();
        System.arraycopy(chars, start, dst, offset, end - start);
    }

    public synchronized StringBuffer append(Object value) {
        return append(value == null ? "null" : value.toString());
    }

    public synchronized StringBuffer append(String text) {
        if (text == null) text = "null";
        int count = text.length();
        int pos = length;
        int end = pos + count;
        if (end < 0 || end > chars.length) {
            end = checkedAdd(pos, count);
            grow(end);
        }
        text.getChars(0, count, chars, pos);
        length = end;
        return this;
    }

    public synchronized StringBuffer append(char[] source) {
        return append(source, 0, source.length);
    }

    public synchronized StringBuffer append(char[] source, int offset, int count) {
        int available = source.length;
        if (offset < 0 || count < 0 || offset > available - count)
            throw new IndexOutOfBoundsException();
        int pos = length;
        int end = pos + count;
        if (end < 0 || end > chars.length) {
            end = checkedAdd(pos, count);
            grow(end);
        }
        System.arraycopy(source, offset, chars, pos, count);
        length = end;
        return this;
    }

    public synchronized StringBuffer append(char value) {
        int pos = length;
        if (pos >= chars.length) {
            grow(checkedAdd(pos, 1));
        }
        chars[pos] = value;
        length = pos + 1;
        return this;
    }

    public synchronized StringBuffer append(boolean value) { return append(value ? "true" : "false"); }
    public synchronized StringBuffer append(int value) { return append(String.valueOf(value)); }
    public StringBuffer append(long value) {
        synchronized (this) {
            return append(String.valueOf(value));
        }
    }
    public synchronized StringBuffer append(float value) { return append(Float.toString(value)); }
    public synchronized StringBuffer append(double value) { return append(Double.toString(value)); }

    private int openGap(int offset, int count) {
        int end = checkedAdd(length, count);
        grow(end);
        System.arraycopy(chars, offset, chars, offset + count, length - offset);
        return end;
    }

    public synchronized StringBuffer insert(int offset, String text) {
        if (offset < 0 || offset > length) throw new StringIndexOutOfBoundsException();
        if (text == null) text = "null";
        int count = text.length();
        int end = openGap(offset, count);
        text.getChars(0, count, chars, offset);
        length = end;
        return this;
    }

    public synchronized StringBuffer insert(int offset, char[] source) {
        if (offset < 0 || offset > length) throw new StringIndexOutOfBoundsException();
        int count = source.length;
        int end = openGap(offset, count);
        System.arraycopy(source, 0, chars, offset, count);
        length = end;
        return this;
    }

    public synchronized StringBuffer insert(int offset, char value) {
        if (offset < 0 || offset > length) throw new StringIndexOutOfBoundsException();
        int end = openGap(offset, 1);
        chars[offset] = value;
        length = end;
        return this;
    }

    public synchronized StringBuffer insert(int offset, Object value) {
        return insert(offset, value == null ? "null" : value.toString());
    }

    public synchronized StringBuffer insert(int offset, boolean value) { return insert(offset, value ? "true" : "false"); }
    public synchronized StringBuffer insert(int offset, int value) { return insert(offset, String.valueOf(value)); }
    public synchronized StringBuffer insert(int offset, long value) { return insert(offset, String.valueOf(value)); }
    public synchronized StringBuffer insert(int offset, float value) { return insert(offset, Float.toString(value)); }
    public synchronized StringBuffer insert(int offset, double value) { return insert(offset, Double.toString(value)); }

    public synchronized StringBuffer delete(int start, int end) {
        if (end > length) end = length;
        if (start < 0 || start > end) throw new StringIndexOutOfBoundsException();
        System.arraycopy(chars, end, chars, start, length - end);
        length -= end - start;
        return this;
    }

    public synchronized StringBuffer deleteCharAt(int index) {
        if (index < 0 || index >= length) throw new StringIndexOutOfBoundsException();
        System.arraycopy(chars, index + 1, chars, index, length - index - 1);
        length--;
        return this;
    }

    public synchronized StringBuffer reverse() {
        for (int left = 0, right = length - 1; left < right; left++, right--) {
            char first = chars[left];
            chars[left] = chars[right];
            chars[right] = first;
        }
        return this;
    }

    public synchronized String toString() { return new String(chars, 0, length); }
}
