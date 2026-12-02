// SPDX-License-Identifier: GPL-3.0-only
import javax.microedition.lcdui.Canvas;
import javax.microedition.lcdui.Display;
import javax.microedition.lcdui.Graphics;
import javax.microedition.media.Manager;
import javax.microedition.media.MediaException;
import javax.microedition.media.Player;
import javax.microedition.media.control.MIDIControl;
import javax.microedition.midlet.MIDlet;
import javax.microedition.midlet.MIDletStateChangeException;

public final class LiveMidiBurstMidlet extends MIDlet {
    protected void startApp() throws MIDletStateChangeException {
        try {
            Player player = Manager.createPlayer("device://midi");
            player.start();
            MIDIControl midi = (MIDIControl) player.getControl("MIDIControl");
            midi.setProgram(1, 129, 42);
            midi.shortMidiEvent(0xB0, 64, 127);
            midi.shortMidiEvent(0x90, 60, 110);
            midi.shortMidiEvent(0x80, 60, 0);
            LiveMidiBurstCanvas.controllers(midi, 600);
            midi.shortMidiEvent(0xB0, 64, 0);
            midi.shortMidiEvent(0xB0, 120, 0);
            Display.getDisplay(this).setCurrent(new LiveMidiBurstCanvas(player, midi));
        } catch (Exception failure) {
            throw new MIDletStateChangeException();
        }
    }

    protected void pauseApp() {}
    protected void destroyApp(boolean unconditional) {}
}

final class LiveMidiBurstCanvas extends Canvas {
    private final Player player;
    private final MIDIControl midi;

    LiveMidiBurstCanvas(Player player, MIDIControl midi) {
        this.player = player;
        this.midi = midi;
    }

    protected void paint(Graphics graphics) {}

    static void controllers(MIDIControl midi, int count) {
        for (int i = 0; i < count; i++) {
            midi.shortMidiEvent(0xB1, 1, i & 127);
        }
    }

    protected void keyPressed(int key) {
        try {
            switch (key) {
            case '1':
                midi.shortMidiEvent(0x90, 67, 110);
                controllers(midi, 300);
                break;
            case '2':
                player.stop();
                player.start();
                break;
            case '3':
                midi.shortMidiEvent(0x90, 72, 110);
                break;
            case '4':
                player.stop();
                break;
            case '5':
                player.start();
                midi.shortMidiEvent(0x90, 64, 110);
                break;
            }
        } catch (MediaException failure) {
            throw new RuntimeException();
        }
    }
}
