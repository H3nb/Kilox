// SPDX-License-Identifier: GPL-3.0-only
package javax.microedition.lcdui;

/**
 * Package-private choice element storage shared by ChoiceGroup and List.
 */
final class ChoiceData {
    final int kind;
    int fitPolicy;
    int size;
    String[] strings;
    Image[] images;
    Image[] snapshots;
    boolean[] selected;
    Font[] fonts;

    ChoiceData(int kind) {
        this.kind = kind;
        this.fitPolicy = Choice.TEXT_WRAP_DEFAULT;
        this.size = 0;
    }

    ChoiceData(int kind, String[] stringElements, Image[] imageElements) {
        this(kind);
        if (stringElements == null) {
            throw new NullPointerException();
        }
        int len = stringElements.length;
        if (imageElements != null && imageElements.length != len) {
            throw new IllegalArgumentException();
        }
        for (int i = 0; i < len; i++) {
            if (stringElements[i] == null) {
                throw new NullPointerException();
            }
        }
        if (len > 0) {
            String[] s = new String[len];
            Image[] imgs = new Image[len];
            Image[] snaps = new Image[len];
            boolean[] sel = new boolean[len];
            Font[] fnts = new Font[len];
            for (int i = 0; i < len; i++) {
                s[i] = stringElements[i];
                Image img = imageElements != null ? imageElements[i] : null;
                imgs[i] = img;
                snaps[i] = img != null ? LcduiBridge.snapshotImage(img) : null;
            }
            this.strings = s;
            this.images = imgs;
            this.snapshots = snaps;
            this.selected = sel;
            this.fonts = fnts;
            this.size = len;
            ensureSelection();
        }
    }

    private void checkIndex(int elementNum) {
        if (elementNum < 0 || elementNum >= this.size) {
            throw new IndexOutOfBoundsException();
        }
    }

    private void ensureCapacity(int minCapacity) {
        int current = this.strings != null ? this.strings.length : 0;
        if (minCapacity <= current) {
            return;
        }
        int next = current == 0 ? 4 : current * 2;
        if (next < minCapacity) {
            next = minCapacity;
        }
        String[] s = new String[next];
        Image[] imgs = new Image[next];
        Image[] snaps = new Image[next];
        boolean[] sel = new boolean[next];
        Font[] fnts = new Font[next];
        if (this.size > 0) {
            System.arraycopy(this.strings, 0, s, 0, this.size);
            System.arraycopy(this.images, 0, imgs, 0, this.size);
            System.arraycopy(this.snapshots, 0, snaps, 0, this.size);
            System.arraycopy(this.selected, 0, sel, 0, this.size);
            System.arraycopy(this.fonts, 0, fnts, 0, this.size);
        }
        this.strings = s;
        this.images = imgs;
        this.snapshots = snaps;
        this.selected = sel;
        this.fonts = fnts;
    }

    private void ensureSelection() {
        if (this.kind == Choice.MULTIPLE || this.size == 0) {
            return;
        }
        for (int i = 0; i < this.size; i++) {
            if (this.selected[i]) {
                return;
            }
        }
        this.selected[0] = true;
    }

    int size() {
        return this.size;
    }

    String getString(int elementNum) {
        checkIndex(elementNum);
        return this.strings[elementNum];
    }

    Image getImage(int elementNum) {
        checkIndex(elementNum);
        return this.images[elementNum];
    }

    int append(String stringPart, Image imagePart) {
        if (stringPart == null) {
            throw new NullPointerException();
        }
        Image snap = imagePart != null ? LcduiBridge.snapshotImage(imagePart) : null;
        int index = this.size;
        ensureCapacity(index + 1);
        this.strings[index] = stringPart;
        this.images[index] = imagePart;
        this.snapshots[index] = snap;
        this.selected[index] = false;
        this.fonts[index] = null;
        this.size = index + 1;
        ensureSelection();
        return index;
    }

    void insert(int elementNum, String stringPart, Image imagePart) {
        if (elementNum < 0 || elementNum > this.size) {
            throw new IndexOutOfBoundsException();
        }
        if (stringPart == null) {
            throw new NullPointerException();
        }
        Image snap = imagePart != null ? LcduiBridge.snapshotImage(imagePart) : null;
        ensureCapacity(this.size + 1);
        int tail = this.size - elementNum;
        if (tail > 0) {
            System.arraycopy(this.strings, elementNum, this.strings, elementNum + 1, tail);
            System.arraycopy(this.images, elementNum, this.images, elementNum + 1, tail);
            System.arraycopy(this.snapshots, elementNum, this.snapshots, elementNum + 1, tail);
            System.arraycopy(this.selected, elementNum, this.selected, elementNum + 1, tail);
            System.arraycopy(this.fonts, elementNum, this.fonts, elementNum + 1, tail);
        }
        this.strings[elementNum] = stringPart;
        this.images[elementNum] = imagePart;
        this.snapshots[elementNum] = snap;
        this.selected[elementNum] = false;
        this.fonts[elementNum] = null;
        this.size++;
        ensureSelection();
    }

    void set(int elementNum, String stringPart, Image imagePart) {
        checkIndex(elementNum);
        if (stringPart == null) {
            throw new NullPointerException();
        }
        Image snap = imagePart != null ? LcduiBridge.snapshotImage(imagePart) : null;
        this.strings[elementNum] = stringPart;
        this.images[elementNum] = imagePart;
        this.snapshots[elementNum] = snap;
    }

    void delete(int elementNum) {
        checkIndex(elementNum);
        int last = this.size - 1;
        int tail = last - elementNum;
        if (tail > 0) {
            System.arraycopy(this.strings, elementNum + 1, this.strings, elementNum, tail);
            System.arraycopy(this.images, elementNum + 1, this.images, elementNum, tail);
            System.arraycopy(this.snapshots, elementNum + 1, this.snapshots, elementNum, tail);
            System.arraycopy(this.selected, elementNum + 1, this.selected, elementNum, tail);
            System.arraycopy(this.fonts, elementNum + 1, this.fonts, elementNum, tail);
        }
        this.strings[last] = null;
        this.images[last] = null;
        this.snapshots[last] = null;
        this.selected[last] = false;
        this.fonts[last] = null;
        this.size = last;
        ensureSelection();
    }

    void deleteAll() {
        for (int i = 0; i < this.size; i++) {
            this.strings[i] = null;
            this.images[i] = null;
            this.snapshots[i] = null;
            this.selected[i] = false;
            this.fonts[i] = null;
        }
        this.size = 0;
    }

    boolean isSelected(int elementNum) {
        checkIndex(elementNum);
        return this.selected[elementNum];
    }

    int getSelectedIndex() {
        if (this.kind == Choice.MULTIPLE) {
            return -1;
        }
        for (int i = 0; i < this.size; i++) {
            if (this.selected[i]) {
                return i;
            }
        }
        return -1;
    }

    int getSelectedFlags(boolean[] selectedArrayReturn) {
        if (selectedArrayReturn == null) {
            throw new NullPointerException();
        }
        if (selectedArrayReturn.length < this.size) {
            throw new IllegalArgumentException();
        }
        for (int i = 0; i < selectedArrayReturn.length; i++) {
            selectedArrayReturn[i] = false;
        }
        int count = 0;
        for (int i = 0; i < this.size; i++) {
            boolean flag = this.selected[i];
            selectedArrayReturn[i] = flag;
            if (flag) {
                count++;
            }
        }
        return count;
    }

    void setSelectedIndex(int elementNum, boolean flag) {
        checkIndex(elementNum);
        if (this.kind == Choice.MULTIPLE) {
            this.selected[elementNum] = flag;
        } else if (flag) {
            for (int i = 0; i < this.size; i++) {
                this.selected[i] = (i == elementNum);
            }
        }
    }

    void setSelectedFlags(boolean[] selectedArray) {
        if (selectedArray == null) {
            throw new NullPointerException();
        }
        if (selectedArray.length < this.size) {
            throw new IllegalArgumentException();
        }
        if (this.kind == Choice.MULTIPLE) {
            for (int i = 0; i < this.size; i++) {
                this.selected[i] = selectedArray[i];
            }
        } else if (this.size > 0) {
            int chosen = 0;
            for (int i = 0; i < this.size; i++) {
                if (selectedArray[i]) {
                    chosen = i;
                    break;
                }
            }
            setSelectedIndex(chosen, true);
        }
    }

    void setFitPolicy(int fitPolicy) {
        if (fitPolicy != Choice.TEXT_WRAP_DEFAULT
                && fitPolicy != Choice.TEXT_WRAP_ON
                && fitPolicy != Choice.TEXT_WRAP_OFF) {
            throw new IllegalArgumentException();
        }
        this.fitPolicy = fitPolicy;
    }

    int getFitPolicy() {
        return this.fitPolicy;
    }

    void setFont(int elementNum, Font font) {
        checkIndex(elementNum);
        this.fonts[elementNum] = font;
    }

    Font getFont(int elementNum) {
        checkIndex(elementNum);
        return this.fonts[elementNum];
    }
}
