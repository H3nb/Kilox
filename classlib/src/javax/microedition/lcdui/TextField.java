// SPDX-License-Identifier: GPL-3.0-only
package javax.microedition.lcdui;

/**
 * Clean-room MIDP 2.0 (JSR-118) TextField item.
 */
public class TextField extends Item {
    public static final int ANY = 0;
    public static final int EMAILADDR = 1;
    public static final int NUMERIC = 2;
    public static final int PHONENUMBER = 3;
    public static final int URL = 4;
    public static final int DECIMAL = 5;
    public static final int CONSTRAINT_MASK = 0x0000FFFF;
    public static final int PASSWORD = 0x00010000;
    public static final int UNEDITABLE = 0x00020000;
    public static final int SENSITIVE = 0x00040000;
    public static final int NON_PREDICTIVE = 0x00080000;
    public static final int INITIAL_CAPS_WORD = 0x00100000;
    public static final int INITIAL_CAPS_SENTENCE = 0x00200000;

    static final int MAX_CAPACITY = 4096;
    private static final int MODIFIER_MASK =
            PASSWORD
                    | UNEDITABLE
                    | SENSITIVE
                    | NON_PREDICTIVE
                    | INITIAL_CAPS_WORD
                    | INITIAL_CAPS_SENTENCE;

    String text;
    int maxSize;
    int constraints;

    public TextField(String label, String text, int maxSize, int constraints) {
        int capacity = normalizeCapacity(maxSize);
        if (!isValidConstraints(constraints)) {
            throw new IllegalArgumentException();
        }
        String initial = text != null ? text : "";
        if (initial.length() > maxSize || !isValidText(constraints, initial)) {
            throw new IllegalArgumentException();
        }
        if (initial.length() > capacity) {
            String prefix = initial.substring(0, capacity);
            initial = isValidText(constraints, prefix) ? prefix : "";
        }
        this.text = initial;
        this.maxSize = capacity;
        this.constraints = constraints;
        super.setLabel(label);
    }

    public String getString() {
        return this.text;
    }

    public void setString(String text) {
        String next = text != null ? text : "";
        if (next.length() > this.maxSize || !isValidText(this.constraints, next)) {
            throw new IllegalArgumentException();
        }
        this.text = next;
        LcduiBridge.notifyItemDirty(this);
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
            LcduiBridge.notifyItemDirty(this);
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
        LcduiBridge.notifyItemDirty(this);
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
            throw new StringIndexOutOfBoundsException();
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
        LcduiBridge.notifyItemDirty(this);
    }

    public int getMaxSize() {
        return this.maxSize;
    }

    public int setMaxSize(int maxSize) {
        int nextMax = normalizeCapacity(maxSize);
        if (this.text.length() > nextMax) {
            String prefix = this.text.substring(0, nextMax);
            if (!isValidText(this.constraints, prefix)) {
                throw new IllegalArgumentException();
            }
            this.text = prefix;
            LcduiBridge.notifyItemDirty(this);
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
        if (!isValidText(constraints, this.text)) {
            this.text = "";
        }
        this.constraints = constraints;
        LcduiBridge.notifyItemDirty(this);
    }

    public int getConstraints() {
        return this.constraints;
    }

    public void setInitialInputMode(String characterSubset) {}

    public void setPreferredSize(int width, int height) {
        super.setPreferredSize(width, height);
    }

    static int normalizeCapacity(int requested) {
        if (requested <= 0) {
            throw new IllegalArgumentException();
        }
        return requested > MAX_CAPACITY ? MAX_CAPACITY : requested;
    }

    static boolean isValidConstraints(int constraints) {
        if (constraints < 0 || (constraints & ~(CONSTRAINT_MASK | MODIFIER_MASK)) != 0) {
            return false;
        }
        int base = constraints & CONSTRAINT_MASK;
        return base >= ANY && base <= DECIMAL;
    }

    static boolean isValidText(int constraints, String value) {
        int base = constraints & CONSTRAINT_MASK;
        if (base == NUMERIC) {
            return isValidNumeric(value);
        }
        if (base == DECIMAL) {
            return isValidDecimal(value);
        }
        return base >= ANY && base <= DECIMAL;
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
