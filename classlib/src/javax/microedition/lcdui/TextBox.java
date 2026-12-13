// SPDX-License-Identifier: GPL-3.0-only
package javax.microedition.lcdui;

/** Clean-room MIDP 2.0 TextBox implementation. */
public class TextBox extends Screen {
    private String text;
    private int maxSize;
    private int constraints;

    public TextBox(String title, String text, int maxSize, int constraints) {
        super();
        int capacity = TextField.normalizeCapacity(maxSize);
        if (!TextField.isValidConstraints(constraints)) {
            throw new IllegalArgumentException();
        }
        String initial = text;
        if (initial == null) {
            initial = "";
        }
        if (initial.length() > capacity || !TextField.isValidText(constraints, initial)) {
            throw new IllegalArgumentException();
        }
        this.text = initial;
        this.maxSize = capacity;
        this.constraints = constraints;
        setTitle(title);
    }

    public String getString() {
        return this.text;
    }

    public void setString(String text) {
        String next = text;
        if (next == null) {
            next = "";
        }
        if (next.length() > this.maxSize || !TextField.isValidText(this.constraints, next)) {
            throw new IllegalArgumentException();
        }
        this.text = next;
    }

    public int getChars(char[] data) {
        if (data == null) {
            throw new NullPointerException();
        }
        int len = this.text.length();
        if (data.length < len) {
            throw new ArrayIndexOutOfBoundsException();
        }
        if (len > 0) {
            this.text.getChars(0, len, data, 0);
        }
        return len;
    }

    public void setChars(char[] data, int offset, int length) {
        if (data == null) {
            this.text = "";
            return;
        }
        if (offset < 0 || length < 0 || offset > data.length || length > data.length - offset) {
            throw new ArrayIndexOutOfBoundsException();
        }
        setString(new String(data, offset, length));
    }

    public void insert(String src, int position) {
        if (src == null) {
            throw new NullPointerException();
        }
        int currentLen = this.text.length();
        int pos = position;
        if (pos < 0) {
            pos = 0;
        } else if (pos > currentLen) {
            pos = currentLen;
        }
        int insertLen = src.length();
        if (insertLen > this.maxSize - currentLen) {
            throw new IllegalArgumentException();
        }
        if (insertLen == 0) {
            return;
        }
        StringBuffer buf = new StringBuffer(currentLen + insertLen);
        buf.append(this.text.substring(0, pos));
        buf.append(src);
        buf.append(this.text.substring(pos));
        String next = buf.toString();
        if (!TextField.isValidText(this.constraints, next)) {
            throw new IllegalArgumentException();
        }
        this.text = next;
    }

    public void insert(char[] data, int offset, int length, int position) {
        if (data == null) {
            throw new NullPointerException();
        }
        if (offset < 0 || length < 0 || offset > data.length || length > data.length - offset) {
            throw new ArrayIndexOutOfBoundsException();
        }
        insert(new String(data, offset, length), position);
    }

    public void delete(int offset, int length) {
        int currentLen = this.text.length();
        if (offset < 0 || length < 0 || offset > currentLen || length > currentLen - offset) {
            throw new IndexOutOfBoundsException();
        }
        if (length == 0) {
            return;
        }
        StringBuffer buf = new StringBuffer(currentLen - length);
        buf.append(this.text.substring(0, offset));
        buf.append(this.text.substring(offset + length));
        String next = buf.toString();
        if (!TextField.isValidText(this.constraints, next)) {
            throw new IllegalArgumentException();
        }
        this.text = next;
    }

    public int getMaxSize() {
        return this.maxSize;
    }

    public int setMaxSize(int maxSize) {
        int nextMax = TextField.normalizeCapacity(maxSize);
        if (this.text.length() > nextMax) {
            String truncated = this.text.substring(0, nextMax);
            if (TextField.isValidText(this.constraints, truncated)) {
                this.text = truncated;
            } else {
                this.text = "";
            }
        }
        this.maxSize = nextMax;
        return this.maxSize;
    }

    public int size() {
        return this.text.length();
    }

    public int getCaretPosition() {
        return this.text.length();
    }

    public void setConstraints(int constraints) {
        if (!TextField.isValidConstraints(constraints)) {
            throw new IllegalArgumentException();
        }
        this.constraints = constraints;
        if (!TextField.isValidText(constraints, this.text)) {
            this.text = "";
        }
    }

    public int getConstraints() {
        return this.constraints;
    }

    public void setInitialInputMode(String characterSubset) {}

    public void setTitle(String s) {
        super.setTitle(s);
    }

    public void setTicker(Ticker ticker) {
        super.setTicker(ticker);
    }
}
