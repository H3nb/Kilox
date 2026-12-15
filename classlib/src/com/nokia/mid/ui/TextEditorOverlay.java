// SPDX-License-Identifier: GPL-3.0-only
package com.nokia.mid.ui;

import javax.microedition.lcdui.Font;
import javax.microedition.lcdui.Graphics;
import javax.microedition.lcdui.TextField;

/**
 * Package-private layout, rendering, and keyboard input handler for
 * {@link TextEditor} overlays.
 */
final class TextEditorOverlay {
    static final int PAD_X = 2;
    static final int PAD_Y = 2;

    private static final int GAME_UP = 1;
    private static final int GAME_LEFT = 2;
    private static final int GAME_RIGHT = 5;
    private static final int GAME_DOWN = 6;

    // Scratch arrays reused across layout queries on the single-threaded UI loop.
    private static int[] lineStarts = new int[16];
    private static int[] lineEnds = new int[16];

    private TextEditorOverlay() {}

    static boolean isPassword(TextEditor editor) {
        return (editor.getConstraints() & TextField.PASSWORD) != 0;
    }

    static int contentMaxWidth(TextEditor editor) {
        int maxW = editor.getWidth() - (PAD_X * 2);
        return maxW < 1 ? 1 : maxW;
    }

    static int countLines(TextEditor editor) {
        String text = editor.getContent();
        return layoutLines(text, editor.getFont(), contentMaxWidth(editor), editor.isMultiline(), isPassword(editor));
    }

    static int caretIndexForXY(TextEditor editor, int x, int y) {
        String text = editor.getContent();
        int len = text.length();
        if (len == 0) {
            return 0;
        }
        Font font = editor.getFont();
        boolean password = isPassword(editor);
        int lineCount = layoutLines(text, font, contentMaxWidth(editor), editor.isMultiline(), password);
        int lineStep = editor.getLineStep();
        int localY = y - PAD_Y + editor.getVisibleContentPosition();
        int targetLine = localY <= 0 ? 0 : (localY / lineStep);
        if (targetLine >= lineCount) {
            targetLine = lineCount - 1;
        }
        return indexForLineX(text, lineStarts[targetLine], lineEnds[targetLine], font, password, x - PAD_X);
    }

    static int computeScrollPosition(TextEditor editor) {
        int contentHeight = editor.getContentHeight();
        int viewHeight = editor.getHeight();
        int scroll = editor.getVisibleContentPosition();
        if (contentHeight <= viewHeight) {
            return 0;
        }
        String text = editor.getContent();
        Font font = editor.getFont();
        boolean password = isPassword(editor);
        int lineCount = layoutLines(text, font, contentMaxWidth(editor), editor.isMultiline(), password);
        int caretLine = findCaretLine(text, lineCount, editor.getCaretPosition());
        int lineStep = editor.getLineStep();
        int caretTop = caretLine * lineStep;
        int caretBottom = caretTop + lineStep;
        int visibleH = viewHeight - (PAD_Y * 2);
        if (visibleH < lineStep) {
            visibleH = viewHeight;
        }
        if (caretTop < scroll) {
            scroll = caretTop;
        } else if (caretBottom > scroll + visibleH) {
            scroll = caretBottom - visibleH;
        }
        int maxScroll = contentHeight - viewHeight;
        if (scroll < 0) {
            scroll = 0;
        } else if (scroll > maxScroll) {
            scroll = maxScroll;
        }
        return scroll;
    }

    static void paint(TextEditor editor, Graphics g) {
        int x = editor.getPositionX();
        int y = editor.getPositionY();
        int w = editor.getWidth();
        int h = editor.getHeight();
        if (w <= 0 || h <= 0) {
            return;
        }
        g.clipRect(x, y, w, h);
        if (g.getClipWidth() <= 0 || g.getClipHeight() <= 0) {
            return;
        }

        int bg = editor.getBackgroundColor();
        if (((bg >>> 24) & 0xFF) != 0) {
            setColorWithAlpha(g, bg);
            g.fillRect(x, y, w, h);
        }

        int fg = editor.getForegroundColor();
        int hlBg = editor.getHighlightBackgroundColor();
        int hlFg = editor.getHighlightForegroundColor();
        if (editor.hasFocus() && w >= 2 && h >= 2) {
            int border = (hlBg & 0x00FFFFFF) != (bg & 0x00FFFFFF) ? hlBg : fg;
            setColorWithAlpha(g, border | 0xFF000000);
            g.drawRect(x, y, w - 1, h - 1);
        }

        Font font = editor.getFont();
        g.setFont(font);
        String text = editor.getContent();
        boolean password = isPassword(editor);
        int lineCount = layoutLines(text, font, contentMaxWidth(editor), editor.isMultiline(), password);
        int lineStep = editor.getLineStep();
        int fontH = font.getHeight();
        int scrollY = editor.getVisibleContentPosition();
        int selStart = editor.getSelectionStartInternal();
        int selEnd = selStart + editor.getSelectionLengthInternal();

        for (int line = 0; line < lineCount; line++) {
            int drawY = y + PAD_Y + (line * lineStep) - scrollY;
            if (drawY + lineStep <= y || drawY >= y + h) {
                continue;
            }
            int start = lineStarts[line];
            int end = lineEnds[line];
            if (selEnd > selStart && selStart < end && selEnd > start) {
                int s0 = selStart > start ? selStart : start;
                int s1 = selEnd < end ? selEnd : end;
                int cursorX = x + PAD_X;
                if (s0 > start) {
                    setColorWithAlpha(g, fg);
                    drawTextSpan(g, text, start, s0, cursorX, drawY, font, password);
                    cursorX += spanWidth(text, start, s0, font, password);
                }
                int hlW = spanWidth(text, s0, s1, font, password);
                if (hlW > 0 && ((hlBg >>> 24) & 0xFF) != 0) {
                    setColorWithAlpha(g, hlBg);
                    g.fillRect(cursorX, drawY, hlW, fontH);
                }
                setColorWithAlpha(g, hlFg);
                drawTextSpan(g, text, s0, s1, cursorX, drawY, font, password);
                cursorX += hlW;
                if (s1 < end) {
                    setColorWithAlpha(g, fg);
                    drawTextSpan(g, text, s1, end, cursorX, drawY, font, password);
                }
            } else if (end > start) {
                setColorWithAlpha(g, fg);
                drawTextSpan(g, text, start, end, x + PAD_X, drawY, font, password);
            }
        }

        if (editor.hasFocus()) {
            int caret = editor.getCaretPosition();
            int caretLine = findCaretLine(text, lineCount, caret);
            int caretX = spanWidth(text, lineStarts[caretLine], caret, font, password);
            int cx = x + PAD_X + caretX;
            if (w >= 3) {
                if (cx < x + 1) {
                    cx = x + 1;
                } else if (cx > x + w - 2) {
                    cx = x + w - 2;
                }
            }
            int cy = y + PAD_Y + (caretLine * lineStep) - scrollY;
            setColorWithAlpha(g, fg | 0xFF000000);
            g.fillRect(cx, cy, 1, fontH > 0 ? fontH : 1);
        }
    }

    static boolean handleKey(TextEditor editor, int keyCode, int gameAction) {
        if (!editor.isEditable()) {
            return false;
        }
        // Backspace / Clear / Delete.
        if (keyCode == -8 || keyCode == 8 || keyCode == 127) {
            editor.handleBackspaceFromKey();
            return true;
        }
        // Enter / Newline when multiline.
        if (keyCode == '\n' || keyCode == '\r') {
            if (!editor.isMultiline()) {
                return false;
            }
            editor.handleInsertFromKey("\n");
            return true;
        }
        // Printable ASCII characters take precedence over numeric-keypad game actions ('2','4','6','8').
        if (keyCode >= 32 && keyCode <= 126) {
            editor.handleInsertFromKey(String.valueOf((char) keyCode));
            return true;
        }
        // Navigation keys (arrow keycodes or profile-mapped non-printable game actions).
        if (keyCode == -3 || gameAction == GAME_LEFT) {
            int caret = editor.getCaretPosition();
            if (caret > 0) {
                editor.setCaret(caret - 1);
            } else {
                editor.notifyListenerInternal(TextEditorListener.ACTION_TRAVERSE_PREVIOUS);
            }
            return true;
        }
        if (keyCode == -4 || gameAction == GAME_RIGHT) {
            int caret = editor.getCaretPosition();
            if (caret < editor.size()) {
                editor.setCaret(caret + 1);
            } else {
                editor.notifyListenerInternal(TextEditorListener.ACTION_TRAVERSE_NEXT);
            }
            return true;
        }
        if (keyCode == -1 || gameAction == GAME_UP) {
            moveCaretVertical(editor, -1);
            return true;
        }
        if (keyCode == -2 || gameAction == GAME_DOWN) {
            moveCaretVertical(editor, 1);
            return true;
        }
        return false;
    }

    private static void moveCaretVertical(TextEditor editor, int delta) {
        String text = editor.getContent();
        Font font = editor.getFont();
        boolean password = isPassword(editor);
        int lineCount = layoutLines(text, font, contentMaxWidth(editor), editor.isMultiline(), password);
        int caret = editor.getCaretPosition();
        int currentLine = findCaretLine(text, lineCount, caret);
        int nextLine = currentLine + delta;
        if (nextLine < 0) {
            editor.notifyListenerInternal(TextEditorListener.ACTION_TRAVERSE_OUT_SCROLL_UP);
            return;
        }
        if (nextLine >= lineCount) {
            editor.notifyListenerInternal(TextEditorListener.ACTION_TRAVERSE_OUT_SCROLL_DOWN);
            return;
        }
        int caretX = spanWidth(text, lineStarts[currentLine], caret, font, password);
        int nextCaret = indexForLineX(text, lineStarts[nextLine], lineEnds[nextLine], font, password, caretX);
        editor.setCaret(nextCaret);
    }

    private static int layoutLines(String text, Font font, int maxWidth, boolean multiline, boolean password) {
        int len = text.length();
        int count = 0;
        if (!multiline) {
            ensureLineCapacity(1);
            lineStarts[0] = 0;
            lineEnds[0] = len;
            return 1;
        }
        int start = 0;
        int lineWidth = 0;
        for (int i = 0; i < len; i++) {
            char c = text.charAt(i);
            if (c == '\n') {
                ensureLineCapacity(count + 1);
                lineStarts[count] = start;
                lineEnds[count] = i;
                count++;
                start = i + 1;
                lineWidth = 0;
            } else {
                int cw = font.charWidth(password ? '*' : c);
                if (maxWidth > 0 && lineWidth > 0 && lineWidth + cw > maxWidth) {
                    ensureLineCapacity(count + 1);
                    lineStarts[count] = start;
                    lineEnds[count] = i;
                    count++;
                    start = i;
                    lineWidth = cw;
                } else {
                    lineWidth += cw;
                }
            }
        }
        ensureLineCapacity(count + 1);
        lineStarts[count] = start;
        lineEnds[count] = len;
        return count + 1;
    }

    private static void ensureLineCapacity(int needed) {
        if (lineStarts.length >= needed) {
            return;
        }
        int cap = lineStarts.length;
        while (cap < needed) {
            cap *= 2;
        }
        int[] nextStarts = new int[cap];
        int[] nextEnds = new int[cap];
        for (int i = 0; i < lineStarts.length; i++) {
            nextStarts[i] = lineStarts[i];
            nextEnds[i] = lineEnds[i];
        }
        lineStarts = nextStarts;
        lineEnds = nextEnds;
    }

    private static int findCaretLine(String text, int lineCount, int caret) {
        int len = text.length();
        for (int line = 0; line < lineCount; line++) {
            int start = lineStarts[line];
            int end = lineEnds[line];
            boolean isLast = (line == lineCount - 1);
            boolean hardBreak = (end < len && text.charAt(end) == '\n');
            if (isLast || hardBreak) {
                if (caret >= start && caret <= end) {
                    return line;
                }
            } else if (caret >= start && caret < end) {
                return line;
            }
        }
        return lineCount - 1;
    }

    private static int indexForLineX(String text, int start, int end, Font font, boolean password, int targetX) {
        int best = start;
        int bestDist = targetX < 0 ? -targetX : targetX;
        int curX = 0;
        for (int i = start; i < end; i++) {
            char c = text.charAt(i);
            int cw = (c == '\n') ? 0 : font.charWidth(password ? '*' : c);
            curX += cw;
            int dist = targetX - curX;
            if (dist < 0) {
                dist = -dist;
            }
            if (dist <= bestDist) {
                bestDist = dist;
                best = i + 1;
            }
        }
        return best;
    }

    private static int spanWidth(String text, int start, int end, Font font, boolean password) {
        int w = 0;
        for (int i = start; i < end; i++) {
            char c = text.charAt(i);
            if (c != '\n') {
                w += font.charWidth(password ? '*' : c);
            }
        }
        return w;
    }

    private static void drawTextSpan(
        Graphics g,
        String text,
        int start,
        int end,
        int x,
        int y,
        Font font,
        boolean password
    ) {
        if (end <= start) {
            return;
        }
        if (!password) {
            g.drawSubstring(text, start, end - start, x, y, Graphics.TOP | Graphics.LEFT);
            return;
        }
        int starW = font.charWidth('*');
        int curX = x;
        for (int i = start; i < end; i++) {
            if (text.charAt(i) != '\n') {
                g.drawChar('*', curX, y, Graphics.TOP | Graphics.LEFT);
                curX += starW;
            }
        }
    }

    private static void setColorWithAlpha(Graphics g, int argb) {
        if (((argb >>> 24) & 0xFF) == 0xFF) {
            g.setColor(argb & 0x00FFFFFF);
        } else {
            DirectGraphicsImpl.setGraphicsARGBColor(g, argb);
        }
    }
}
