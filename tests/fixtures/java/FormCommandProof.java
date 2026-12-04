// SPDX-License-Identifier: GPL-3.0-only
import javax.microedition.lcdui.Command;
import javax.microedition.lcdui.CommandListener;
import javax.microedition.lcdui.Display;
import javax.microedition.lcdui.Displayable;
import javax.microedition.lcdui.Form;
import javax.microedition.midlet.MIDlet;

public final class FormCommandProof extends MIDlet implements CommandListener {
    private Form form;
    private int phase;
    private int deliveries;

    protected void startApp() {
        form = new Form("Command delivery");
        registerCommands(new Command("Apply", Command.OK, 1),
                new Command("Removed", Command.CANCEL, 2));
        Display.getDisplay(this).setCurrent(form);
        for (int count = 0; count < 80; count++) {
            new String("Temporary");
        }
        phase = 1;
    }

    private void registerCommands(Command kept, Command removed) {
        form.addCommand(kept);
        form.addCommand(kept);
        form.addCommand(removed);
        form.removeCommand(removed);
        form.removeCommand(null);
        form.setCommandListener(this);
    }

    protected void pauseApp() {
    }

    protected void destroyApp(boolean unconditional) {
    }

    public void commandAction(Command command, Displayable displayable) {
        deliveries++;
        form.removeCommand(command);
        form.setCommandListener(null);
        phase = 2;
        if (displayable == form && command.getCommandType() == Command.OK) {
            phase = 42;
            form.append("Applied");
        }
    }
}
