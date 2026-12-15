// SPDX-License-Identifier: GPL-3.0-only
import com.nokia.mid.ui.DirectUtils;
import javax.microedition.lcdui.Canvas;
import javax.microedition.lcdui.Display;
import javax.microedition.lcdui.Font;
import javax.microedition.lcdui.Graphics;
import javax.microedition.midlet.MIDlet;

public final class NokiaUi16FreeFontProbe extends MIDlet {
    public static int metricsOk;
    public static int validationOk;
    public static int clampOk;
    public static int styleLightOk;
    public static int paintCount;

    // Live metrics re-queried on key press so snapshot restore proves FontSpec persistence.
    public static int liveHeight28;
    public static int liveWidth28;
    public static int liveBaseline28;
    public static int liveLightHeight20;
    public static int liveLightStyle20;

    private NokiaUi16FreeFontCanvas canvas;

    protected void startApp() {
        Font f10 = DirectUtils.getFont(Font.FACE_PROPORTIONAL, Font.STYLE_PLAIN, 10);
        Font f13 = DirectUtils.getFont(Font.FACE_PROPORTIONAL, DirectUtils.STYLE_LIGHT | Font.STYLE_ITALIC | Font.STYLE_UNDERLINED, 13);
        Font f20 = DirectUtils.getFont(Font.FACE_PROPORTIONAL, Font.STYLE_PLAIN, 20);
        Font fLight20 = DirectUtils.getFont(Font.FACE_PROPORTIONAL, DirectUtils.STYLE_LIGHT, 20);
        Font fLightBold18 = DirectUtils.getFont(Font.FACE_PROPORTIONAL, DirectUtils.STYLE_LIGHT | Font.STYLE_BOLD, 18);
        Font f28 = DirectUtils.getFont(Font.FACE_PROPORTIONAL, Font.STYLE_PLAIN, 28);
        Font fZero = DirectUtils.getFont(Font.FACE_SYSTEM, Font.STYLE_PLAIN, 0);
        Font fDefault = Font.getDefaultFont();

        boolean mOk = f10.getHeight() == 10
            && f10.getSize() == Font.SIZE_SMALL
            && f13.getHeight() == 13
            && f13.getSize() == Font.SIZE_SMALL
            && f20.getHeight() == 20
            && f20.getSize() == Font.SIZE_MEDIUM
            && f28.getHeight() == 28
            && f28.getSize() == Font.SIZE_LARGE
            && f28.getBaselinePosition() > f10.getBaselinePosition()
            && f28.getBaselinePosition() < f28.getHeight()
            && fZero.getSize() == Font.SIZE_MEDIUM
            && fZero.getHeight() == fDefault.getHeight()
            && f10.stringWidth("Kilox") < f20.stringWidth("Kilox")
            && f20.stringWidth("Kilox") < f28.stringWidth("Kilox");
        metricsOk = mOk ? 42 : 0;

        boolean sOk = fLight20.getHeight() == 20
            && fLight20.getSize() == Font.SIZE_MEDIUM
            && fLight20.getStyle() == DirectUtils.STYLE_LIGHT
            && !fLight20.isBold()
            && !fLight20.isItalic()
            && !fLight20.isUnderlined()
            && !fLight20.isPlain()
            && fLightBold18.getHeight() == 18
            && fLightBold18.isBold()
            && f13.isItalic()
            && f13.isUnderlined();
        styleLightOk = sOk ? 42 : 0;

        Font fExtremeHigh = DirectUtils.getFont(Font.FACE_MONOSPACE, Font.STYLE_PLAIN, 1000);
        Font fExtremeLow = DirectUtils.getFont(Font.FACE_MONOSPACE, Font.STYLE_PLAIN, 1);
        boolean cOk = fExtremeHigh.getHeight() == 64
            && fExtremeHigh.getSize() == Font.SIZE_LARGE
            && fExtremeHigh.getFace() == Font.FACE_MONOSPACE
            && fExtremeLow.getHeight() == 6
            && fExtremeLow.getSize() == Font.SIZE_SMALL
            && fExtremeLow.stringWidth("AB") < fExtremeHigh.stringWidth("AB");
        clampOk = cOk ? 42 : 0;

        boolean badHeight = false;
        try {
            DirectUtils.getFont(Font.FACE_SYSTEM, Font.STYLE_PLAIN, -5);
        } catch (IllegalArgumentException expected) {
            badHeight = true;
        }
        boolean badFace = false;
        try {
            DirectUtils.getFont(1, Font.STYLE_PLAIN, 16);
        } catch (IllegalArgumentException expected) {
            badFace = true;
        }
        boolean badStyle = false;
        try {
            DirectUtils.getFont(Font.FACE_SYSTEM, 0x80, 16);
        } catch (IllegalArgumentException expected) {
            badStyle = true;
        }
        validationOk = (badHeight && badFace && badStyle) ? 42 : 0;

        this.canvas = new NokiaUi16FreeFontCanvas(f10, f20, fLight20, f28);
        this.canvas.recordLiveMetrics();
        Display.getDisplay(this).setCurrent(this.canvas);
    }

    protected void pauseApp() {}

    protected void destroyApp(boolean unconditional) {}
}

final class NokiaUi16FreeFontCanvas extends Canvas {
    private final Font f10;
    private final Font f20;
    private final Font fLight20;
    private final Font f28;

    NokiaUi16FreeFontCanvas(Font f10, Font f20, Font fLight20, Font f28) {
        this.f10 = f10;
        this.f20 = f20;
        this.fLight20 = fLight20;
        this.f28 = f28;
    }

    void recordLiveMetrics() {
        NokiaUi16FreeFontProbe.liveHeight28 = this.f28.getHeight();
        NokiaUi16FreeFontProbe.liveWidth28 = this.f28.stringWidth("Kilox");
        NokiaUi16FreeFontProbe.liveBaseline28 = this.f28.getBaselinePosition();
        NokiaUi16FreeFontProbe.liveLightHeight20 = this.fLight20.getHeight();
        NokiaUi16FreeFontProbe.liveLightStyle20 = this.fLight20.getStyle();
    }

    protected void paint(Graphics g) {
        g.setColor(0xFFFFFF);
        g.fillRect(0, 0, getWidth(), getHeight());
        g.setColor(0x000000);

        // Band 1: 10px font at y=8..18
        g.setFont(this.f10);
        g.drawString("Kilox", 8, 8, Graphics.TOP | Graphics.LEFT);

        // Band 2: 28px font at y=40..68
        g.setFont(this.f28);
        g.drawString("Kilox", 8, 40, Graphics.TOP | Graphics.LEFT);

        // Band 3: 20px STYLE_LIGHT font at y=90..110
        g.setFont(this.fLight20);
        g.drawString("Kilox", 8, 90, Graphics.TOP | Graphics.LEFT);

        // Band 4: 20px STYLE_PLAIN font at y=130..150
        g.setFont(this.f20);
        g.drawString("Kilox", 8, 130, Graphics.TOP | Graphics.LEFT);

        NokiaUi16FreeFontProbe.paintCount++;
    }

    protected void keyPressed(int keyCode) {
        if (keyCode == 49) {
            recordLiveMetrics();
            repaint();
        }
    }
}
