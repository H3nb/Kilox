// SPDX-License-Identifier: GPL-3.0-only
import javax.microedition.lcdui.Command;
import javax.microedition.midlet.MIDlet;

public final class CommandInitMidlet extends MIDlet {
    public int checks;

    public CommandInitMidlet() {
        DerivedCommand command = new DerivedCommand("Play");
        if (command.initialized) checks |= 1;
        if ("Play".equals(command.getLabel())) checks |= 2;
        if ("Exit".equals(new Command("Exit", Command.EXIT, 0).getLabel())) checks |= 4;
        try {
            ((Command) null).getLabel();
        } catch (NullPointerException expected) {
            checks |= 8;
        }
        try {
            new DerivedCommand(null);
        } catch (NullPointerException expected) {
            checks |= 16;
        }
    }

    protected void startApp() {}
    protected void pauseApp() {}
    protected void destroyApp(boolean unconditional) {}
}

final class DerivedCommand extends Command {
    final boolean initialized;

    DerivedCommand(String label) {
        super(label, "Play again", OK, 17);
        initialized = "Play".equals(getLabel()) && "Play again".equals(getLongLabel())
            && getCommandType() == OK && getPriority() == 17;
    }
}
