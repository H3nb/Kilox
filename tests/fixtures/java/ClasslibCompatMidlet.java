// SPDX-License-Identifier: GPL-3.0-only
import com.nokia.mid.ui.DeviceControl;
import java.io.UnsupportedEncodingException;
import java.util.Calendar;
import java.util.Date;
import java.util.Enumeration;
import java.util.Hashtable;
import java.util.TimeZone;
import javax.microedition.lcdui.Canvas;
import javax.microedition.lcdui.Display;
import javax.microedition.lcdui.Graphics;
import javax.microedition.lcdui.Ticker;
import javax.microedition.midlet.MIDlet;
import javax.microedition.rms.RecordStore;

/** End-to-end clean-room proof for extended CLDC/MIDP compatibility APIs. */
public class ClasslibCompatMidlet extends MIDlet {
    public int checksPassed;
    public int serialRan;
    public int workerNotified;
    final Object lock = new Object();

    public ClasslibCompatMidlet() {
        this.checksPassed = 0;
        this.serialRan = 0;
        this.workerNotified = 0;
    }

    protected void startApp() {
        Display display = Display.getDisplay(this);
        if (!verifyDisplay(display)) {
            return;
        }
        if (!verifyExceptionsStringsAndPrint()) {
            return;
        }
        if (!verifyRecordStore()) {
            return;
        }
        if (!verifyHashtableAndCalendarAndTicker()) {
            return;
        }
        if (!verifyThreadsAndWaitNotify()) {
            return;
        }

        DeviceControl.startVibra(50, 100L);
        DeviceControl.stopVibra();
        DeviceControl.flashLights(50L);

        display.setCurrent(new CompatCanvas());
        display.callSerially(new SerialTask(this));
        this.checksPassed = 1;
    }

    private boolean verifyDisplay(Display display) {
        if (display.vibrate(25) || display.flashBacklight(25)) {
            return false;
        }
        boolean caughtNeg = false;
        try {
            display.vibrate(-1);
        } catch (IllegalArgumentException e) {
            caughtNeg = true;
        }
        if (!caughtNeg) {
            return false;
        }
        return display.isColor() && display.numColors() >= 65536 && display.numAlphaLevels() >= 256;
    }

    private boolean verifyExceptionsStringsAndPrint() {
        if (!"rt-msg".equals(new RuntimeException("rt-msg").getMessage())) {
            return false;
        }
        if (!"ex-msg".equals(new Exception("ex-msg").getMessage())) {
            return false;
        }
        if (!"np-msg".equals(new NullPointerException("np-msg").getMessage())) {
            return false;
        }
        if (!"nf-msg".equals(new NumberFormatException("nf-msg").getMessage())) {
            return false;
        }
        try {
            byte[] utf8 = new byte[] { (byte) 'K', (byte) 'i', (byte) 'l', (byte) 'o', (byte) 'x' };
            String s1 = new String(utf8, "UTF-8");
            String s2 = new String(utf8, 1, 3, "UTF-8");
            if (!"Kilox".equals(s1) || !"ilo".equals(s2)) {
                return false;
            }
            byte[] round = s1.getBytes("UTF-8");
            if (round.length != 5 || round[0] != (byte) 'K') {
                return false;
            }
        } catch (UnsupportedEncodingException e) {
            return false;
        }

        boolean caughtBadCharset = false;
        try {
            new String(new byte[] { 65 }, "NO-SUCH-CHARSET");
        } catch (UnsupportedEncodingException e) {
            caughtBadCharset = true;
        }
        if (!caughtBadCharset) {
            return false;
        }

        StringBuffer sb = new StringBuffer();
        sb.append(1.5f).append(' ').append(2.25d);
        if (!"1.5 2.25".equals(sb.toString())) {
            return false;
        }

        System.out.println((Object) "compat-ok");
        System.out.println((Object) null);
        return true;
    }

    private boolean verifyRecordStore() {
        try {
            if (RecordStore.listRecordStores() != null) {
                return false;
            }
            RecordStore rs = RecordStore.openRecordStore("scores", true);
            if (!"scores".equals(rs.getName())) {
                return false;
            }
            if (rs.getNextRecordID() != 1 || rs.getSizeAvailable() <= 0 || rs.getVersion() < 1) {
                return false;
            }
            if (rs.getSize() != 0 || rs.getLastModified() < 0L) {
                return false;
            }
            byte[] data = new byte[] { 1, 2, 3 };
            int id = rs.addRecord(data, 0, data.length);
            if (id != 1 || rs.getNextRecordID() != 2 || rs.getSize() != 3) {
                return false;
            }
            String[] stores = RecordStore.listRecordStores();
            if (stores == null || stores.length != 1 || !"scores".equals(stores[0])) {
                return false;
            }
            rs.closeRecordStore();
        } catch (Exception e) {
            return false;
        }
        return true;
    }

    private boolean verifyHashtableAndCalendarAndTicker() {
        Hashtable table = new Hashtable();
        table.put("k1", "v1");
        table.put("k2", "v2");
        int keyCount = 0;
        Enumeration keys = table.keys();
        while (keys.hasMoreElements()) {
            Object k = keys.nextElement();
            if (k == null) {
                return false;
            }
            keyCount++;
        }
        int valCount = 0;
        Enumeration vals = table.elements();
        while (vals.hasMoreElements()) {
            Object v = vals.nextElement();
            if (v == null) {
                return false;
            }
            valCount++;
        }
        if (keyCount != 2 || valCount != 2) {
            return false;
        }

        Ticker ticker = new Ticker("Hello");
        if (!"Hello".equals(ticker.getString())) {
            return false;
        }
        ticker.setString("World");
        if (!"World".equals(ticker.getString())) {
            return false;
        }

        Calendar cal = Calendar.getInstance(TimeZone.getTimeZone("GMT"));
        cal.setTime(new Date(1700000000000L)); // Tue Nov 14 22:13:20 UTC 2023
        if (cal.get(Calendar.YEAR) != 2023
                || cal.get(Calendar.MONTH) != Calendar.NOVEMBER
                || cal.get(Calendar.DAY_OF_MONTH) != 14
                || cal.get(Calendar.DAY_OF_WEEK) != Calendar.TUESDAY
                || cal.get(Calendar.HOUR_OF_DAY) != 22
                || cal.get(Calendar.MINUTE) != 13
                || cal.get(Calendar.SECOND) != 20) {
            return false;
        }
        cal.set(Calendar.YEAR, 2024);
        if (cal.get(Calendar.YEAR) != 2024 || cal.get(Calendar.MONTH) != Calendar.NOVEMBER) {
            return false;
        }
        return true;
    }

    private boolean verifyThreadsAndWaitNotify() {
        if (Thread.activeCount() < 1) {
            return false;
        }
        boolean caughtIllegalMonitor = false;
        try {
            lock.wait();
        } catch (IllegalMonitorStateException e) {
            caughtIllegalMonitor = true;
        } catch (InterruptedException e) {
            return false;
        }
        if (!caughtIllegalMonitor) {
            return false;
        }

        NotifyWorker worker = new NotifyWorker(this);
        synchronized (lock) {
            worker.start();
            try {
                lock.wait();
            } catch (InterruptedException e) {
                return false;
            }
        }
        try {
            worker.join();
        } catch (InterruptedException e) {
            return false;
        }
        return this.workerNotified == 1;
    }

    protected void pauseApp() {}

    protected void destroyApp(boolean unconditional) {}

    static final class NotifyWorker extends Thread {
        private final ClasslibCompatMidlet owner;

        NotifyWorker(ClasslibCompatMidlet owner) {
            this.owner = owner;
        }

        public void run() {
            synchronized (owner.lock) {
                owner.workerNotified = 1;
                owner.lock.notify();
            }
        }
    }

    static final class SerialTask implements Runnable {
        private final ClasslibCompatMidlet owner;

        SerialTask(ClasslibCompatMidlet owner) {
            this.owner = owner;
        }

        public void run() {
            owner.serialRan = 1;
        }
    }

    static final class CompatCanvas extends Canvas {
        protected void paint(Graphics g) {
            g.setColor(0x00ff00);
            g.fillRect(0, 0, getWidth(), getHeight());
        }
    }
}
