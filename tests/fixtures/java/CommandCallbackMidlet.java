// SPDX-License-Identifier: GPL-3.0-only
import javax.microedition.lcdui.Command;
import javax.microedition.lcdui.CommandListener;
import javax.microedition.lcdui.Display;
import javax.microedition.lcdui.Displayable;
import javax.microedition.midlet.MIDlet;

public final class CommandCallbackMidlet extends MIDlet implements CommandListener {
    public Display display;
    public CommandCallbackCanvas canvas;
    public Command primary;
    public Command secondary;
    public int callbackCount;
    public int commandIdentityMatches;
    public int commandMetadataMatches;
    public int displayableIdentityMatches;
    public int matchingCallbacks;

    public CommandCallbackMidlet() {
    }

    protected void startApp() {
        if (canvas == null) {
            display = Display.getDisplay(this);
            canvas = new CommandCallbackCanvas();
            primary = new Command("Primary", "Run Primary", Command.OK, 1);
            secondary = new Command("Secondary", Command.BACK, 2);
            canvas.addCommand(primary);
            canvas.addCommand(secondary);
            canvas.removeCommand(secondary);
            canvas.setCommandListener(this);
        }
        display.setCurrent(canvas);
    }

    protected void pauseApp() {
    }

    protected void destroyApp(boolean unconditional) {
    }

    public void commandAction(Command selected, Displayable displayable) {
        callbackCount++;
        if (selected == primary) {
            commandIdentityMatches++;
            if ("Primary".equals(selected.getLabel())
                    && "Run Primary".equals(selected.getLongLabel())
                    && selected.getCommandType() == Command.OK
                    && selected.getPriority() == 1) {
                commandMetadataMatches++;
            }
        }
        if (displayable == canvas) {
            displayableIdentityMatches++;
        }
        if (selected == primary && displayable == canvas) {
            matchingCallbacks++;
            if (matchingCallbacks == 2) {
                canvas.removeCommand(primary);
            }
        }
    }
}
