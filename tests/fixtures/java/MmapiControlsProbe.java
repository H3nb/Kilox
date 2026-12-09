// SPDX-License-Identifier: GPL-3.0-only
package audio;

import java.io.ByteArrayInputStream;
import java.io.IOException;
import java.io.InputStream;
import javax.microedition.media.Control;
import javax.microedition.media.Manager;
import javax.microedition.media.MediaException;
import javax.microedition.media.Player;
import javax.microedition.media.PlayerListener;
import javax.microedition.media.control.MetaDataControl;
import javax.microedition.media.control.StopTimeControl;
import javax.microedition.midlet.MIDlet;

public final class MmapiControlsProbe extends MIDlet implements PlayerListener {
    static int propsOk;
    static int wavMetaOk;
    static int midiMetaAndClosedOk;
    static int mp3MetaOk;
    static int plainAndNullControlsOk;
    static int rejectionsOk;
    static int stopSetupOk;
    static int stopEvents;
    static int postStopMetaOk;
    static int immediateStopOk;
    static int closedStopOk;
    static long firstStopTime;
    static long secondStopTime;
    static int failures;

    private Player stopPlayer;
    private StopTimeControl stopCtrl;
    private MetaDataControl stopMeta;

    private static boolean hasMetaControl(Control[] list) {
        if (list == null) {
            return false;
        }
        for (int i = 0; i < list.length; i++) {
            if (list[i] instanceof MetaDataControl) {
                return true;
            }
        }
        return false;
    }

    private static boolean hasStopControl(Control[] list) {
        if (list == null) {
            return false;
        }
        for (int i = 0; i < list.length; i++) {
            if (list[i] instanceof StopTimeControl) {
                return true;
            }
        }
        return false;
    }

    private static boolean checkProps() {
        if (!"true".equals(System.getProperty("supports.mixing"))) {
            return false;
        }
        if (!"false".equals(System.getProperty("supports.audio.capture"))) {
            return false;
        }
        if (!"false".equals(System.getProperty("supports.video.capture"))) {
            return false;
        }
        if (!"false".equals(System.getProperty("supports.recording"))) {
            return false;
        }
        if (System.getProperty("audio.encodings") != null) {
            return false;
        }
        if (System.getProperty("video.encodings") != null) {
            return false;
        }
        if (System.getProperty("video.snapshot.encodings") != null) {
            return false;
        }
        if (System.getProperty("streamable.contents") != null) {
            return false;
        }
        return true;
    }

    private static boolean rejectsLocator(String locator) {
        try {
            Manager.createPlayer(locator);
            return false;
        } catch (MediaException expected) {
            return true;
        } catch (Throwable other) {
            return false;
        }
    }

    private static boolean rejectsStream(byte[] data, String mime) {
        try {
            Manager.createPlayer(new ByteArrayInputStream(data), mime);
            return false;
        } catch (MediaException expected) {
            return true;
        } catch (Throwable other) {
            return false;
        }
    }

    private boolean checkRejections() {
        byte[] dummy = new byte[] { 0, 1, 2, 3, 4, 5, 6, 7 };
        if (!rejectsLocator("capture://audio")) {
            return false;
        }
        if (!rejectsLocator("capture://video")) {
            return false;
        }
        if (!rejectsLocator("rtsp://example.com/live.sdp")) {
            return false;
        }
        if (!rejectsStream(dummy, "video/mpeg")) {
            return false;
        }
        if (!rejectsStream(dummy, "video/avi")) {
            return false;
        }
        try {
            InputStream videoOnly = getClass().getResourceAsStream("/audio/video_only.3gp");
            if (videoOnly == null) {
                return false;
            }
            try {
                Manager.createPlayer(videoOnly, "video/3gpp");
                return false;
            } catch (MediaException expected) {
                // Expected: container has no supported audio track.
            } finally {
                videoOnly.close();
            }
        } catch (Throwable other) {
            return false;
        }
        return true;
    }

    protected void startApp() {
        try {
            if (checkProps()) {
                propsOk = 1;
            }

            // 1. WAV LIST/INFO metadata + MetaDataControl contract
            stopPlayer = Manager.createPlayer("resource:///audio/tagged.wav");
            stopPlayer.realize();
            MetaDataControl md = (MetaDataControl) stopPlayer.getControl("MetaDataControl");
            MetaDataControl mdFull = (MetaDataControl) stopPlayer.getControl(
                "javax.microedition.media.control.MetaDataControl"
            );
            Control[] allCtrls = stopPlayer.getControls();
            if (md != null && mdFull != null && hasMetaControl(allCtrls)) {
                String[] keys = md.getKeys();
                boolean valuesMatch = keys != null
                    && keys.length == 4
                    && "Wave Track".equals(md.getKeyValue(MetaDataControl.TITLE_KEY))
                    && "Kilox Synth".equals(md.getKeyValue(MetaDataControl.AUTHOR_KEY))
                    && "(c) 2026".equals(md.getKeyValue(MetaDataControl.COPYRIGHT_KEY))
                    && "2026".equals(md.getKeyValue(MetaDataControl.DATE_KEY));
                boolean nullThrows = false;
                try {
                    md.getKeyValue(null);
                } catch (IllegalArgumentException expected) {
                    nullThrows = true;
                }
                boolean unknownThrows = false;
                try {
                    md.getKeyValue("nonexistent");
                } catch (IllegalArgumentException expected) {
                    unknownThrows = true;
                }
                if (valuesMatch && nullThrows && unknownThrows) {
                    wavMetaOk = 1;
                }
            }
            stopMeta = md;

            // 2. MIDI metadata + closed-player MetaDataControl ISE
            Player midiPlayer = Manager.createPlayer("resource:///audio/tagged.mid");
            midiPlayer.realize();
            MetaDataControl midiMd = (MetaDataControl) midiPlayer.getControl("MetaDataControl");
            boolean midiOk = midiMd != null
                && "Midi Song".equals(midiMd.getKeyValue(MetaDataControl.TITLE_KEY))
                && "Midi Corp".equals(midiMd.getKeyValue(MetaDataControl.COPYRIGHT_KEY));
            midiPlayer.close();
            boolean closedKeysIse = false;
            try {
                midiMd.getKeys();
            } catch (IllegalStateException expected) {
                closedKeysIse = true;
            }
            boolean closedValIse = false;
            try {
                midiMd.getKeyValue(MetaDataControl.TITLE_KEY);
            } catch (IllegalStateException expected) {
                closedValIse = true;
            }
            if (midiOk && closedKeysIse && closedValIse) {
                midiMetaAndClosedOk = 1;
            }

            // 3. MP3 ID3v2 metadata
            Player mp3Player = Manager.createPlayer("resource:///audio/tagged.mp3");
            mp3Player.realize();
            MetaDataControl mp3Md = (MetaDataControl) mp3Player.getControl("MetaDataControl");
            if (mp3Md != null
                && "Mp3 Song".equals(mp3Md.getKeyValue(MetaDataControl.TITLE_KEY))
                && "Mp3 Artist".equals(mp3Md.getKeyValue(MetaDataControl.AUTHOR_KEY))
                && "2025".equals(mp3Md.getKeyValue(MetaDataControl.DATE_KEY))) {
                mp3MetaOk = 1;
            }
            mp3Player.close();

            // 4. Plain WAV (no metadata) + null VideoControl / RecordControl
            Player plain = Manager.createPlayer("resource:///audio/plain.wav");
            plain.realize();
            if (plain.getControl("MetaDataControl") == null
                && plain.getControl("VideoControl") == null
                && plain.getControl("javax.microedition.media.control.VideoControl") == null
                && plain.getControl("RecordControl") == null
                && plain.getControl("javax.microedition.media.control.RecordControl") == null) {
                plainAndNullControlsOk = 1;
            }
            plain.close();

            // 5. Clean video / capture rejection
            if (checkRejections()) {
                rejectionsOk = 1;
            }

            // 6. StopTimeControl setup, RESET, double-set ISE, and timed run
            stopCtrl = (StopTimeControl) stopPlayer.getControl("StopTimeControl");
            StopTimeControl stopCtrlFull = (StopTimeControl) stopPlayer.getControl(
                "javax.microedition.media.control.StopTimeControl"
            );
            if (stopCtrl != null
                && stopCtrlFull != null
                && hasStopControl(allCtrls)
                && stopCtrl.getStopTime() == StopTimeControl.RESET) {
                stopCtrl.setStopTime(500000L);
                boolean setWorked = stopCtrl.getStopTime() == 500000L;
                stopCtrl.setStopTime(StopTimeControl.RESET);
                boolean resetWorked = stopCtrl.getStopTime() == StopTimeControl.RESET;

                stopPlayer.addPlayerListener(this);
                stopPlayer.prefetch();
                stopCtrl.setStopTime(300000L);
                stopPlayer.start();

                boolean doubleSetIse = false;
                try {
                    stopCtrl.setStopTime(400000L);
                } catch (IllegalStateException expected) {
                    doubleSetIse = true;
                }
                if (setWorked && resetWorked && doubleSetIse && stopPlayer.getState() == Player.STARTED) {
                    stopSetupOk = 1;
                }
            }
        } catch (Throwable t) {
            failures++;
        }
    }

    public void playerUpdate(Player player, String event, Object eventData) {
        try {
            if (player != stopPlayer || !PlayerListener.STOPPED_AT_TIME.equals(event)) {
                return;
            }
            if (!(eventData instanceof Long)) {
                failures++;
                return;
            }
            long ts = ((Long) eventData).longValue();
            if (stopEvents == 0) {
                firstStopTime = ts;
                stopEvents = 1;
                if (player.getState() == Player.PREFETCHED
                    && player.getMediaTime() == 300000L
                    && stopCtrl.getStopTime() == StopTimeControl.RESET
                    && stopMeta != null
                    && "Wave Track".equals(stopMeta.getKeyValue(MetaDataControl.TITLE_KEY))) {
                    postStopMetaOk = 1;
                }
                // Restart from 300ms and set a stop time in the past (100ms) -> immediate stop.
                player.start();
                stopCtrl.setStopTime(100000L);
                if (player.getState() == Player.PREFETCHED
                    && stopCtrl.getStopTime() == StopTimeControl.RESET) {
                    immediateStopOk = 1;
                }
            } else if (stopEvents == 1) {
                secondStopTime = ts;
                stopEvents = 2;
                player.close();
                boolean getIse = false;
                try {
                    stopCtrl.getStopTime();
                } catch (IllegalStateException expected) {
                    getIse = true;
                }
                boolean setIse = false;
                try {
                    stopCtrl.setStopTime(100000L);
                } catch (IllegalStateException expected) {
                    setIse = true;
                }
                if (getIse && setIse) {
                    closedStopOk = 1;
                }
            }
        } catch (Throwable t) {
            failures++;
        }
    }

    protected void pauseApp() {}

    protected void destroyApp(boolean unconditional) {}
}
