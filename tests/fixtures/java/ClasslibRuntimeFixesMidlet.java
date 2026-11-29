// SPDX-License-Identifier: GPL-3.0-only
import java.io.ByteArrayInputStream;
import java.io.ByteArrayOutputStream;
import java.io.IOException;
import java.io.InputStreamReader;
import java.io.OutputStreamWriter;
import java.io.UnsupportedEncodingException;
import java.util.Timer;
import java.util.TimerTask;
import javax.microedition.io.ConnectionNotFoundException;
import javax.microedition.io.Connector;
import javax.microedition.io.SocketConnection;
import javax.microedition.io.file.FileConnection;
import javax.microedition.lcdui.AlertType;
import javax.microedition.lcdui.Canvas;
import javax.microedition.lcdui.Command;
import javax.microedition.lcdui.CustomItem;
import javax.microedition.lcdui.Display;
import javax.microedition.lcdui.Form;
import javax.microedition.lcdui.Graphics;
import javax.microedition.lcdui.Image;
import javax.microedition.lcdui.ImageItem;
import javax.microedition.lcdui.Item;
import javax.microedition.lcdui.Spacer;
import javax.microedition.lcdui.StringItem;
import javax.microedition.lcdui.game.Sprite;
import javax.microedition.media.control.GUIControl;
import javax.microedition.media.control.MIDIControl;
import javax.microedition.media.control.RateControl;
import javax.microedition.media.control.TempoControl;
import javax.microedition.media.control.ToneControl;
import javax.microedition.media.control.VideoControl;
import javax.microedition.midlet.MIDlet;
import javax.microedition.rms.RecordStore;
import javax.wireless.messaging.BinaryMessage;
import javax.wireless.messaging.Message;
import javax.wireless.messaging.MessageConnection;
import javax.wireless.messaging.MessageListener;
import javax.wireless.messaging.TextMessage;

/**
 * Clean-room proof MIDlet verifying:
 * - synchronized blocks inside constructors & synchronized root callbacks/threads
 * - Thread.start(), TimerTask scheduling, and Sprite methods from subclass constructors
 * - Display.callSerially(Runnable) calling canvas.serviceRepaints()
 * - Uncaught guest exception recovery in Canvas.paint(Graphics)
 * - WMA, MMAPI control, SocketConnection, FileConnection, Spacer, CustomItem, Float, Double, OutputStreamWriter
 * - AlertType.playSound, Form.append(Image), Item.setLayout/getLayout, StringItem(3 args),
 *   StringBuffer.insert(int, Object/boolean)/reverse, Connector.openDataInputStream,
 *   Graphics.getGrayScale, Sprite.setImage, RecordStore.openRecordStore(4 args), AIOOBE(int).
 */
public final class ClasslibRuntimeFixesMidlet extends MIDlet {
    public int checksPassed;
    public int ctorSyncRan;
    public int selfStartThreadRan;
    public int timerTaskRan;
    public int serialRepaintRan;
    public int syncPaintCount;

    private Display display;
    private SyncScene canvas;
    private MessageConnection unusedWma;
    private MessageListener unusedWmaListener;
    private Message unusedMsg;
    private TextMessage unusedTextMsg;
    private BinaryMessage unusedBinMsg;
    private VideoControl unusedVideo;
    private TempoControl unusedTempo;
    private RateControl unusedRate;
    private MIDIControl unusedMidi;
    private ToneControl unusedTone;
    private SocketConnection unusedSocket;
    private FileConnection unusedFile;

    public ClasslibRuntimeFixesMidlet() {
        super();
        synchronized (this) {
            ctorSyncRan = 1;
        }
    }

    protected void startApp() {
        display = Display.getDisplay(this);

        // 1. Thread subclass calling start() inside constructor & synchronized run()
        SelfStartingThread worker = new SelfStartingThread(this);
        try {
            worker.join();
        } catch (InterruptedException ignored) {
        }

        // 2. TimerTask subclass scheduling itself inside constructor
        Timer timer = new Timer();
        new SelfSchedulingTask(timer, this);

        // 3. Sprite subclass calling setPosition + setImage inside constructor
        Image spriteImg1 = Image.createImage(16, 8);
        Image spriteImg2 = Image.createImage(8, 8);
        SelfInitSprite sprite = new SelfInitSprite(spriteImg1);
        if (sprite.getRawFrameCount() != 2 || sprite.getX() != 5 || sprite.getY() != 7) {
            return;
        }
        sprite.setFrameSequence(new int[] { 1, 0 });
        sprite.setFrame(1);
        sprite.setImage(spriteImg2, 8, 8);
        if (sprite.getRawFrameCount() != 1 || sprite.getFrame() != 0 || sprite.getFrameSequenceLength() != 1) {
            return;
        }

        // 4. Graphics.getGrayScale()
        Graphics imgG = spriteImg1.getGraphics();
        imgG.setGrayScale(128);
        if (imgG.getGrayScale() != 128) {
            return;
        }
        imgG.setColor(255, 0, 0);
        if (imgG.getGrayScale() != 76) {
            return;
        }

        // 5. AlertType.playSound(Display)
        if (!AlertType.INFO.playSound(display)) {
            return;
        }
        boolean caughtNullDisplay = false;
        try {
            AlertType.ERROR.playSound(null);
        } catch (NullPointerException expected) {
            caughtNullDisplay = true;
        }
        if (!caughtNullDisplay) {
            return;
        }

        // 6. Form.append(Image), Item.setLayout/getLayout, StringItem(3 args), Spacer, CustomItem
        Form form = new Form("Compat");
        int imgIdx = form.append(spriteImg2);
        Item appended = form.get(imgIdx);
        if (!(appended instanceof ImageItem) || ((ImageItem) appended).getImage() != spriteImg2) {
            return;
        }
        StringItem si = new StringItem("L", "T", Item.BUTTON);
        if (si.getAppearanceMode() != Item.BUTTON) {
            return;
        }
        si.setLayout(Item.LAYOUT_CENTER | Item.LAYOUT_NEWLINE_AFTER);
        if (si.getLayout() != (Item.LAYOUT_CENTER | Item.LAYOUT_NEWLINE_AFTER)) {
            return;
        }
        form.append(si);
        Spacer spacer = new Spacer(4, 6);
        spacer.setMinimumSize(8, 12);
        boolean spacerLabelRejected = false;
        try {
            spacer.setLabel("nope");
        } catch (IllegalStateException expected) {
            spacerLabelRejected = true;
        }
        if (!spacerLabelRejected) {
            return;
        }
        form.append(spacer);
        MiniCustomItem custom = new MiniCustomItem("C");
        if (custom.getGameAction(-1) != Canvas.UP) {
            return;
        }
        form.append(custom);

        // 7. StringBuffer.insert(int, Object), insert(int, boolean), reverse()
        StringBuffer sb = new StringBuffer("ad");
        sb.insert(1, (Object) new TaggedObject("bc"));
        if (!sb.toString().equals("abcd")) {
            return;
        }
        sb.reverse();
        if (!sb.toString().equals("dcba")) {
            return;
        }
        sb.insert(0, (Object) null);
        sb.insert(4, true);
        if (!sb.toString().equals("nulltruedcba")) {
            return;
        }

        // 8. Float & Double classlib wrappers
        Float f = Float.valueOf("2.5");
        if (f.floatValue() != 2.5f || f.intValue() != 2 || Float.isNaN(1.0f) || !Float.isNaN(Float.NaN)) {
            return;
        }
        if (!Float.isInfinite(Float.POSITIVE_INFINITY) || !f.equals(new Float(2.5f))) {
            return;
        }
        Double d = Double.valueOf("3.25");
        if (d.doubleValue() != 3.25 || Double.isNaN(1.0) || !Double.isNaN(Double.NaN)) {
            return;
        }
        if (!Double.isInfinite(Double.NEGATIVE_INFINITY) || !d.equals(new Double(3.25))) {
            return;
        }

        // 9. OutputStreamWriter UTF-8 round-trip
        try {
            ByteArrayOutputStream baos = new ByteArrayOutputStream();
            OutputStreamWriter osw = new OutputStreamWriter(baos, "UTF-8");
            osw.write("A\u00E9\u4E2D");
            osw.close();
            InputStreamReader isr = new InputStreamReader(new ByteArrayInputStream(baos.toByteArray()), "UTF-8");
            char[] buf = new char[3];
            int n = isr.read(buf, 0, 3);
            isr.close();
            if (n != 3 || buf[0] != 'A' || buf[1] != '\u00E9' || buf[2] != '\u4E2D') {
                return;
            }
        } catch (IOException e) {
            return;
        }
        boolean caughtBadEnc = false;
        try {
            new OutputStreamWriter(new ByteArrayOutputStream(), "NO-SUCH-ENC");
        } catch (UnsupportedEncodingException expected) {
            caughtBadEnc = true;
        }
        if (!caughtBadEnc) {
            return;
        }

        // 10. Connector.openDataInputStream & WMA/MMAPI constants
        boolean caughtNotFound = false;
        try {
            Connector.openDataInputStream("sms://+12345");
        } catch (ConnectionNotFoundException expected) {
            caughtNotFound = true;
        } catch (IOException unexpected) {
            return;
        }
        if (!caughtNotFound
                || !MessageConnection.TEXT_MESSAGE.equals("text")
                || !MessageConnection.BINARY_MESSAGE.equals("binary")
                || ToneControl.C4 != 60
                || MIDIControl.NOTE_ON != 144
                || GUIControl.USE_GUI_PRIMITIVE != 0
                || VideoControl.USE_DIRECT_VIDEO != 1) {
            return;
        }

        // 11. RecordStore.openRecordStore(4 args)
        try {
            RecordStore rs = RecordStore.openRecordStore("authstore", true, 0, true);
            rs.closeRecordStore();
        } catch (Exception e) {
            return;
        }
        boolean caughtBadAuth = false;
        try {
            RecordStore.openRecordStore("authstore", true, 99, true);
        } catch (IllegalArgumentException expected) {
            caughtBadAuth = true;
        } catch (Exception unexpected) {
            return;
        }
        if (!caughtBadAuth) {
            return;
        }

        // 12. ArrayIndexOutOfBoundsException(int)
        ArrayIndexOutOfBoundsException aioobe = new ArrayIndexOutOfBoundsException(7);
        if (!"7".equals(aioobe.getMessage())) {
            return;
        }

        // 13. Synchronized Canvas.paint + uncaught NPE recovery + callSerially->serviceRepaints
        canvas = new SyncScene(this);
        display.setCurrent(canvas);
        display.callSerially(new SerialRepainter(this, canvas));

        checksPassed = 1;
    }

    protected void pauseApp() {}
    protected void destroyApp(boolean unconditional) {}

    private static final class TaggedObject {
        private final String tag;
        TaggedObject(String tag) { this.tag = tag; }
        public String toString() { return tag; }
    }

    private static final class SelfStartingThread extends Thread {
        private final ClasslibRuntimeFixesMidlet owner;
        SelfStartingThread(ClasslibRuntimeFixesMidlet owner) {
            super();
            this.owner = owner;
            start();
        }
        public synchronized void run() {
            owner.selfStartThreadRan = 1;
        }
    }

    private static final class SelfSchedulingTask extends TimerTask {
        private final ClasslibRuntimeFixesMidlet owner;
        SelfSchedulingTask(Timer timer, ClasslibRuntimeFixesMidlet owner) {
            super();
            this.owner = owner;
            timer.schedule(this, 1L);
        }
        public synchronized void run() {
            owner.timerTaskRan = 1;
        }
    }

    private static final class SelfInitSprite extends Sprite {
        SelfInitSprite(Image img) {
            super(img, 8, 8);
            setPosition(5, 7);
        }
    }

    private static final class MiniCustomItem extends CustomItem {
        MiniCustomItem(String label) { super(label); }
        protected int getMinContentWidth() { return 4; }
        protected int getMinContentHeight() { return 4; }
        protected int getPrefContentWidth(int h) { return 4; }
        protected int getPrefContentHeight(int w) { return 4; }
        protected void paint(Graphics g, int w, int h) {}
    }

    private static final class SerialRepainter implements Runnable {
        private final ClasslibRuntimeFixesMidlet owner;
        private final SyncScene scene;
        SerialRepainter(ClasslibRuntimeFixesMidlet owner, SyncScene scene) {
            this.owner = owner;
            this.scene = scene;
        }
        public void run() {
            scene.repaint();
            scene.serviceRepaints();
            owner.serialRepaintRan = 1;
        }
    }

    private static final class SyncScene extends Canvas {
        private final ClasslibRuntimeFixesMidlet owner;
        private boolean threwOnce;
        SyncScene(ClasslibRuntimeFixesMidlet owner) {
            super();
            this.owner = owner;
            setFullScreenMode(true);
        }
        protected synchronized void paint(Graphics g) {
            owner.syncPaintCount++;
            if (!threwOnce) {
                threwOnce = true;
                String s = null;
                s.length(); // intentional uncaught NPE on first paint
            }
            g.setColor(0x00ff00);
            g.fillRect(0, 0, getWidth(), getHeight());
        }
    }
}
