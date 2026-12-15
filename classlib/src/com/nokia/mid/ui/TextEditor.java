// SPDX-License-Identifier: GPL-3.0-only
package com.nokia.mid.ui;

import javax.microedition.lcdui.Font;
import javax.microedition.lcdui.TextField;

/**
 * Clean-room Nokia UI 1.4+ TextEditor for in-canvas and CustomItem text entry.
 */
public class TextEditor extends CanvasItem {
    private static final int CONSTRAINT_MASK = 0xFFFF;
    private static final int ALLOWED_MODIFIERS =
        TextField.PASSWORD
        | TextField.UNEDITABLE
        | TextField.SENSITIVE
        | TextField.NON_PREDICTIVE
        | TextField.INITIAL_CAPS_WORD
        | TextField.INITIAL_CAPS_SENTENCE;

    private final StringBuffer buffer;
    private int maxSize;
    private int constraints;
    private boolean multiline;
    private boolean focused;
    private int caret;
    private int selectionStart;
    private int selectionLength;
    private Font font;
    private int foregroundColor;
    private int backgroundColor;
    private int highlightForegroundColor;
    private int highlightBackgroundColor;
    private int lineMarginHeight;
    private int visibleContentPosition;
    private String initialInputMode;
    private boolean touchEnabled;
    private int disabledTouchInputModes;
    private int preferredTouchMode;
    private boolean indicatorVisible;
    private int indicatorX;
    private int indicatorY;
    private boolean defaultIndicators;
    private TextEditorListener listener;

    private TextEditor(String text, int maxSize, int constraints, int width, int height) {
        super();
        if (maxSize <= 0 || width < 1 || height < 1) {
            throw new IllegalArgumentException();
        }
        validateConstraints(constraints);
        String initial = text == null ? "" : text;
        if (initial.length() > maxSize) {
            throw new IllegalArgumentException();
        }
        if (!matchesConstraints(initial, constraints)) {
            throw new IllegalArgumentException();
        }
        this.buffer = new StringBuffer(initial);
        this.maxSize = maxSize;
        this.constraints = constraints;
        this.multiline = true;
        this.focused = false;
        this.caret = initial.length();
        this.selectionStart = 0;
        this.selectionLength = 0;
        this.font = Font.getDefaultFont();
        this.foregroundColor = 0xFF000000;
        this.backgroundColor = 0xFFFFFFFF;
        this.highlightForegroundColor = 0xFFFFFFFF;
        this.highlightBackgroundColor = 0xFF0066CC;
        this.lineMarginHeight = 2;
        this.visibleContentPosition = 0;
        this.initialInputMode = null;
        this.touchEnabled = true;
        this.disabledTouchInputModes = 0;
        this.preferredTouchMode = 0;
        this.indicatorVisible = true;
        this.defaultIndicators = true;
        super.setSize(width, height);
    }

    public static TextEditor createTextEditor(
        String text,
        int maxSize,
        int constraints,
        int width,
        int height
    ) {
        return new TextEditor(text, maxSize, constraints, width, height);
    }

    public static TextEditor createTextEditor(int maxSize, int constraints, int width, int rows) {
        if (rows <= 0) {
            throw new IllegalArgumentException();
        }
        Font defaultFont = Font.getDefaultFont();
        int rowHeight = defaultFont.getHeight() + 2;
        int height = rowHeight * rows;
        return new TextEditor("", maxSize, constraints, width, height < 1 ? 1 : height);
    }

    public void setParent(Object parent) {
        if (parent == null) {
            this.focused = false;
        }
        super.setParent(parent);
        if (parent != null && this.focused) {
            CanvasItemRegistry.setFocused(this, true);
        }
    }

    public void setPosition(int x, int y) {
        super.setPosition(x, y);
        notifyListener(TextEditorListener.ACTION_PAINT_REQUEST);
    }

    public void setSize(int width, int height) {
        super.setSize(width, height);
        updateScrollMetrics();
        notifyListener(TextEditorListener.ACTION_PAINT_REQUEST);
    }

    public void setVisible(boolean visible) {
        boolean changed = isVisible() != visible;
        super.setVisible(visible);
        if (changed) {
            notifyListener(TextEditorListener.ACTION_PAINT_REQUEST);
        }
    }

    public void setZPosition(int z) {
        super.setZPosition(z);
    }

    public int getZPosition() {
        return super.getZPosition();
    }

    public void setFocus(boolean focused) {
        boolean changed = this.focused != focused;
        this.focused = focused;
        CanvasItemRegistry.setFocused(this, focused);
        if (changed) {
            notifyListener(TextEditorListener.ACTION_PAINT_REQUEST);
            CanvasItemRegistry.onItemChanged(this);
        }
    }

    void clearFocusFromRegistry() {
        if (this.focused) {
            this.focused = false;
            notifyListener(TextEditorListener.ACTION_PAINT_REQUEST);
            CanvasItemRegistry.onItemChanged(this);
        }
    }

    public boolean hasFocus() {
        return this.focused;
    }

    public void setContent(String content) {
        String next = content == null ? "" : content;
        if (next.length() > this.maxSize || !matchesConstraints(next, this.constraints)) {
            throw new IllegalArgumentException();
        }
        this.buffer.setLength(0);
        this.buffer.append(next);
        this.caret = next.length();
        this.selectionStart = 0;
        this.selectionLength = 0;
        updateScrollMetrics();
        notifyListener(
            TextEditorListener.ACTION_CONTENT_CHANGE
            | TextEditorListener.ACTION_CARET_MOVE
            | TextEditorListener.ACTION_PAINT_REQUEST
        );
        CanvasItemRegistry.onItemChanged(this);
    }

    public String getContent() {
        return this.buffer.toString();
    }

    public int size() {
        return this.buffer.length();
    }

    public void insert(String text, int position) {
        if (text == null) {
            throw new NullPointerException();
        }
        int clamped = position < 0 ? 0 : (position > this.buffer.length() ? this.buffer.length() : position);
        if (this.buffer.length() + text.length() > this.maxSize) {
            throw new IllegalArgumentException();
        }
        String current = this.buffer.toString();
        StringBuffer candidate = new StringBuffer(current.length() + text.length());
        candidate.append(current.substring(0, clamped));
        candidate.append(text);
        candidate.append(current.substring(clamped));
        if (!matchesConstraints(candidate.toString(), this.constraints)) {
            throw new IllegalArgumentException();
        }
        this.buffer.insert(clamped, text);
        this.caret = clamped + text.length();
        this.selectionStart = 0;
        this.selectionLength = 0;
        updateScrollMetrics();
        notifyListener(
            TextEditorListener.ACTION_CONTENT_CHANGE
            | TextEditorListener.ACTION_CARET_MOVE
            | TextEditorListener.ACTION_PAINT_REQUEST
        );
        CanvasItemRegistry.onItemChanged(this);
    }

    public void delete(int offset, int length) {
        if (offset < 0 || length < 0 || offset > this.buffer.length() || offset + length > this.buffer.length()) {
            throw new StringIndexOutOfBoundsException();
        }
        if (length == 0) {
            return;
        }
        String current = this.buffer.toString();
        StringBuffer candidate = new StringBuffer(current.length() - length);
        candidate.append(current.substring(0, offset));
        candidate.append(current.substring(offset + length));
        if (!matchesConstraints(candidate.toString(), this.constraints)) {
            throw new IllegalArgumentException();
        }
        this.buffer.delete(offset, offset + length);
        if (this.caret > offset + length) {
            this.caret -= length;
        } else if (this.caret > offset) {
            this.caret = offset;
        }
        this.selectionStart = 0;
        this.selectionLength = 0;
        updateScrollMetrics();
        notifyListener(
            TextEditorListener.ACTION_CONTENT_CHANGE
            | TextEditorListener.ACTION_CARET_MOVE
            | TextEditorListener.ACTION_PAINT_REQUEST
        );
        CanvasItemRegistry.onItemChanged(this);
    }

    public int setMaxSize(int maxSize) {
        if (maxSize <= 0) {
            throw new IllegalArgumentException();
        }
        this.maxSize = maxSize;
        if (this.buffer.length() > maxSize) {
            this.buffer.setLength(maxSize);
            if (this.caret > maxSize) {
                this.caret = maxSize;
            }
            if (this.selectionStart + this.selectionLength > maxSize) {
                this.selectionStart = 0;
                this.selectionLength = 0;
            }
            updateScrollMetrics();
            notifyListener(
                TextEditorListener.ACTION_CONTENT_CHANGE
                | TextEditorListener.ACTION_CARET_MOVE
                | TextEditorListener.ACTION_PAINT_REQUEST
            );
            CanvasItemRegistry.onItemChanged(this);
        }
        return this.maxSize;
    }

    public int getMaxSize() {
        return this.maxSize;
    }

    public void setConstraints(int constraints) {
        validateConstraints(constraints);
        this.constraints = constraints;
        if (!matchesConstraints(this.buffer.toString(), constraints)) {
            this.buffer.setLength(0);
            this.caret = 0;
            this.selectionStart = 0;
            this.selectionLength = 0;
            notifyListener(
                TextEditorListener.ACTION_CONTENT_CHANGE
                | TextEditorListener.ACTION_CARET_MOVE
                | TextEditorListener.ACTION_OPTIONS_CHANGE
                | TextEditorListener.ACTION_PAINT_REQUEST
            );
        } else {
            notifyListener(TextEditorListener.ACTION_OPTIONS_CHANGE);
        }
        CanvasItemRegistry.onItemChanged(this);
    }

    public int getConstraints() {
        return this.constraints;
    }

    public void setCaret(int index) {
        if (index < 0 || index > this.buffer.length()) {
            throw new StringIndexOutOfBoundsException();
        }
        int previous = this.caret;
        boolean hadSelection = this.selectionLength != 0;
        this.caret = index;
        this.selectionStart = 0;
        this.selectionLength = 0;
        updateScrollMetrics();
        if (previous != index || hadSelection) {
            notifyListener(TextEditorListener.ACTION_CARET_MOVE | TextEditorListener.ACTION_PAINT_REQUEST);
            CanvasItemRegistry.onItemChanged(this);
        }
    }

    public void setCaretXY(int x, int y) {
        setCaret(TextEditorOverlay.caretIndexForXY(this, x, y));
    }

    public int getCaretPosition() {
        return this.caret;
    }

    public void setSelection(int index, int length) {
        if (index < 0 || length < 0 || index > this.buffer.length() || index + length > this.buffer.length()) {
            throw new StringIndexOutOfBoundsException();
        }
        this.selectionStart = index;
        this.selectionLength = length;
        this.caret = index + length;
        updateScrollMetrics();
        notifyListener(TextEditorListener.ACTION_CARET_MOVE | TextEditorListener.ACTION_PAINT_REQUEST);
        CanvasItemRegistry.onItemChanged(this);
    }

    public String getSelection() {
        if (this.selectionLength == 0) {
            return null;
        }
        return this.buffer.toString().substring(this.selectionStart, this.selectionStart + this.selectionLength);
    }

    public void setMultiline(boolean aMultiline) {
        this.multiline = aMultiline;
        updateScrollMetrics();
        notifyListener(TextEditorListener.ACTION_PAINT_REQUEST);
        CanvasItemRegistry.onItemChanged(this);
    }

    public boolean isMultiline() {
        return this.multiline;
    }

    public void setFont(Font font) {
        this.font = font == null ? Font.getDefaultFont() : font;
        updateScrollMetrics();
        notifyListener(TextEditorListener.ACTION_PAINT_REQUEST);
        CanvasItemRegistry.onItemChanged(this);
    }

    public Font getFont() {
        return this.font;
    }

    public void setForegroundColor(int color) {
        this.foregroundColor = color;
        notifyListener(TextEditorListener.ACTION_PAINT_REQUEST);
        CanvasItemRegistry.onItemChanged(this);
    }

    public int getForegroundColor() {
        return this.foregroundColor;
    }

    public void setBackgroundColor(int color) {
        this.backgroundColor = color;
        notifyListener(TextEditorListener.ACTION_PAINT_REQUEST);
        CanvasItemRegistry.onItemChanged(this);
    }

    public int getBackgroundColor() {
        return this.backgroundColor;
    }

    public void setHighlightForegroundColor(int color) {
        this.highlightForegroundColor = color;
        CanvasItemRegistry.onItemChanged(this);
    }

    public int getHighlightForegroundColor() {
        return this.highlightForegroundColor;
    }

    public void setHighlightBackgroundColor(int color) {
        this.highlightBackgroundColor = color;
        CanvasItemRegistry.onItemChanged(this);
    }

    public int getHighlightBackgroundColor() {
        return this.highlightBackgroundColor;
    }

    public int getLineMarginHeight() {
        return this.lineMarginHeight;
    }

    public int getContentHeight() {
        return countLines() * getLineStep();
    }

    public int getVisibleContentPosition() {
        return this.visibleContentPosition;
    }

    public void setInitialInputMode(String characterSubset) {
        this.initialInputMode = characterSubset;
    }

    public String getInitialInputMode() {
        return this.initialInputMode;
    }

    public void setTouchEnabled(boolean enabled) {
        this.touchEnabled = enabled;
    }

    public boolean isTouchEnabled() {
        return this.touchEnabled;
    }

    public void setDisabledTouchInputModes(int touchInputModes) {
        this.disabledTouchInputModes = touchInputModes;
    }

    public int getDisabledTouchInputModes() {
        return this.disabledTouchInputModes;
    }

    public void setPreferredTouchMode(int touchInputModes) {
        this.preferredTouchMode = touchInputModes;
    }

    public int getPreferredTouchMode() {
        return this.preferredTouchMode;
    }

    public void setDefaultIndicators() {
        this.defaultIndicators = true;
        this.indicatorX = 0;
        this.indicatorY = 0;
    }

    public void setIndicatorLocation(int x, int y) {
        this.defaultIndicators = false;
        this.indicatorX = x;
        this.indicatorY = y;
    }

    public void setIndicatorVisibility(boolean visible) {
        this.indicatorVisible = visible;
    }

    public int[] getIndicatorSize() {
        if (!this.indicatorVisible) {
            return new int[] { 0, 0 };
        }
        return new int[] { 24, this.font.getHeight() };
    }

    public void setTextEditorListener(TextEditorListener listener) {
        this.listener = listener;
    }

    public TextEditorListener getTextEditorListener() {
        return this.listener;
    }

    boolean isEditable() {
        return (this.constraints & TextField.UNEDITABLE) == 0;
    }

    int getSelectionStartInternal() {
        return this.selectionStart;
    }

    int getSelectionLengthInternal() {
        return this.selectionLength;
    }

    int getLineStep() {
        int h = this.font.getHeight() + this.lineMarginHeight;
        return h < 1 ? 1 : h;
    }

    void notifyListenerInternal(int actions) {
        notifyListener(actions);
    }

    void handleInsertFromKey(String text) {
        if (!isEditable() || text == null || text.length() == 0) {
            return;
        }
        int replaceStart = this.selectionLength > 0 ? this.selectionStart : this.caret;
        int replaceEnd = this.selectionLength > 0 ? (this.selectionStart + this.selectionLength) : this.caret;
        int nextLen = this.buffer.length() - (replaceEnd - replaceStart) + text.length();
        if (nextLen > this.maxSize) {
            return;
        }
        String current = this.buffer.toString();
        StringBuffer candidate = new StringBuffer(nextLen);
        candidate.append(current.substring(0, replaceStart));
        candidate.append(text);
        candidate.append(current.substring(replaceEnd));
        if (!matchesConstraints(candidate.toString(), this.constraints)) {
            return;
        }
        if (replaceEnd > replaceStart) {
            this.buffer.delete(replaceStart, replaceEnd);
        }
        this.buffer.insert(replaceStart, text);
        this.caret = replaceStart + text.length();
        this.selectionStart = 0;
        this.selectionLength = 0;
        updateScrollMetrics();
        notifyListener(
            TextEditorListener.ACTION_CONTENT_CHANGE
            | TextEditorListener.ACTION_CARET_MOVE
            | TextEditorListener.ACTION_PAINT_REQUEST
        );
        CanvasItemRegistry.onItemChanged(this);
    }

    void handleBackspaceFromKey() {
        if (!isEditable()) {
            return;
        }
        int offset;
        int length;
        if (this.selectionLength > 0) {
            offset = this.selectionStart;
            length = this.selectionLength;
        } else if (this.caret > 0) {
            offset = this.caret - 1;
            length = 1;
        } else {
            return;
        }
        String current = this.buffer.toString();
        StringBuffer candidate = new StringBuffer(current.length() - length);
        candidate.append(current.substring(0, offset));
        candidate.append(current.substring(offset + length));
        if (!matchesConstraints(candidate.toString(), this.constraints)) {
            return;
        }
        this.buffer.delete(offset, offset + length);
        this.caret = offset;
        this.selectionStart = 0;
        this.selectionLength = 0;
        updateScrollMetrics();
        notifyListener(
            TextEditorListener.ACTION_CONTENT_CHANGE
            | TextEditorListener.ACTION_CARET_MOVE
            | TextEditorListener.ACTION_PAINT_REQUEST
        );
        CanvasItemRegistry.onItemChanged(this);
    }

    private int countLines() {
        return TextEditorOverlay.countLines(this);
    }

    private void updateScrollMetrics() {
        this.visibleContentPosition = TextEditorOverlay.computeScrollPosition(this);
    }

    private void notifyListener(int actions) {
        TextEditorListener l = this.listener;
        if (l != null && actions != 0) {
            l.inputAction(this, actions);
        }
    }

    private static void validateConstraints(int constraints) {
        int base = constraints & CONSTRAINT_MASK;
        int modifiers = constraints & ~CONSTRAINT_MASK;
        if (base < TextField.ANY || base > TextField.DECIMAL) {
            throw new IllegalArgumentException();
        }
        if ((modifiers & ~ALLOWED_MODIFIERS) != 0) {
            throw new IllegalArgumentException();
        }
    }

    private static boolean matchesConstraints(String text, int constraints) {
        if (text.length() == 0) {
            return true;
        }
        int base = constraints & CONSTRAINT_MASK;
        if (base == TextField.NUMERIC) {
            for (int i = 0; i < text.length(); i++) {
                char c = text.charAt(i);
                if (i == 0 && c == '-') {
                    continue;
                }
                if (c < '0' || c > '9') {
                    return false;
                }
            }
            return true;
        }
        if (base == TextField.DECIMAL) {
            boolean seenDot = false;
            for (int i = 0; i < text.length(); i++) {
                char c = text.charAt(i);
                if (i == 0 && (c == '-' || c == '+')) {
                    continue;
                }
                if (c == '.') {
                    if (seenDot) {
                        return false;
                    }
                    seenDot = true;
                    continue;
                }
                if (c < '0' || c > '9') {
                    return false;
                }
            }
            return true;
        }
        if (base == TextField.PHONENUMBER) {
            for (int i = 0; i < text.length(); i++) {
                char c = text.charAt(i);
                if ((c >= '0' && c <= '9')
                        || c == '+'
                        || c == '*'
                        || c == '#'
                        || c == '-'
                        || c == ' '
                        || c == '('
                        || c == ')'
                        || c == 'p'
                        || c == 'w'
                        || c == 'P'
                        || c == 'W') {
                    continue;
                }
                return false;
            }
            return true;
        }
        return true;
    }
}
