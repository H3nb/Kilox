// SPDX-License-Identifier: GPL-3.0-only
package javax.microedition.lcdui;

/** Clean-room MIDP 2.0 TextBox implementation. */
public class TextBox extends Screen {
    private static final int MAX_CAPACITY = 4096;
    private static final int MODIFIER_MASK =
        TextField.PASSWORD
            | TextField.UNEDITABLE
            | TextField.SENSITIVE
            | TextField.NON_PREDICTIVE
            | TextField.INITIAL_CAPS_WORD
            | TextField.INITIAL_CAPS_SENTENCE;

    private String text;
    private int maxSize;
    private int constraints;

    public TextBox(String title, String text, int maxSize, int constraints) {
        super();
        int capacity = normalizeCapacity(maxSize);
        if (!isValidConstraints(constraints)) {
            throw new IllegalArgumentException();
        }
        String initial = text;
        if (initial == null) {
            initial = "";
        }
        if (initial.length() > capacity || !isValidText(constraints, initial)) {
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
        if (next.length() > this.maxSize || !isValidText(this.constraints, next)) {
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
        if (!isValidText(this.constraints, next)) {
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
        if (!isValidText(this.constraints, next)) {
            throw new IllegalArgumentException();
        }
        this.text = next;
    }

    public int getMaxSize() {
        return this.maxSize;
    }

    public int setMaxSize(int maxSize) {
        int nextMax = normalizeCapacity(maxSize);
        if (this.text.length() > nextMax) {
            String truncated = this.text.substring(0, nextMax);
            if (isValidText(this.constraints, truncated)) {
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
        if (!isValidConstraints(constraints)) {
            throw new IllegalArgumentException();
        }
        this.constraints = constraints;
        if (!isValidText(constraints, this.text)) {
            this.text = "";
        }
    }

    public int getConstraints() {
        return this.constraints;
    }

    public void setInitialInputMode(String characterSubset) {}

    private static int normalizeCapacity(int requested) {
        if (requested <= 0) {
            throw new IllegalArgumentException();
        }
        return requested > MAX_CAPACITY ? MAX_CAPACITY : requested;
    }

    private static boolean isValidConstraints(int constraints) {
        if (constraints < 0 || (constraints & ~(TextField.CONSTRAINT_MASK | MODIFIER_MASK)) != 0) {
            return false;
        }
        int base = constraints & TextField.CONSTRAINT_MASK;
        return base >= TextField.ANY && base <= TextField.DECIMAL;
    }

    private static boolean isValidText(int constraints, String value) {
        int base = constraints & TextField.CONSTRAINT_MASK;
        if (base == TextField.NUMERIC) {
            return isValidNumeric(value);
        }
        if (base == TextField.DECIMAL) {
            return isValidDecimal(value);
        }
        return base >= TextField.ANY && base <= TextField.DECIMAL;
    }

    private static boolean isValidNumeric(String value) {
        int len = value.length();
        if (len == 0) {
            return true;
        }
        int index = 0;
        boolean negative = false;
        if (value.charAt(0) == '-') {
            negative = true;
            index = 1;
        }
        if (index == len) {
            return false;
        }
        long limit = negative ? 2147483648L : 2147483647L;
        long acc = 0L;
        while (index < len) {
            char ch = value.charAt(index);
            if (ch < '0' || ch > '9') {
                return false;
            }
            acc = acc * 10L + (ch - '0');
            if (acc > limit) {
                return false;
            }
            index++;
        }
        return true;
    }

    private static boolean isValidDecimal(String value) {
        int len = value.length();
        if (len == 0) {
            return true;
        }
        int index = 0;
        if (value.charAt(0) == '-') {
            index = 1;
        }
        if (index == len) {
            return false;
        }
        int wholeDigits = 0;
        while (index < len) {
            char ch = value.charAt(index);
            if (ch < '0' || ch > '9') {
                break;
            }
            wholeDigits++;
            index++;
        }
        if (index < len && value.charAt(index) == '.') {
            index++;
            int fracDigits = 0;
            while (index < len) {
                char ch = value.charAt(index);
                if (ch < '0' || ch > '9') {
                    return false;
                }
                fracDigits++;
                index++;
            }
            return wholeDigits != 0 || fracDigits != 0;
        }
        return index == len && wholeDigits != 0;
    }
}
