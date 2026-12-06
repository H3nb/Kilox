// SPDX-License-Identifier: GPL-3.0-only
import com.nokia.mid.sound.Sound;
import com.nokia.mid.sound.SoundListener;
import com.nokia.mid.ui.CategoryBar;
import com.nokia.mid.ui.Clipboard;
import com.nokia.mid.ui.DeviceControl;
import com.nokia.mid.ui.DirectGraphics;
import com.nokia.mid.ui.DirectUtils;
import com.nokia.mid.ui.SoftNotification;
import com.nokia.mid.ui.SoftNotificationException;
import com.nokia.mid.ui.TextEditor;
import com.nokia.mid.ui.TextEditorListener;
import com.nokia.mid.ui.gestures.GestureEvent;
import com.nokia.mid.ui.gestures.GestureInteractiveZone;
import com.nokia.mid.ui.gestures.GestureListener;
import com.nokia.mid.ui.gestures.GestureRegistrationManager;
import com.nokia.mid.ui.multipointtouch.MultipointTouch;
import com.nokia.mid.ui.multipointtouch.MultipointTouchListener;
import javax.microedition.lcdui.Canvas;
import javax.microedition.lcdui.Display;
import javax.microedition.lcdui.Font;
import javax.microedition.lcdui.Graphics;
import javax.microedition.lcdui.Image;
import javax.microedition.lcdui.TextField;
import javax.microedition.midlet.MIDlet;

public final class NokiaUi20Probe extends MIDlet
        implements SoundListener, TextEditorListener, MultipointTouchListener, GestureListener {
    // Minimal 1x1 red PNG (RGB 255, 0, 0).
    private static final byte[] ONE_BY_ONE_RED_PNG = new byte[] {
        (byte) 0x89, 0x50, 0x4E, 0x47, 0x0D, 0x0A, 0x1A, 0x0A,
        0x00, 0x00, 0x00, 0x0D, 0x49, 0x48, 0x44, 0x52,
        0x00, 0x00, 0x00, 0x01, 0x00, 0x00, 0x00, 0x01,
        0x08, 0x02, 0x00, 0x00, 0x00, (byte) 0x90, 0x77, 0x53, (byte) 0xDE,
        0x00, 0x00, 0x00, 0x0C, 0x49, 0x44, 0x41, 0x54,
        0x08, (byte) 0xD7, 0x63, (byte) 0xF8, (byte) 0xCF, (byte) 0xC0, 0x00, 0x00,
        0x03, 0x01, 0x01, 0x00, 0x18, (byte) 0xDD, (byte) 0x8D, (byte) 0xB0,
        0x00, 0x00, 0x00, 0x00, 0x49, 0x45, 0x4E, 0x44,
        (byte) 0xAE, 0x42, 0x60, (byte) 0x82
    };

    public static int directGraphicsOk;
    public static int directFontOk;
    public static int soundOk;
    public static int deviceFeedbackOk;
    public static int clipboardOk;
    public static int textEditorOk;
    public static int osStubsOk;
    public static int capabilityMaxPointers;
    public static int capabilityGesturesSupported;
    public static int gestureRegisteredOk;

    // Live touch/gesture observation fields updated on UI events.
    public static int canvasPointerEvents;
    public static int multipointEvents;
    public static int lastP0State;
    public static int lastP0X;
    public static int lastP0Y;
    public static int lastP1State;
    public static int lastP1X;
    public static int lastP1Y;

    public static int tapCount;
    public static int longPressCount;
    public static int dragCount;
    public static int dropCount;
    public static int flickCount;
    public static int flickSpeed;
    public static int pinchCount;
    public static int pinchStartDist;
    public static int pinchCurrentDist;
    public static int pinchDeltaDist;
    public static int pinchCenterX;
    public static int pinchCenterY;
    public static int startRecogCount;
    public static int endRecogCount;
    public static int inactivityBeforeReset;
    public static int inactivityAfterReset;

    private int soundEventMask;
    private int soundEventCount;
    private int editorActionMask;
    private int editorActionCount;
    private NokiaUi20Canvas canvas;

    protected void startApp() {
        this.canvas = new NokiaUi20Canvas();
        Display.getDisplay(this).setCurrent(this.canvas);

        directGraphicsOk = testDirectGraphics() ? 42 : 0;
        directFontOk = testDirectUtilsFonts() ? 42 : 0;
        soundOk = testSound() ? 42 : 0;
        deviceFeedbackOk = testDeviceControl() ? 42 : 0;
        clipboardOk = testClipboard() ? 42 : 0;
        textEditorOk = testTextEditor(this.canvas) ? 42 : 0;
        osStubsOk = testOsStubs() ? 42 : 0;

        capabilityMaxPointers = MultipointTouch.getMaxPointers();
        int allRequired = GestureInteractiveZone.GESTURE_TAP
            | GestureInteractiveZone.GESTURE_LONG_PRESS
            | GestureInteractiveZone.GESTURE_DRAG
            | GestureInteractiveZone.GESTURE_DROP
            | GestureInteractiveZone.GESTURE_FLICK
            | GestureInteractiveZone.GESTURE_PINCH;
        capabilityGesturesSupported = GestureInteractiveZone.isSupported(allRequired) ? 1 : 0;

        MultipointTouch.getInstance().addMultipointTouchListener(this);
        GestureRegistrationManager.setListener(this.canvas, this);
        GestureInteractiveZone zone = new GestureInteractiveZone(GestureInteractiveZone.GESTURE_ALL, 500);
        zone.setRectangle(0, 0, 200, 200);
        gestureRegisteredOk = GestureRegistrationManager.register(this.canvas, zone) ? 1 : 0;
    }

    protected void pauseApp() {}

    protected void destroyApp(boolean unconditional) {}

    private boolean testDirectGraphics() {
        // 1. DirectUtils.createImage(byte[], int, int) must return a mutable Image.
        Image decoded = DirectUtils.createImage(ONE_BY_ONE_RED_PNG, 0, ONE_BY_ONE_RED_PNG.length);
        if (!decoded.isMutable() || decoded.getWidth() != 1 || decoded.getHeight() != 1) {
            return false;
        }
        int[] single = new int[1];
        decoded.getRGB(single, 0, 1, 0, 0, 1, 1);
        if (single[0] != 0xFFFF0000) {
            return false;
        }

        // 2. Short formats (4444 ARGB, 565 RGB, 1555 ARGB) with ROTATE_90 | FLIP_HORIZONTAL.
        Image img = DirectUtils.createImage(4, 4, 0xFF000000);
        DirectGraphics dg = DirectUtils.getDirectGraphics(img.getGraphics());

        short[] s4444 = new short[] { (short) 0xFF00, (short) 0xF0F0, (short) 0xF00F, (short) 0x8FFF };
        dg.drawPixels(s4444, true, 0, 2, 0, 0, 2, 2, DirectGraphics.ROTATE_90 | DirectGraphics.FLIP_HORIZONTAL, DirectGraphics.TYPE_USHORT_4444_ARGB);
        short[] read4444 = new short[4];
        dg.getPixels(read4444, 0, 2, 0, 0, 2, 2, DirectGraphics.TYPE_USHORT_4444_ARGB);
        // Original 2x2: [R, G; B, half-W]. CCW 90 -> [G, half-W; R, B]. Flip H -> [half-W, G; B, R].
        if ((read4444[1] & 0xFFFF) != 0xF0F0 || (read4444[2] & 0xFFFF) != 0xF00F || (read4444[3] & 0xFFFF) != 0xFF00) {
            return false;
        }

        short[] s565 = new short[] { (short) 0xF800, (short) 0x07E0 };
        dg.drawPixels(s565, false, 0, 2, 2, 0, 2, 1, 0, DirectGraphics.TYPE_USHORT_565_RGB);
        short[] read565 = new short[2];
        dg.getPixels(read565, 0, 2, 2, 0, 2, 1, DirectGraphics.TYPE_USHORT_565_RGB);
        if ((read565[0] & 0xFFFF) != 0xF800 || (read565[1] & 0xFFFF) != 0x07E0) {
            return false;
        }

        short[] s1555 = new short[] { (short) 0x001F, (short) 0xFC00 };
        dg.drawPixels(s1555, true, 0, 2, 2, 1, 2, 1, 0, DirectGraphics.TYPE_USHORT_1555_ARGB);
        short[] read1555 = new short[2];
        dg.getPixels(read1555, 0, 2, 2, 1, 2, 1, DirectGraphics.TYPE_USHORT_1555_ARGB);
        // Pixel 0 had alpha=0 (preserved black 0xFF000000 -> 0x8000); pixel 1 is opaque red -> 0xFC00.
        if ((read1555[0] & 0xFFFF) != 0x8000 || (read1555[1] & 0xFFFF) != 0xFC00) {
            return false;
        }

        // 3. TYPE_BYTE_1_GRAY drawPixels + getPixels with transparencyMask and atomic bounds check.
        Image mono = DirectUtils.createImage(8, 2, 0x00000000);
        DirectGraphics mdg = DirectUtils.getDirectGraphics(mono.getGraphics());
        byte[] monoPixels = new byte[] { (byte) 0xAA, (byte) 0x55 };
        byte[] monoMask = new byte[] { (byte) 0xF0, (byte) 0x0F };
        mdg.drawPixels(monoPixels, monoMask, 0, 8, 0, 0, 8, 2, 0, DirectGraphics.TYPE_BYTE_1_GRAY);
        byte[] outMono = new byte[2];
        byte[] outMask = new byte[2];
        mdg.getPixels(outMono, outMask, 0, 8, 0, 0, 8, 2, DirectGraphics.TYPE_BYTE_1_GRAY);
        // Mask bits must round-trip exactly (0xF0, 0x0F); opaque bits of pixel row 0 (0xA0) and row 1 (0x05) match.
        if ((outMask[0] & 0xFF) != 0xF0 || (outMask[1] & 0xFF) != 0x0F) {
            return false;
        }
        if ((outMono[0] & 0xF0) != 0xA0 || (outMono[1] & 0x0F) != 0x05) {
            return false;
        }

        // Atomic bounds check: out-of-bounds getPixels(byte[]) must throw and leave array unchanged.
        byte[] sentinel = new byte[] { 0x5A };
        boolean threwAioobe = false;
        try {
            mdg.getPixels(sentinel, null, 0, 8, 0, 0, 8, 2, DirectGraphics.TYPE_BYTE_1_GRAY);
        } catch (ArrayIndexOutOfBoundsException expected) {
            threwAioobe = true;
        }
        if (!threwAioobe || sentinel[0] != 0x5A) {
            return false;
        }

        // 4. TYPE_BYTE_332_RGB round-trip.
        Image rgb332 = DirectUtils.createImage(2, 1, 0xFF000000);
        DirectGraphics rdg = DirectUtils.getDirectGraphics(rgb332.getGraphics());
        byte[] src332 = new byte[] { (byte) 0xE0, (byte) 0x1F };
        rdg.drawPixels(src332, null, 0, 2, 0, 0, 2, 1, 0, DirectGraphics.TYPE_BYTE_332_RGB);
        byte[] dst332 = new byte[2];
        rdg.getPixels(dst332, null, 0, 2, 0, 0, 2, 1, DirectGraphics.TYPE_BYTE_332_RGB);
        return (dst332[0] & 0xFF) == 0xE0 && (dst332[1] & 0xFF) == 0x1F;
    }

    private boolean testDirectUtilsFonts() {
        Font legacy = DirectUtils.getFont(0);
        if (legacy == null) {
            return false;
        }
        Font small = DirectUtils.getFont(Font.FACE_PROPORTIONAL, DirectUtils.STYLE_LIGHT | Font.STYLE_ITALIC, 11);
        Font medium = DirectUtils.getFont(Font.FACE_SYSTEM, Font.STYLE_PLAIN, 16);
        Font large = DirectUtils.getFont(Font.FACE_MONOSPACE, Font.STYLE_BOLD, 24);
        if (small.getSize() != Font.SIZE_SMALL || !small.isItalic()) {
            return false;
        }
        if (medium.getSize() != Font.SIZE_MEDIUM || !medium.isPlain()) {
            return false;
        }
        if (large.getSize() != Font.SIZE_LARGE || !large.isBold() || large.getFace() != Font.FACE_MONOSPACE) {
            return false;
        }
        boolean rejectedNeg = false;
        try {
            DirectUtils.getFont(Font.FACE_SYSTEM, Font.STYLE_PLAIN, -1);
        } catch (IllegalArgumentException expected) {
            rejectedNeg = true;
        }
        boolean rejectedStyle = false;
        try {
            DirectUtils.getFont(Font.FACE_SYSTEM, 0x80, 12);
        } catch (IllegalArgumentException expected) {
            rejectedStyle = true;
        }
        return rejectedNeg && rejectedStyle;
    }

    private boolean testSound() {
        Sound s = new Sound(440, 200L);
        s.setSoundListener(this);
        if (s.getState() != Sound.SOUND_STOPPED) {
            return false;
        }
        // resume() before play() must remain SOUND_STOPPED.
        s.resume();
        if (s.getState() != Sound.SOUND_STOPPED) {
            return false;
        }
        s.setGain(-5);
        if (s.getGain() != 0) {
            return false;
        }
        s.setGain(1);
        if (s.getGain() != 1) {
            return false;
        }
        s.setGain(999);
        if (s.getGain() != 255) {
            return false;
        }
        s.play(1);
        if (s.getState() != Sound.SOUND_PLAYING) {
            return false;
        }
        // Restarting an active Sound must fire SOUND_STOPPED then SOUND_PLAYING.
        int beforeRestart = this.soundEventCount;
        s.play(1);
        if (this.soundEventCount < beforeRestart + 2 || s.getState() != Sound.SOUND_PLAYING) {
            return false;
        }
        s.stop();
        if (s.getState() != Sound.SOUND_STOPPED) {
            return false;
        }
        s.resume();
        if (s.getState() != Sound.SOUND_PLAYING) {
            return false;
        }
        // release() while playing must emit SOUND_STOPPED then SOUND_UNINITIALIZED.
        int beforeRelease = this.soundEventCount;
        s.release();
        if (s.getState() != Sound.SOUND_UNINITIALIZED || this.soundEventCount < beforeRelease + 2) {
            return false;
        }
        boolean badCountThrew = false;
        try {
            Sound.getConcurrentSoundCount(99);
        } catch (IllegalArgumentException expected) {
            badCountThrew = true;
        }
        // Failing init() must transition to SOUND_UNINITIALIZED.
        s.init(440, 100L);
        boolean badInitThrew = false;
        try {
            s.init(-1, 100L);
        } catch (IllegalArgumentException expected) {
            badInitThrew = true;
        }
        return badCountThrew && badInitThrew && s.getState() == Sound.SOUND_UNINITIALIZED && this.soundEventMask != 0;
    }

    private boolean testDeviceControl() {
        DeviceControl.setLights(0, 80);
        DeviceControl.flashLights(250L);
        DeviceControl.startVibra(60, 120L);
        DeviceControl.stopVibra();
        inactivityBeforeReset = DeviceControl.getUserInactivityTime();
        DeviceControl.resetUserInactivityTime();
        inactivityAfterReset = DeviceControl.getUserInactivityTime();
        return inactivityAfterReset == 0;
    }

    private boolean testClipboard() {
        Clipboard.copyToClipboard("Kilox Nokia 2.0");
        Clipboard.copyToClipboard(null);
        return true;
    }

    private boolean testTextEditor(Canvas parentCanvas) {
        TextEditor editor = TextEditor.createTextEditor("Hi", 10, TextField.ANY, 120, 40);
        editor.setParent(parentCanvas);
        if (editor.getParent() != parentCanvas || editor.getWidth() != 120 || editor.getHeight() != 40) {
            return false;
        }
        editor.setTextEditorListener(this);
        editor.setPosition(10, 20);
        editor.setVisible(true);
        editor.setFocus(true);
        if (!editor.isVisible() || !editor.hasFocus()) {
            return false;
        }
        editor.insert(" there", 2);
        if (!"Hi there".equals(editor.getContent()) || editor.getCaretPosition() != 8) {
            return false;
        }
        editor.setSelection(3, 5);
        if (!"there".equals(editor.getSelection())) {
            return false;
        }
        editor.delete(2, 6);
        if (!"Hi".equals(editor.getContent()) || editor.size() != 2) {
            return false;
        }
        editor.setConstraints(TextField.NUMERIC);
        // Non-numeric "Hi" must be cleared when switching to NUMERIC.
        if (!"".equals(editor.getContent())) {
            return false;
        }
        editor.setContent("12345");
        boolean rejectedAlpha = false;
        try {
            editor.insert("a", 5);
        } catch (IllegalArgumentException expected) {
            rejectedAlpha = true;
        }
        editor.setMaxSize(3);
        if (!"123".equals(editor.getContent()) || editor.getMaxSize() != 3) {
            return false;
        }
        TextEditor byRows = TextEditor.createTextEditor(8, TextField.ANY, 80, 2);
        if (byRows.getHeight() < 16) {
            return false;
        }
        editor.setParent(null);
        int expectedActions = TextEditorListener.ACTION_CONTENT_CHANGE
            | TextEditorListener.ACTION_CARET_MOVE
            | TextEditorListener.ACTION_PAINT_REQUEST;
        return rejectedAlpha
            && (this.editorActionMask & expectedActions) == expectedActions
            && this.editorActionCount >= 4;
    }

    private boolean testOsStubs() {
        SoftNotification sn = SoftNotification.newInstance();
        boolean postThrew = false;
        try {
            sn.post();
        } catch (SoftNotificationException expected) {
            postThrew = true;
        }
        CategoryBar bar = new CategoryBar(null, null, null);
        bar.setVisibility(true);
        return postThrew && !bar.getVisibility() && CategoryBar.getMaxElements() == 0;
    }

    public void soundStateChanged(Sound sound, int event) {
        this.soundEventMask |= (1 << event);
        this.soundEventCount++;
    }

    public void inputAction(TextEditor textEditor, int actions) {
        this.editorActionMask |= actions;
        this.editorActionCount++;
    }

    public void pointersChanged(int[] pointerIds) {
        multipointEvents++;
        lastP0State = MultipointTouch.getState(0);
        lastP0X = MultipointTouch.getX(0);
        lastP0Y = MultipointTouch.getY(0);
        lastP1State = MultipointTouch.getState(1);
        lastP1X = MultipointTouch.getX(1);
        lastP1Y = MultipointTouch.getY(1);
    }

    public void gestureAction(Object container, GestureInteractiveZone zone, GestureEvent event) {
        int type = event.getType();
        if (type == GestureInteractiveZone.GESTURE_RECOGNITION_START) {
            startRecogCount++;
        } else if (type == GestureInteractiveZone.GESTURE_RECOGNITION_END) {
            endRecogCount++;
        } else if (type == GestureInteractiveZone.GESTURE_TAP) {
            tapCount++;
        } else if (type == GestureInteractiveZone.GESTURE_LONG_PRESS) {
            longPressCount++;
        } else if (type == GestureInteractiveZone.GESTURE_DRAG) {
            dragCount++;
        } else if (type == GestureInteractiveZone.GESTURE_DROP) {
            dropCount++;
        } else if (type == GestureInteractiveZone.GESTURE_FLICK) {
            flickCount++;
            flickSpeed = event.getFlickSpeed();
        } else if (type == GestureInteractiveZone.GESTURE_PINCH) {
            pinchCount++;
            pinchStartDist = event.getPinchDistanceStarting();
            pinchCurrentDist = event.getPinchDistanceCurrent();
            pinchDeltaDist = event.getPinchDistanceChange();
            pinchCenterX = event.getPinchCenterX();
            pinchCenterY = event.getPinchCenterY();
        }
    }
}
