// SPDX-License-Identifier: GPL-3.0-only
import com.nokia.mid.ui.KeyboardVisibilityListener;
import com.nokia.mid.ui.TextEditor;
import com.nokia.mid.ui.TextEditorListener;
import com.nokia.mid.ui.VirtualKeyboard;
import javax.microedition.lcdui.Display;
import javax.microedition.lcdui.Font;
import javax.microedition.lcdui.TextField;
import javax.microedition.midlet.MIDlet;

public final class NokiaUi16TextEditorProbe extends MIDlet
        implements TextEditorListener, KeyboardVisibilityListener {
    public static int gettersOk;
    public static int paintCount;
    public static int canvasPointerCount;
    public static int lastCanvasPointerX;
    public static int lastCanvasPointerY;
    public static int canvasKeyCount;
    public static int lastCanvasKey;

    public static int actionCount;
    public static int actionMask;
    public static int traverseUpCount;
    public static int traverseDownCount;

    public static int primaryFocused;
    public static int primaryCaret;
    public static int primaryLen;
    public static int primaryC0;
    public static int primaryC1;
    public static int primaryC2;
    public static int primaryC3;
    public static int primaryC4;
    public static int primaryC5;

    public static int numericLen;
    public static int numericC0;
    public static int numericC1;
    public static int numericFocused;

    public static int readonlyLen;
    public static int readonlyFocused;

    public static int vkbVisible;
    public static int vkbX;
    public static int vkbY;
    public static int vkbW;
    public static int vkbH;
    public static int vkbShowCount;
    public static int vkbHideCount;
    public static int vkbLastShowCat;
    public static int vkbLastHideCat;

    private NokiaUi16TextEditorCanvas canvas;
    private TextEditor primary;
    private TextEditor upperOverlay;
    private TextEditor numericEditor;
    private TextEditor readonlyEditor;
    private int zStage;

    protected void startApp() {
        this.canvas = new NokiaUi16TextEditorCanvas(this);
        VirtualKeyboard.setVisibilityListener(this);
        VirtualKeyboard.hideOpenKeypadCommand(true);
        VirtualKeyboard.suppressSizeChanged(true);

        // Primary editable editor at (10, 10, 120, 48), solid white bg, solid black fg.
        this.primary = TextEditor.createTextEditor("ABCD", 16, TextField.ANY, 120, 48);
        this.primary.setFont(Font.getFont(Font.FACE_MONOSPACE, Font.STYLE_PLAIN, Font.SIZE_MEDIUM));
        this.primary.setBackgroundColor(0xFFFFFFFF);
        this.primary.setForegroundColor(0xFF000000);
        this.primary.setHighlightBackgroundColor(0xFFFFFF00);
        this.primary.setHighlightForegroundColor(0xFFCC0000);
        this.primary.setPosition(10, 10);
        this.primary.setZPosition(2);
        this.primary.setTextEditorListener(this);
        this.primary.setParent(this.canvas);
        this.primary.setVisible(true);

        boolean ok = this.primary.getHighlightBackgroundColor() == 0xFFFFFF00
            && this.primary.getHighlightForegroundColor() == 0xFFCC0000
            && this.primary.getTextEditorListener() == this;
        gettersOk = ok ? 1 : 0;

        // Second overlapping editor for z-order test (initially hidden).
        this.upperOverlay = TextEditor.createTextEditor("", 8, TextField.ANY, 60, 30);
        this.upperOverlay.setBackgroundColor(0xFF0000FF);
        this.upperOverlay.setForegroundColor(0xFFFFFFFF);
        this.upperOverlay.setPosition(40, 15);
        this.upperOverlay.setZPosition(5);
        this.upperOverlay.setParent(this.canvas);
        this.upperOverlay.setVisible(false);

        // Numeric editor at (10, 80, 100, 28).
        this.numericEditor = TextEditor.createTextEditor("1", 6, TextField.NUMERIC, 100, 28);
        this.numericEditor.setBackgroundColor(0xFFEEEEEE);
        this.numericEditor.setForegroundColor(0xFF000000);
        this.numericEditor.setPosition(10, 80);
        this.numericEditor.setZPosition(1);
        this.numericEditor.setTextEditorListener(this);
        this.numericEditor.setParent(this.canvas);
        this.numericEditor.setVisible(true);

        // Uneditable editor at (10, 120, 100, 28).
        this.readonlyEditor = TextEditor.createTextEditor("LOCK", 8, TextField.ANY | TextField.UNEDITABLE, 100, 28);
        this.readonlyEditor.setBackgroundColor(0xFFCCCCCC);
        this.readonlyEditor.setForegroundColor(0xFF000000);
        this.readonlyEditor.setPosition(10, 120);
        this.readonlyEditor.setZPosition(1);
        this.readonlyEditor.setTextEditorListener(this);
        this.readonlyEditor.setParent(this.canvas);
        this.readonlyEditor.setVisible(true);

        Display.getDisplay(this).setCurrent(this.canvas);
        syncStats();
    }

    protected void pauseApp() {}

    protected void destroyApp(boolean unconditional) {}

    public boolean handleControlKey(int keyCode) {
        if (keyCode == -6) {
            // Cycle z-order / visibility overlay test states.
            this.zStage++;
            if (this.zStage == 1) {
                // Show blue upperOverlay (z=5) on top of white primary (z=2).
                this.upperOverlay.setZPosition(5);
                this.upperOverlay.setVisible(true);
            } else if (this.zStage == 2) {
                // Raise primary (z=10) above blue upperOverlay (z=5).
                this.primary.setZPosition(10);
            } else if (this.zStage == 3) {
                // Hide both primary and upperOverlay to reveal underlying green Canvas.
                this.primary.setVisible(false);
                this.upperOverlay.setVisible(false);
            } else if (this.zStage == 4) {
                // Restore primary with translucent blue background over green canvas.
                this.primary.setZPosition(2);
                this.primary.setBackgroundColor(0x800000FF);
                this.primary.setVisible(true);
            } else {
                // Restore solid white background.
                this.primary.setBackgroundColor(0xFFFFFFFF);
                this.primary.setVisible(true);
            }
            return true;
        }
        if (keyCode == -7) {
            // Select middle characters "BC" in primary editor.
            if (this.primary.size() >= 3) {
                this.primary.setSelection(1, 2);
            }
            return true;
        }
        if (keyCode == -9) {
            // Focus numeric editor.
            this.numericEditor.setFocus(true);
            return true;
        }
        if (keyCode == -10) {
            // Focus uneditable editor (VKB must hide).
            this.readonlyEditor.setFocus(true);
            return true;
        }
        if (keyCode == -11) {
            // Explicit sync / unfocus primary.
            this.primary.setFocus(false);
            this.numericEditor.setFocus(false);
            this.readonlyEditor.setFocus(false);
            return true;
        }
        return false;
    }

    public void inputAction(TextEditor textEditor, int actions) {
        actionCount++;
        actionMask |= actions;
        if ((actions & TextEditorListener.ACTION_TRAVERSE_OUT_SCROLL_UP) != 0) {
            traverseUpCount++;
        }
        if ((actions & TextEditorListener.ACTION_TRAVERSE_OUT_SCROLL_DOWN) != 0) {
            traverseDownCount++;
        }
        syncStats();
    }

    public void showNotify(int keyboardCategory) {
        vkbShowCount++;
        vkbLastShowCat = keyboardCategory;
        syncStats();
    }

    public void hideNotify(int keyboardCategory) {
        vkbHideCount++;
        vkbLastHideCat = keyboardCategory;
        syncStats();
    }

    public void syncStats() {
        if (this.primary != null) {
            primaryFocused = this.primary.hasFocus() ? 1 : 0;
            primaryCaret = this.primary.getCaretPosition();
            String s = this.primary.getContent();
            primaryLen = s.length();
            primaryC0 = s.length() > 0 ? s.charAt(0) : 0;
            primaryC1 = s.length() > 1 ? s.charAt(1) : 0;
            primaryC2 = s.length() > 2 ? s.charAt(2) : 0;
            primaryC3 = s.length() > 3 ? s.charAt(3) : 0;
            primaryC4 = s.length() > 4 ? s.charAt(4) : 0;
            primaryC5 = s.length() > 5 ? s.charAt(5) : 0;
        }
        if (this.numericEditor != null) {
            numericFocused = this.numericEditor.hasFocus() ? 1 : 0;
            String n = this.numericEditor.getContent();
            numericLen = n.length();
            numericC0 = n.length() > 0 ? n.charAt(0) : 0;
            numericC1 = n.length() > 1 ? n.charAt(1) : 0;
        }
        if (this.readonlyEditor != null) {
            readonlyFocused = this.readonlyEditor.hasFocus() ? 1 : 0;
            readonlyLen = this.readonlyEditor.size();
        }
        vkbVisible = VirtualKeyboard.isVisible() ? 1 : 0;
        vkbX = VirtualKeyboard.getXPosition();
        vkbY = VirtualKeyboard.getYPosition();
        vkbW = VirtualKeyboard.getWidth();
        vkbH = VirtualKeyboard.getHeight();
    }
}
