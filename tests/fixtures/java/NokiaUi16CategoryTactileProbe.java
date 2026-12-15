// SPDX-License-Identifier: GPL-3.0-only
import com.nokia.mid.ui.CategoryBar;
import com.nokia.mid.ui.ElementListener;
import com.nokia.mid.ui.TactileFeedback;
import javax.microedition.lcdui.Display;
import javax.microedition.lcdui.Graphics;
import javax.microedition.lcdui.Image;
import javax.microedition.midlet.MIDlet;

public final class NokiaUi16CategoryTactileProbe extends MIDlet implements ElementListener {
    public static int paintCount;
    public static int canvasPointerCount;
    public static int lastPointerX;
    public static int lastPointerY;
    public static int canvasKeyCount;
    public static int lastCanvasKey;

    public static int tactileSupported;
    public static int tactileValidationOk;
    public static int directValidationOk;

    public static int propCategoryBarState;
    public static int maxElements;
    public static int bboxX;
    public static int bboxY;
    public static int bboxW;
    public static int bboxH;
    public static int bgBestW;
    public static int bgBestH;
    public static int iconBestW;
    public static int iconBestH;
    public static int barMetricsValidationOk;

    public static int barVisible;
    public static int barSelectedIndex;
    public static int listenerCount;
    public static int lastSelectedIndex;
    public static int lastBarMatched;
    public static int firstBarHiddenBySecond;

    private NokiaUi16CategoryTactileCanvas canvas;
    private TactileFeedback tactile;
    private CategoryBar bar;

    protected void startApp() {
        this.canvas = new NokiaUi16CategoryTactileCanvas(this);
        this.tactile = new TactileFeedback();
        tactileSupported = this.tactile.isTouchFeedbackSupported() ? 1 : 0;
        tactileValidationOk = checkTactileValidation() ? 1 : 0;

        // Register overlapping areas on canvas (below top CategoryBar region).
        this.tactile.registerFeedbackArea(
            this.canvas, 1, 20, 80, 100, 60, TactileFeedback.FEEDBACK_STYLE_BASIC);
        this.tactile.registerFeedbackArea(
            this.canvas, 2, 60, 80, 100, 60, TactileFeedback.FEEDBACK_STYLE_SENSITIVE);
        this.tactile.registerFeedbackArea(
            this.canvas, 3, 170, 80, 50, 60, TactileFeedback.FEEDBACK_STYLE_BASIC);

        String catProp = System.getProperty("com.nokia.mid.ui.categorybar");
        if ("true".equals(catProp)) {
            propCategoryBarState = 1;
        } else if ("false".equals(catProp)) {
            propCategoryBarState = 0;
        } else {
            propCategoryBarState = -1;
        }

        maxElements = CategoryBar.getMaxElements();
        int[] bbox = CategoryBar.getDefaultBoundingBox();
        bboxX = bbox[0];
        bboxY = bbox[1];
        bboxW = bbox[2];
        bboxH = bbox[3];
        bgBestW = CategoryBar.getBestImageWidth(CategoryBar.IMAGE_TYPE_BACKGROUND);
        bgBestH = CategoryBar.getBestImageHeight(CategoryBar.IMAGE_TYPE_BACKGROUND);
        iconBestW = CategoryBar.getBestImageWidth(CategoryBar.IMAGE_TYPE_ICON);
        iconBestH = CategoryBar.getBestImageHeight(CategoryBar.IMAGE_TYPE_ICON);
        barMetricsValidationOk = checkBarMetricsValidation() ? 1 : 0;

        Image[] unsel = new Image[] {
            solidIcon(0x00FF0000),
            solidIcon(0x0000FFFF),
            solidIcon(0x00FF00FF),
        };
        Image[] sel = new Image[] {
            solidIcon(0x00FFFF00),
            solidIcon(0x00FF8800),
            solidIcon(0x0088FF00),
        };
        String[] labels = new String[] { "ONE", "TWO", "THREE" };
        this.bar = new CategoryBar(unsel, sel, labels);
        this.bar.setBackgroundColour(0x00102040);
        this.bar.setHighlightColour(0x002266EE);
        this.bar.setElementListener(this);
        CategoryBar.suppressSizeChanged(true);
        syncBarState();

        Display.getDisplay(this).setCurrent(this.canvas);
    }

    protected void pauseApp() {}

    protected void destroyApp(boolean unconditional) {}

    public void notifyElementSelected(CategoryBar source, int selectedIndex) {
        listenerCount++;
        lastSelectedIndex = selectedIndex;
        lastBarMatched = (source == this.bar) ? 1 : 0;
        syncBarState();
    }

    void onKey(int keyCode) {
        if (keyCode == '1') {
            this.tactile.directFeedback(TactileFeedback.FEEDBACK_STYLE_BASIC);
            this.tactile.directFeedback(TactileFeedback.FEEDBACK_STYLE_SENSITIVE);
            boolean rejected0 = false;
            boolean rejected3 = false;
            try {
                this.tactile.directFeedback(0);
            } catch (IllegalArgumentException expected) {
                rejected0 = true;
            }
            try {
                this.tactile.directFeedback(3);
            } catch (IllegalArgumentException expected) {
                rejected3 = true;
            }
            directValidationOk = (rejected0 && rejected3) ? 1 : 0;
        } else if (keyCode == '2') {
            this.tactile.moveFeedbackAreaToFirstPriority(this.canvas, 2);
        } else if (keyCode == '3') {
            this.tactile.moveFeedbackAreaToFirstPriority(this.canvas, 1);
        } else if (keyCode == '4') {
            this.tactile.unregisterFeedbackArea(this.canvas, 1);
        } else if (keyCode == '5') {
            this.tactile.removeFeedbackForComponent(this.canvas);
        } else if (keyCode == '6') {
            this.bar.setVisibility(true);
            syncBarState();
        } else if (keyCode == '7') {
            this.bar.setVisibility(false);
            syncBarState();
        } else if (keyCode == '8') {
            CategoryBar second = new CategoryBar(null, null, new String[] { "X", "Y" });
            second.setVisibility(true);
            firstBarHiddenBySecond = (!this.bar.getVisibility() && second.getVisibility()) ? 1 : 0;
            second.setVisibility(false);
            this.bar.setVisibility(true);
            syncBarState();
        }
    }

    private void syncBarState() {
        barVisible = this.bar.getVisibility() ? 1 : 0;
        barSelectedIndex = this.bar.getSelectedIndex();
    }

    private boolean checkTactileValidation() {
        boolean ok = true;
        try {
            this.tactile.registerFeedbackArea(null, 1, 0, 0, 10, 10, TactileFeedback.FEEDBACK_STYLE_BASIC);
            ok = false;
        } catch (NullPointerException expected) {}
        try {
            this.tactile.registerFeedbackArea("bad", 1, 0, 0, 10, 10, TactileFeedback.FEEDBACK_STYLE_BASIC);
            ok = false;
        } catch (IllegalArgumentException expected) {}
        try {
            this.tactile.registerFeedbackArea(this.canvas, 1, 0, 0, 0, 10, TactileFeedback.FEEDBACK_STYLE_BASIC);
            ok = false;
        } catch (IllegalArgumentException expected) {}
        try {
            this.tactile.registerFeedbackArea(this.canvas, 1, 0, 0, 10, -1, TactileFeedback.FEEDBACK_STYLE_BASIC);
            ok = false;
        } catch (IllegalArgumentException expected) {}
        try {
            this.tactile.registerFeedbackArea(this.canvas, 1, 0, 0, 10, 10, 99);
            ok = false;
        } catch (IllegalArgumentException expected) {}
        try {
            this.tactile.unregisterFeedbackArea(null, 1);
            ok = false;
        } catch (NullPointerException expected) {}
        try {
            this.tactile.moveFeedbackAreaToFirstPriority(null, 1);
            ok = false;
        } catch (NullPointerException expected) {}
        try {
            this.tactile.removeFeedbackForComponent(null);
            ok = false;
        } catch (NullPointerException expected) {}
        return ok;
    }

    private static boolean checkBarMetricsValidation() {
        boolean wThrew = false;
        boolean hThrew = false;
        try {
            CategoryBar.getBestImageWidth(99);
        } catch (IllegalArgumentException expected) {
            wThrew = true;
        }
        try {
            CategoryBar.getBestImageHeight(99);
        } catch (IllegalArgumentException expected) {
            hThrew = true;
        }
        return wThrew && hThrew;
    }

    private static Image solidIcon(int rgb) {
        Image img = Image.createImage(10, 10);
        Graphics g = img.getGraphics();
        g.setColor(rgb);
        g.fillRect(0, 0, 10, 10);
        return img;
    }
}
