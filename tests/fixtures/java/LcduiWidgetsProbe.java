// SPDX-License-Identifier: GPL-3.0-only
import java.util.Date;
import java.util.TimeZone;
import javax.microedition.lcdui.*;
import javax.microedition.midlet.MIDlet;

public final class LcduiWidgetsProbe extends MIDlet implements CommandListener, ItemStateListener {
    public static int mode;
    public static int commandCount;
    public static int stateChangeCount;
    public static int lastGaugeValue;
    public static long lastDateMillis = -1L;
    public static int dateWasNull;
    public static int showCount;
    public static int hideCount;
    public static int sizedW;
    public static int sizedH;
    public static int paintCount;
    public static int lastKeyCode;
    public static int lastPtrX = -1;
    public static int lastPtrY = -1;

    public static TextBox textBox;
    public Gauge interactiveGauge;
    public Gauge indefiniteGauge;
    public DateField dateField;
    public static ColorBoxItem customItem;
    public static Form mainForm;
    public static Command okCommand;
    public static Command switchCommand;
    public static Command maskCommand;
    public static Command lockCommand;
    public static Command setGauge8Command;
    public static Command setDateZeroCommand;

    public static final class ColorBoxItem extends CustomItem {
        int prefH = 24;
        int color = 0xff0000;

        ColorBoxItem() {
            super("Custom");
        }

        protected int getMinContentWidth() {
            return 20;
        }

        protected int getMinContentHeight() {
            return 16;
        }

        protected int getPrefContentWidth(int height) {
            return 40;
        }

        protected int getPrefContentHeight(int width) {
            return prefH;
        }

        protected void sizeChanged(int w, int h) {
            sizedW = w;
            sizedH = h;
        }

        protected void showNotify() {
            showCount++;
        }

        protected void hideNotify() {
            hideCount++;
        }

        protected void paint(Graphics g, int w, int h) {
            paintCount++;
            g.setColor(color);
            // Deliberately overdraw beyond (w, h) to verify strict slot clipping.
            g.fillRect(-10, -10, w + 20, h + 20);
        }

        protected void keyPressed(int keyCode) {
            lastKeyCode = keyCode;
            color = 0x00ff00;
            repaint();
        }

        protected void pointerPressed(int x, int y) {
            lastPtrX = x;
            lastPtrY = y;
            color = 0x0000ff;
            prefH = 30;
            invalidate();
        }
    }

    public LcduiWidgetsProbe() {}

    protected void startApp() {
        Display display = Display.getDisplay(this);
        okCommand = new Command("OK", Command.OK, 1);
        switchCommand = new Command("Switch", Command.SCREEN, 2);
        maskCommand = new Command("Mask", Command.SCREEN, 3);
        lockCommand = new Command("Lock", Command.SCREEN, 4);
        setGauge8Command = new Command("G8", Command.SCREEN, 5);
        setDateZeroCommand = new Command("D0", Command.SCREEN, 6);

        textBox = new TextBox("Name", "A", 6, TextField.ANY);
        textBox.addCommand(okCommand);
        textBox.addCommand(maskCommand);
        textBox.addCommand(lockCommand);
        textBox.addCommand(switchCommand);
        textBox.setCommandListener(this);

        mainForm = new Form("Widgets");
        interactiveGauge = new Gauge("Vol", true, 10, 2);
        indefiniteGauge = new Gauge("Busy", false, Gauge.INDEFINITE, Gauge.CONTINUOUS_RUNNING);
        dateField = new DateField("When", DateField.DATE_TIME, TimeZone.getTimeZone("GMT+02:00"));
        customItem = new ColorBoxItem();
        mainForm.append(interactiveGauge);
        mainForm.append(indefiniteGauge);
        mainForm.append(dateField);
        mainForm.append(customItem);
        mainForm.addCommand(switchCommand);
        mainForm.addCommand(setGauge8Command);
        mainForm.addCommand(setDateZeroCommand);
        mainForm.setCommandListener(this);
        mainForm.setItemStateListener(this);

        if (mode == 0) {
            display.setCurrent(textBox);
        } else {
            display.setCurrent(mainForm);
        }
    }

    public void commandAction(Command c, Displayable d) {
        commandCount++;
        Display display = Display.getDisplay(this);
        if (c == switchCommand) {
            if (d == textBox) {
                display.setCurrent(mainForm);
            } else {
                display.setCurrent(textBox);
            }
        } else if (c == maskCommand) {
            textBox.setConstraints(TextField.PASSWORD);
        } else if (c == lockCommand) {
            textBox.setString("123");
            textBox.setConstraints(TextField.NUMERIC | TextField.UNEDITABLE);
        } else if (c == setGauge8Command) {
            interactiveGauge.setValue(8);
        } else if (c == setDateZeroCommand) {
            dateField.setDate(new Date(0L));
        }
    }

    public void itemStateChanged(Item item) {
        stateChangeCount++;
        if (item == interactiveGauge) {
            lastGaugeValue = interactiveGauge.getValue();
        } else if (item == dateField) {
            Date d = dateField.getDate();
            if (d == null) {
                dateWasNull = 1;
                lastDateMillis = -1L;
            } else {
                dateWasNull = 0;
                lastDateMillis = d.getTime();
            }
        }
    }

    protected void pauseApp() {}
    protected void destroyApp(boolean unconditional) {}
}
