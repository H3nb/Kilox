// SPDX-License-Identifier: GPL-3.0-only
import javax.microedition.lcdui.Display;
import javax.microedition.midlet.MIDlet;

public final class SerialThreadMidlet extends MIDlet {
    public int order;

    protected void startApp() {
        Display display = Display.getDisplay(this);
        display.callSerially(new Thread(new SerialDigit(this, 1)));
        display.callSerially(new SerialThread(new SerialDigit(this, 2)));
        display.callSerially(new SerialDigit(this, 3));
        System.gc();
    }

    protected void pauseApp() {}
    protected void destroyApp(boolean unconditional) {}
}

final class SerialThread extends Thread {
    SerialThread(Runnable target) { super(target); }
}

final class SerialDigit implements Runnable {
    private final SerialThreadMidlet owner;
    private final int digit;

    SerialDigit(SerialThreadMidlet owner, int digit) {
        this.owner = owner;
        this.digit = digit;
    }

    public void run() {
        owner.order = owner.order * 10 + digit;
        System.gc();
    }
}
