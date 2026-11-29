// SPDX-License-Identifier: GPL-3.0-only
import java.io.ByteArrayInputStream;
import java.io.IOException;
import java.io.InputStream;
import java.io.InputStreamReader;
import java.io.UnsupportedEncodingException;
import javax.microedition.io.HttpConnection;
import javax.microedition.lcdui.Canvas;
import javax.microedition.lcdui.Command;
import javax.microedition.lcdui.CommandListener;
import javax.microedition.lcdui.Display;
import javax.microedition.lcdui.Displayable;
import javax.microedition.lcdui.Form;
import javax.microedition.lcdui.Gauge;
import javax.microedition.lcdui.Graphics;
import javax.microedition.lcdui.Image;
import javax.microedition.lcdui.ImageItem;
import javax.microedition.lcdui.Item;
import javax.microedition.lcdui.ItemCommandListener;
import javax.microedition.lcdui.TextBox;
import javax.microedition.lcdui.TextField;
import javax.microedition.lcdui.Ticker;
import javax.microedition.midlet.MIDlet;

/** End-to-end clean-room proof for LCDUI Screen/Item, charset I/O, and CLDC runtime APIs. */
public class ClasslibLcduiIoMidlet extends MIDlet {
    public int checksPassed;
    public int workerRan;
    public int itemCommandCalls;
    public int boxCommandCalls;
    private Image copiedImage;
    TextBox activeBox;

    public ClasslibLcduiIoMidlet() {
        this.checksPassed = 0;
        this.workerRan = 0;
        this.itemCommandCalls = 0;
        this.boxCommandCalls = 0;
    }

    protected void startApp() {
        Display display = Display.getDisplay(this);
        this.checksPassed = -1;
        if (!verifyInputStreamReadWithHttpInBundle()) {
            return;
        }
        this.checksPassed = -2;
        if (!verifyStringBufferInsertAndSystemExit()) {
            return;
        }
        this.checksPassed = -3;
        if (!verifyNamedThreads()) {
            return;
        }
        this.checksPassed = -4;
        if (!verifyInputStreamReader()) {
            return;
        }
        this.checksPassed = -5;
        if (!verifyImageCopyColorAndFormItems()) {
            return;
        }
        this.checksPassed = -6;
        if (!verifyTextBox()) {
            return;
        }
        this.checksPassed = -7;
        CompatCanvas canvas = new CompatCanvas(this, display, this.copiedImage);
        String keyName = canvas.getKeyName(-1);
        if (!"UP".equals(keyName) || !"5".equals(canvas.getKeyName('5'))) {
            return;
        }
        canvas.setTitle("Canvas");
        if (!"Canvas".equals(canvas.getTitle())) {
            return;
        }
        display.setCurrent(canvas);
        this.checksPassed = 1;
    }

    private boolean verifyInputStreamReadWithHttpInBundle() {
        HttpConnection unused = null;
        if (unused != null) {
            try {
                unused.close();
            } catch (IOException e) {
                return false;
            }
        }
        byte[] raw = new byte[] { 10, 20, 30 };
        InputStream stream = new ByteArrayInputStream(raw);
        byte[] out = new byte[4];
        try {
            int first = stream.read(out);
            int eof = stream.read(out);
            stream.close();
            return first == 3 && eof == -1 && out[0] == 10 && out[1] == 20 && out[2] == 30;
        } catch (IOException e) {
            return false;
        }
    }

    private boolean verifyStringBufferInsertAndSystemExit() {
        StringBuffer sb = new StringBuffer("ac");
        sb.insert(1, 42);
        if (!"a42c".equals(sb.toString())) {
            return false;
        }
        boolean caughtSecurity = false;
        try {
            System.exit(1);
        } catch (SecurityException e) {
            caughtSecurity = true;
        }
        return caughtSecurity;
    }

    private boolean verifyNamedThreads() {
        Thread plain = new Thread("idle-thread");
        plain.start();
        try {
            plain.join();
        } catch (InterruptedException e) {
            return false;
        }
        Thread worker = new Thread(new WorkerTask(this), "worker-thread");
        worker.start();
        try {
            worker.join();
        } catch (InterruptedException e) {
            return false;
        }
        return this.workerRan == 1;
    }

    private boolean verifyInputStreamReader() {
        byte[] utf8 = new byte[] {
            (byte) 0xE2, (byte) 0x82, (byte) 0xAC,
            (byte) 'K',
            (byte) 0xF0, (byte) 0x9F, (byte) 0x98, (byte) 0x80
        };
        try {
            InputStreamReader reader = new InputStreamReader(new ByteArrayInputStream(utf8), "UTF-8");
            int c1 = reader.read();
            int c2 = reader.read();
            int hi = reader.read();
            boolean pendingReady = reader.ready();
            int lo = reader.read();
            int eof = reader.read();
            reader.close();
            if (c1 != 0x20AC
                    || c2 != 'K'
                    || hi != 0xD83D
                    || !pendingReady
                    || lo != 0xDE00
                    || eof != -1) {
                return false;
            }
        } catch (IOException e) {
            return false;
        }

        boolean caughtUnsupported = false;
        try {
            new InputStreamReader(new ByteArrayInputStream(utf8), "NO-SUCH-ENC");
        } catch (UnsupportedEncodingException e) {
            caughtUnsupported = true;
        }
        return caughtUnsupported;
    }

    private boolean verifyImageCopyColorAndFormItems() {
        this.checksPassed = -51;
        Image mutable = Image.createImage(4, 4);
        if (!mutable.isMutable()) {
            return false;
        }
        Graphics g = mutable.getGraphics();
        int displayGreen = g.getDisplayColor(0x00FF00);
        g.setColor(displayGreen);
        g.fillRect(0, 0, 4, 4);

        this.checksPassed = -52;
        Image copy = Image.createImage(mutable);
        if (copy.isMutable() || copy.getWidth() != 4 || copy.getHeight() != 4) {
            return false;
        }
        this.copiedImage = copy;

        this.checksPassed = -53;
        Gauge gauge = new Gauge("HP", true, 100, 45);
        if (gauge.getValue() != 45 || !gauge.isInteractive()) {
            return false;
        }
        gauge.setValue(150);
        if (gauge.getValue() != 100) {
            return false;
        }
        gauge.setMaxValue(80);
        if (gauge.getValue() != 80 || gauge.getMaxValue() != 80) {
            return false;
        }
        Gauge busy = new Gauge("Busy", false, Gauge.INDEFINITE, Gauge.CONTINUOUS_RUNNING);
        if (busy.getValue() != Gauge.CONTINUOUS_RUNNING) {
            return false;
        }

        this.checksPassed = -54;
        Command ok = new Command("OK", Command.OK, 1);
        Command cancel = new Command("Cancel", Command.CANCEL, 2);
        ItemCommandListener itemListener = new TestItemCommandListener(this);
        gauge.addCommand(ok);
        gauge.setDefaultCommand(ok);
        gauge.setItemCommandListener(itemListener);
        gauge.removeCommand(ok);
        gauge.setDefaultCommand(null);
        gauge.setItemCommandListener(null);

        this.checksPassed = -55;
        ImageItem imageItem = new ImageItem("Pic", copy, ImageItem.LAYOUT_CENTER, "alt", Item.BUTTON);
        if (imageItem.getImage() != copy
                || !"alt".equals(imageItem.getAltText())
                || imageItem.getAppearanceMode() != Item.BUTTON) {
            return false;
        }

        this.checksPassed = -56;
        Form form = new Form("Status");
        form.append(gauge);
        form.append(imageItem);
        if (form.size() != 2 || form.get(0) != gauge || form.get(1) != imageItem) {
            return false;
        }
        this.checksPassed = -57;
        if (!"Status".equals(form.getTitle())) {
            return false;
        }
        this.checksPassed = -58;
        Ticker ticker = new Ticker("Alert!");
        form.setTicker(ticker);
        if (form.getTicker() != ticker) {
            return false;
        }
        form.addCommand(cancel);
        form.removeCommand(cancel);
        return true;
    }

    private boolean verifyTextBox() {
        TextBox box = new TextBox("Edit", "12", 10, TextField.NUMERIC);
        if (!"Edit".equals(box.getTitle()) || !"12".equals(box.getString()) || box.size() != 2) {
            return false;
        }
        box.insert("3", 1);
        if (!"132".equals(box.getString())) {
            return false;
        }
        box.delete(0, 1);
        if (!"32".equals(box.getString())) {
            return false;
        }
        char[] out = new char[2];
        if (box.getChars(out) != 2 || out[0] != '3' || out[1] != '2') {
            return false;
        }
        box.setChars(new char[] { '-', '7', '9' }, 0, 3);
        if (!"-79".equals(box.getString())) {
            return false;
        }
        box.setMaxSize(2);
        if (box.getMaxSize() != 2 || !"-7".equals(box.getString())) {
            return false;
        }
        box.setConstraints(TextField.ANY);
        box.setString("hi");
        box.setConstraints(TextField.NUMERIC);
        if (box.size() != 0) {
            return false;
        }
        Ticker ticker = new Ticker("BoxTicker");
        box.setTicker(ticker);
        if (box.getTicker() != ticker) {
            return false;
        }
        Command done = new Command("Done", Command.OK, 1);
        Command save = new Command("Save", Command.OK, 2);
        box.addCommand(done);
        box.addCommand(save);
        box.setCommandListener(new TestCommandListener(this));
        box.removeCommand(done);
        box.setString("99");
        this.activeBox = box;
        return true;
    }

    protected void pauseApp() {}

    protected void destroyApp(boolean unconditional) {}

    static final class WorkerTask implements Runnable {
        private final ClasslibLcduiIoMidlet owner;

        WorkerTask(ClasslibLcduiIoMidlet owner) {
            this.owner = owner;
        }

        public void run() {
            this.owner.workerRan = 1;
        }
    }

    static final class TestItemCommandListener implements ItemCommandListener {
        private final ClasslibLcduiIoMidlet owner;

        TestItemCommandListener(ClasslibLcduiIoMidlet owner) {
            this.owner = owner;
        }

        public void commandAction(Command c, Item item) {
            this.owner.itemCommandCalls++;
        }
    }

    static final class TestCommandListener implements CommandListener {
        private final ClasslibLcduiIoMidlet owner;

        TestCommandListener(ClasslibLcduiIoMidlet owner) {
            this.owner = owner;
        }

        public void commandAction(Command c, Displayable d) {
            this.owner.boxCommandCalls++;
        }
    }

    static final class CompatCanvas extends Canvas {
        private final ClasslibLcduiIoMidlet owner;
        private final Display display;
        private final Image image;

        CompatCanvas(ClasslibLcduiIoMidlet owner, Display display, Image image) {
            this.owner = owner;
            this.display = display;
            this.image = image;
        }

        protected void paint(Graphics g) {
            g.drawImage(this.image, 0, 0, Graphics.TOP | Graphics.LEFT);
        }

        protected void keyPressed(int keyCode) {
            this.display.setCurrent(this.owner.activeBox);
        }
    }
}
