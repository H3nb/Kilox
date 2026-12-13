// SPDX-License-Identifier: GPL-3.0-only
import javax.microedition.lcdui.Alert;
import javax.microedition.lcdui.Choice;
import javax.microedition.lcdui.ChoiceGroup;
import javax.microedition.lcdui.Command;
import javax.microedition.lcdui.Gauge;
import javax.microedition.lcdui.Item;
import javax.microedition.lcdui.List;
import javax.microedition.lcdui.StringItem;
import javax.microedition.lcdui.TextBox;
import javax.microedition.lcdui.TextField;
import javax.microedition.lcdui.Ticker;
import javax.microedition.midlet.MIDlet;

public class AlertGaugeContractMidlet extends MIDlet {
    public static int results;

    protected void startApp() {
        int mask = 0;
        Alert alert = new Alert("Notice", "Body", null, null);
        Command cmd = new Command("Go", Command.OK, 1);

        try {
            alert.addCommand(null);
        } catch (NullPointerException expected) {
            mask |= 1;
        }
        alert.addCommand(Alert.DISMISS_COMMAND);
        alert.removeCommand(Alert.DISMISS_COMMAND);
        alert.setCommandListener(null);
        mask |= 2;

        // Invalid indicators must throw IllegalArgumentException
        Gauge interactive = new Gauge(null, true, 10, 0);
        Gauge labeled = new Gauge("Label", false, 10, 0);
        Gauge laidOut = new Gauge(null, false, 10, 0);
        laidOut.setLayout(Item.LAYOUT_CENTER);
        Gauge withCmd = new Gauge(null, false, 10, 0);
        withCmd.addCommand(cmd);
        Gauge sized = new Gauge(null, false, 10, 0);
        sized.setPreferredSize(40, 20);

        int rejected = 0;
        try { alert.setIndicator(interactive); } catch (IllegalArgumentException e) { rejected |= 1; }
        try { alert.setIndicator(labeled); } catch (IllegalArgumentException e) { rejected |= 2; }
        try { alert.setIndicator(laidOut); } catch (IllegalArgumentException e) { rejected |= 4; }
        try { alert.setIndicator(withCmd); } catch (IllegalArgumentException e) { rejected |= 8; }
        try { alert.setIndicator(sized); } catch (IllegalArgumentException e) { rejected |= 16; }
        if (rejected == 31) {
            mask |= 4;
        }

        // Valid indicator attaches and blocks restricted mutators with IllegalStateException
        Gauge valid = new Gauge(null, false, 10, 2);
        alert.setIndicator(valid);
        if (alert.getIndicator() == valid) {
            mask |= 8;
        }

        Alert other = new Alert("Other");
        try {
            other.setIndicator(valid);
        } catch (IllegalArgumentException expected) {
            mask |= 16;
        }

        int locked = 0;
        try { valid.setLabel("x"); } catch (IllegalStateException e) { locked |= 1; }
        try { valid.setLayout(Item.LAYOUT_CENTER); } catch (IllegalStateException e) { locked |= 2; }
        try { valid.addCommand(cmd); } catch (IllegalStateException e) { locked |= 4; }
        try { valid.setItemCommandListener(null); } catch (IllegalStateException e) { locked |= 8; }
        try { valid.setPreferredSize(20, 10); } catch (IllegalStateException e) { locked |= 16; }
        try { valid.setDefaultCommand(cmd); } catch (IllegalStateException e) { locked |= 32; }
        if (locked == 63) {
            mask |= 32;
        }

        // Value updates remain allowed while attached to Alert
        valid.setValue(7);
        valid.setMaxValue(12);
        if (valid.getValue() == 7 && valid.getMaxValue() == 12) {
            mask |= 64;
        }

        // Detaching unlocks mutators and Item.getLayout sees Gauge.setLayout
        alert.setIndicator(null);
        valid.setLabel("free");
        valid.setLayout(Item.LAYOUT_CENTER);
        Item asItem = valid;
        if ("free".equals(asItem.getLabel()) && asItem.getLayout() == Item.LAYOUT_CENTER) {
            mask |= 128;
        }

        // Widget preferredSize / title / ticker overrides
        StringItem si = new StringItem("S", "V");
        si.setPreferredSize(50, 16);
        ChoiceGroup cg = new ChoiceGroup("C", Choice.EXCLUSIVE);
        cg.setPreferredSize(60, 20);
        TextField tf = new TextField("T", "abc", 10, TextField.ANY);
        tf.setPreferredSize(60, 20);
        Ticker ticker = new Ticker("News");
        List list = new List("L", Choice.IMPLICIT);
        list.setTitle("L2");
        list.setTicker(ticker);
        TextBox tb = new TextBox("B", "hi", 10, TextField.ANY);
        tb.setTitle("B2");
        tb.setTicker(ticker);
        if ("L2".equals(list.getTitle())
                && list.getTicker() == ticker
                && "B2".equals(tb.getTitle())
                && tb.getTicker() == ticker) {
            mask |= 256;
        }

        results = mask;
    }

    protected void pauseApp() {}

    protected void destroyApp(boolean unconditional) {}
}
