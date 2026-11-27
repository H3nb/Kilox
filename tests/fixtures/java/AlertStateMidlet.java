// SPDX-License-Identifier: GPL-3.0-only
// Original MIDP Alert constructors, timeout, command, and listener fixture.
import javax.microedition.lcdui.Alert;
import javax.microedition.lcdui.AlertType;
import javax.microedition.lcdui.Command;
import javax.microedition.lcdui.CommandListener;
import javax.microedition.lcdui.Display;
import javax.microedition.lcdui.Displayable;
import javax.microedition.lcdui.Form;
import javax.microedition.lcdui.Graphics;
import javax.microedition.lcdui.Image;
import javax.microedition.lcdui.StringItem;
import javax.microedition.midlet.MIDlet;

public final class AlertStateMidlet extends MIDlet implements CommandListener {
    public Form home;
    public Form returnForm;
    public Alert timed;
    public Alert modal;
    public Command modalCommand;
    public Command dismissCommand;
    public Image alertImage;
    public StringItem homeStatus;
    public StringItem returnStatus;
    public int[] imagePixels;
    public int diagnostic;
    public int timedDiagnostic;
    public int timedImageDiagnostic;
    public int modalDiagnostic;
    public int modalImageDiagnostic;
    public int callbackDiagnostic;
    public int stage;
    public int phase;
    public int startCalls;
    public int pauseCalls;
    public Command lastCommand;
    public Displayable lastDisplayable;
    private Display display;

    public AlertStateMidlet() {
        super();
    }

    protected void startApp() {
        startCalls++;
        if (phase == 0) startTimedAlert();
        else if (phase == 1 && pauseCalls > 0 && modal == null) startModalAlert();
    }

    private void startTimedAlert() {
        display = Display.getDisplay(this);
        home = new Form("Alert Home");
        returnForm = new Form("Timed Return");
        homeStatus = new StringItem("Status", "Ready");
        returnStatus = new StringItem("Status", "Waiting for timed return");
        home.append(homeStatus);
        returnForm.append(returnStatus);

        alertImage = Image.createImage(2, 2);
        Graphics imageGraphics = alertImage.getGraphics();
        imageGraphics.setColor(0xff00ff);
        imageGraphics.fillRect(0, 0, 2, 2);

        timed = new Alert("Timed Alert");
        System.err.println("Timed Alert");
        dismissCommand = Alert.DISMISS_COMMAND;
        boolean emptyDefaults = timed.getString() == null && timed.getImage() == null
                && timed.getType() == null;
        timed.setString("Timed alert is active");
        timed.setImage(alertImage);
        timed.setType(AlertType.INFO);
        timed.setTimeout(100);
        boolean timeoutRejected = false;
        try {
            timed.setTimeout(0);
        } catch (IllegalArgumentException expected) {
            timeoutRejected = timed.getTimeout() == 100;
        }
        timed.setString(null);
        boolean nullTextAccepted = timed.getString() == null;
        timed.setString("Timed alert is active");
        timed.setImage(null);
        boolean nullImageAccepted = timed.getImage() == null;
        timed.setImage(alertImage);
        timed.setType(null);
        boolean nullTypeAccepted = timed.getType() == null;
        timed.setType(AlertType.INFO);

        display.setCurrent(timed, returnForm);
        imageGraphics.setColor(0xff0000);
        imageGraphics.fillRect(0, 0, 1, 1);
        imagePixels = new int[4];
        alertImage.getRGB(imagePixels, 0, 2, 0, 0, 2, 2);
        timedImageDiagnostic = imagePixels[0] == 0xffff0000
                && imagePixels[1] == 0xffff00ff && imagePixels[2] == 0xffff00ff
                && imagePixels[3] == 0xffff00ff ? 42 : 0;

        boolean implicitDismiss = dismissCommand != null
                && dismissCommand.getLabel().length() == 0
                && dismissCommand.getCommandType() == Command.OK
                && dismissCommand.getPriority() == 0;
        timedDiagnostic = same(timed.getTitle(), "Timed Alert")
                && same(timed.getString(), "Timed alert is active")
                && timed.getImage() != null && timed.getType() == AlertType.INFO
                && timed.getTimeout() == 100 && emptyDefaults && timeoutRejected
                && nullTextAccepted && nullImageAccepted && nullTypeAccepted
                && implicitDismiss && same(returnForm.getTitle(), "Timed Return")
                && same(returnStatus.getText(), "Waiting for timed return") ? 42 : 0;
        diagnostic = timedDiagnostic == 42 && timedImageDiagnostic == 42 ? 42 : 0;
        phase = 1;
    }

    private void startModalAlert() {
        modal = new Alert("Modal Alert", "Modal command ready", alertImage,
                AlertType.WARNING);
        modalCommand = new Command("Continue", Command.OK, 1);
        modal.setCommandListener(this);
        modal.addCommand(modalCommand);
        modal.setTimeout(100);
        Command temporaryCommand = new Command("Temporary", Command.OK, 2);
        modal.addCommand(temporaryCommand);
        boolean secondCommandModal = modal.getTimeout() == Alert.FOREVER;
        modal.removeCommand(temporaryCommand);
        boolean removedCommandRestoredTimeout = modal.getTimeout() == 100;
        modal.setTimeout(Alert.FOREVER);
        display.setCurrent(modal);

        Graphics imageGraphics = alertImage.getGraphics();
        imageGraphics.setColor(0x0000ff);
        imageGraphics.fillRect(0, 0, 1, 1);
        alertImage.getRGB(imagePixels, 0, 2, 0, 0, 2, 2);
        modalImageDiagnostic = imagePixels[0] == 0xff0000ff
                && imagePixels[1] == 0xffff00ff && imagePixels[2] == 0xffff00ff
                && imagePixels[3] == 0xffff00ff ? 42 : 0;

        modalDiagnostic = same(modal.getTitle(), "Modal Alert")
                && same(modal.getString(), "Modal command ready")
                && modal.getImage() != null && modal.getType() == AlertType.WARNING
                && modal.getTimeout() == Alert.FOREVER
                && secondCommandModal && removedCommandRestoredTimeout
                && modalCommand != null && modalCommand != dismissCommand
                && same(modalCommand.getLabel(), "Continue")
                && modalCommand.getCommandType() == Command.OK
                && modalCommand.getPriority() == 1 ? 42 : 0;
        phase = 2;
    }

    public void commandAction(Command command, Displayable source) {
        stage = 1;
        lastCommand = command;
        lastDisplayable = source;
        boolean delivered = phase == 2 && command == modalCommand && source == modal;
        if (delivered) {
            homeStatus.setText("Modal command accepted");
            display.setCurrent(home);
        }
        callbackDiagnostic = delivered && same(homeStatus.getText(), "Modal command accepted")
                ? 42 : 0;
        phase = 3;
        stage = 2;
    }

    protected void pauseApp() {
        pauseCalls++;
    }

    protected void destroyApp(boolean unconditional) {
    }

    private static boolean same(String value, String expected) {
        return value != null && value.equals(expected);
    }
}
