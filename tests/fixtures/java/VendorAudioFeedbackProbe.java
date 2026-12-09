// SPDX-License-Identifier: GPL-3.0-only
package audio;

import com.siemens.mp.game.Light;
import com.siemens.mp.game.Melody;
import com.siemens.mp.game.MelodyComposer;
import com.siemens.mp.game.Vibrator;
import com.siemens.mp.misc.NativeMem;
import com.vodafone.v10.sound.Sound;
import com.vodafone.v10.sound.SoundEventType;
import com.vodafone.v10.sound.SoundPlayer;
import com.vodafone.v10.sound.SoundTrack;
import com.vodafone.v10.sound.SoundTrackListener;
import java.io.IOException;
import javax.microedition.midlet.MIDlet;

/**
 * Clean-room guest probe for P4.5a: Vodafone v10 Sound + Siemens Melody/Light/Vibrator.
 */
public final class VendorAudioFeedbackProbe extends MIDlet implements SoundTrackListener {
    static int vodafoneValidationOk;
    static int vodafonePoolOk;
    static int vodafoneControlsOk;
    static int vodafoneSyncOk;
    static int vodafonePauseEvents;
    static int vodafoneEndEvents;
    static int vodafoneActiveState;
    static int vodafoneEndedState;
    static int vodafoneLoopKilledOk;
    static int siemensConstantsOk;
    static int siemensComposerOk;
    static int siemensFeedbackOk;
    static int phase;
    static int failures;

    private SoundTrack activeTrack;
    private SoundTrack loopTrack;
    private Sound wavSound;
    private Sound smafMidiSound;

    public void eventOccurred(int event) {
        if (event == SoundEventType.EV_PAUSE) {
            vodafonePauseEvents++;
        } else if (event == SoundEventType.EV_END) {
            vodafoneEndEvents++;
            if (activeTrack != null) {
                vodafoneEndedState = activeTrack.getState();
            }
        }
    }

    private static boolean checkVodafoneValidation() {
        boolean npeBytes = false;
        try {
            new Sound((byte[]) null);
        } catch (NullPointerException e) {
            npeBytes = true;
        }
        boolean npeUrl = false;
        try {
            new Sound((String) null);
        } catch (NullPointerException e) {
            npeUrl = true;
        } catch (IOException ignored) {
        }
        boolean iaeEmpty = false;
        try {
            new Sound(new byte[0]);
        } catch (IllegalArgumentException e) {
            iaeEmpty = true;
        }
        boolean iaeGarbage = false;
        try {
            new Sound(new byte[] { 1, 2, 3, 4 });
        } catch (IllegalArgumentException e) {
            iaeGarbage = true;
        }
        boolean ioeMissing = false;
        try {
            new Sound("/audio/does_not_exist.mmf");
        } catch (IOException e) {
            ioeMissing = true;
        }
        return npeBytes && npeUrl && iaeEmpty && iaeGarbage && ioeMissing;
    }

    private static boolean checkVodafonePool(SoundPlayer sp) {
        if (sp.getTrackCount() != 4) {
            return false;
        }
        SoundTrack t3 = sp.getTrack();
        SoundTrack t2 = sp.getTrack();
        SoundTrack t0 = sp.getTrack(0);
        if (t3.getID() != 3 || t2.getID() != 2 || t0.getID() != 0) {
            return false;
        }
        boolean dupThrown = false;
        try {
            sp.getTrack(0);
        } catch (IllegalStateException e) {
            dupThrown = true;
        }
        boolean oobHigh = false;
        try {
            sp.getTrack(4);
        } catch (IllegalArgumentException e) {
            oobHigh = true;
        }
        boolean oobLow = false;
        try {
            sp.getTrack(-1);
        } catch (IllegalArgumentException e) {
            oobLow = true;
        }
        boolean nullDispose = false;
        try {
            sp.disposeTrack(null);
        } catch (NullPointerException e) {
            nullDispose = true;
        }
        SoundTrack t1 = sp.getTrack();
        if (t1.getID() != 1) {
            return false;
        }
        boolean exhausted = false;
        try {
            sp.getTrack();
        } catch (IllegalStateException e) {
            exhausted = true;
        }
        sp.disposeTrack(t0);
        sp.disposeTrack(t1);
        sp.disposeTrack(t2);
        sp.disposeTrack(t3);
        SoundTrack reacquired = sp.getTrack(0);
        sp.disposeTrack(reacquired);
        return dupThrown && oobHigh && oobLow && nullDispose && exhausted
            && reacquired.getID() == 0;
    }

    private boolean checkVodafoneControlsAndSync(SoundPlayer sp) {
        SoundTrack master = sp.getTrack(0);
        SoundTrack slave = sp.getTrack(1);
        if (master.getState() != SoundTrack.NO_DATA || slave.getState() != SoundTrack.NO_DATA) {
            return false;
        }
        master.setSound(wavSound);
        slave.setSound(smafMidiSound);
        if (master.getState() != SoundTrack.READY || master.getSound() != wavSound) {
            return false;
        }

        // Volume (0..127), mute, panpot (0..127)
        master.setVolume(64);
        master.setPanpot(32);
        master.mute(true);
        boolean ctlOk = master.getVolume() == 64 && master.getPanpot() == 32 && master.isMute();
        master.mute(false);
        boolean badVol = false;
        try {
            master.setVolume(128);
        } catch (IllegalArgumentException e) {
            badVol = true;
        }
        boolean badPan = false;
        try {
            master.setPanpot(-1);
        } catch (IllegalArgumentException e) {
            badPan = true;
        }
        vodafoneControlsOk = (ctlOk && !master.isMute() && badVol && badPan) ? 1 : 0;

        // Sync master/slave
        slave.setSubjectTo(master);
        if (slave.getSyncMaster() != master) {
            return false;
        }
        // Slave play() is a no-op per VSCL 1.0/1.1 spec section 2.3.
        slave.play();
        if (slave.getState() != SoundTrack.READY) {
            return false;
        }
        master.play(1);
        boolean bothPlaying = master.getState() == SoundTrack.PLAYING
            && slave.getState() == SoundTrack.PLAYING;
        // setSound/removeSound must throw while playing.
        boolean blockedRemove = false;
        try {
            master.removeSound();
        } catch (IllegalStateException e) {
            blockedRemove = true;
        }
        // Slave stop() is a no-op while synchronized.
        slave.stop();
        boolean slaveStillPlaying = slave.getState() == SoundTrack.PLAYING;
        master.stop();
        boolean bothStopped = master.getState() == SoundTrack.READY
            && slave.getState() == SoundTrack.READY;
        // Removing master sound cancels sync relation per spec section 2.2.
        master.removeSound();
        boolean syncCleared = slave.getSyncMaster() == null
            && master.getState() == SoundTrack.NO_DATA;
        sp.disposeTrack(master);
        sp.disposeTrack(slave);
        return bothPlaying && blockedRemove && slaveStillPlaying && bothStopped && syncCleared;
    }

    private static boolean checkSiemensConstants() {
        return MelodyComposer.TONE_C0 == 0
            && MelodyComposer.TONE_A0 == 9
            && MelodyComposer.TONE_H0 == 11
            && MelodyComposer.TONE_C1 == 12
            && MelodyComposer.TONE_A1 == 21
            && MelodyComposer.TONE_H3 == 47
            && MelodyComposer.TONE_C4 == 48
            && MelodyComposer.TONE_A4 == 57
            && MelodyComposer.TONE_PAUSE == 58
            && MelodyComposer.NO_TONE == 59
            && MelodyComposer.TONE_STOP == 60
            && MelodyComposer.TONE_REPEAT == 61
            && MelodyComposer.TONE_REPEV == 62
            && MelodyComposer.TONE_REPON == 63
            && MelodyComposer.TONE_MARK == 64
            && MelodyComposer.TONE_REPEAT_MARK == 65
            && MelodyComposer.TONE_REPEV_MARK == 66
            && MelodyComposer.TONE_REPON_MARK == 67
            && MelodyComposer.BPM == 60
            && MelodyComposer.TONELENGTH_1_1 == 0
            && MelodyComposer.TONELENGTH_1_2 == 1
            && MelodyComposer.TONELENGTH_1_4 == 2
            && MelodyComposer.TONELENGTH_1_8 == 3
            && MelodyComposer.TONELENGTH_1_16 == 4
            && MelodyComposer.TONELENGTH_1_32 == 5
            && MelodyComposer.TONELENGTH_1_64 == 6
            && MelodyComposer.TONELENGTH_DOTTED_1_1 == 7
            && MelodyComposer.TONELENGTH_DOTTED_1_64 == 13
            && MelodyComposer.maxLength() == 256
            && SoundEventType.EV_END == -1
            && SoundEventType.EV_LOOP == -2
            && SoundEventType.EV_PAUSE == -3
            && SoundEventType.EV_USER_0 == 0
            && SoundEventType.EV_USER_15 == 15;
    }

    private static boolean checkSiemensComposer() {
        MelodyComposer mc = new MelodyComposer();
        try {
            mc.setBPM(120);
            mc.appendNote(MelodyComposer.TONE_A1, MelodyComposer.TONELENGTH_1_4);
            mc.appendNote(MelodyComposer.TONE_PAUSE, MelodyComposer.TONELENGTH_1_8);
            mc.appendNote(MelodyComposer.TONE_C2, MelodyComposer.TONELENGTH_DOTTED_1_8);
        } catch (Exception e) {
            return false;
        }
        if (mc.length() != 3) {
            return false;
        }
        boolean invalidRejected = false;
        try {
            mc.appendNote(999, MelodyComposer.TONELENGTH_1_4);
        } catch (Exception e) {
            invalidRejected = true;
        }
        mc.resetMelody();
        if (mc.length() != 0) {
            return false;
        }
        // Verify maxLength() enforcement
        boolean overflowRejected = false;
        try {
            for (int i = 0; i <= MelodyComposer.maxLength(); i++) {
                mc.appendNote(MelodyComposer.TONE_C1, MelodyComposer.TONELENGTH_1_16);
            }
        } catch (Exception e) {
            overflowRejected = (mc.length() == MelodyComposer.maxLength());
        }
        Melody m = mc.getMelody();
        boolean isNativeMem = (m instanceof NativeMem);
        return invalidRejected && overflowRejected && isNativeMem;
    }

    protected void startApp() {
        try {
            if (phase == 0) {
                vodafoneValidationOk = checkVodafoneValidation() ? 1 : 0;
                siemensConstantsOk = checkSiemensConstants() ? 1 : 0;
                siemensComposerOk = checkSiemensComposer() ? 1 : 0;

                // Load valid WAV (without leading '/') and SMAF ATR/MTR resources
                wavSound = new Sound("audio/short_pcm.wav");
                Sound smafWave = new Sound("/audio/smaf_atr.mmf");
                smafMidiSound = new Sound("resource:///audio/smaf_mtr.mmf");
                if (wavSound.getSize() <= 44 || smafWave.getSize() <= 8
                        || smafMidiSound.getSize() <= 8 || wavSound.getUseTracks() != 1) {
                    failures++;
                }

                // Defensive copy test on Sound(byte[]): CNTI(13) + ATR(26) = 39 inner bytes.
                byte[] smafBytes = new byte[] {
                    'M', 'M', 'M', 'D', 0, 0, 0, 39,
                    'C', 'N', 'T', 'I', 0, 0, 0, 5, 0, 1, 0, 0, 0,
                    'A', 'T', 'R', 0, 0, 0, 0, 18, 0, 0, 0x11, 0, 2, 2,
                    'A', 'w', 'a', 1, 0, 0, 0, 4, 0x12, 0x34, 0x56, 0x78
                };
                Sound copiedSound = new Sound(smafBytes);
                for (int i = 0; i < smafBytes.length; i++) {
                    smafBytes[i] = 0;
                }
                if (copiedSound.getSize() != 47 || copiedSound.getUseTracks() != 1) {
                    failures++;
                }
                SoundPlayer sp = SoundPlayer.getPlayer();
                SoundTrack copyCheck = sp.getTrack(3);
                copyCheck.setSound(copiedSound);
                sp.disposeTrack(copyCheck);

                vodafonePoolOk = checkVodafonePool(sp) ? 1 : 0;
                vodafoneSyncOk = checkVodafoneControlsAndSync(sp) ? 1 : 0;

                // Start short WAV track with listener, test pause -> resume -> active playback
                activeTrack = sp.getTrack(0);
                activeTrack.setEventListener(this);
                activeTrack.setSound(wavSound);
                activeTrack.setVolume(64);
                activeTrack.play(1);
                activeTrack.pause();
                if (activeTrack.getState() != SoundTrack.PAUSED) {
                    failures++;
                }
                activeTrack.resume();
                vodafoneActiveState = activeTrack.getState();

                // Exercise Siemens Light & Vibrator (public constructors + static methods)
                new Light();
                new Vibrator();
                Light.setLightOn();
                Light.setLightOff();
                Vibrator.triggerVibrator(0);
                Vibrator.triggerVibrator(-5);
                Vibrator.triggerVibrator(250);
                Vibrator.startVibrator();
                Vibrator.stopVibrator();
                siemensFeedbackOk = 1;
                phase = 1;
                return;
            }

            if (phase == 1) {
                // Phase 1 -> 2: start endless-loop Vodafone track and verify kill() later
                SoundPlayer sp = SoundPlayer.getPlayer();
                if (activeTrack != null) {
                    sp.disposeTrack(activeTrack);
                    activeTrack = null;
                }
                loopTrack = sp.getTrack(2);
                loopTrack.setSound(wavSound);
                loopTrack.setVolume(127);
                loopTrack.play(0);
                phase = 2;
                return;
            }

            if (phase == 2) {
                // Phase 2 -> 3: kill Vodafone player and start Siemens MelodyComposer playback
                SoundPlayer sp = SoundPlayer.getPlayer();
                sp.kill();
                vodafoneLoopKilledOk = (loopTrack.getState() == SoundTrack.NO_DATA
                    && loopTrack.getSound() == null) ? 1 : 0;
                sp.disposePlayer();

                int[] notes = new int[] {
                    MelodyComposer.TONE_MARK, 0,
                    MelodyComposer.TONE_A1, MelodyComposer.TONELENGTH_1_4,
                    MelodyComposer.TONE_E2, MelodyComposer.TONELENGTH_1_8,
                    MelodyComposer.TONE_REPON_MARK, 1
                };
                MelodyComposer mc = new MelodyComposer(notes, 120);
                mc.getMelody().play();
                phase = 3;
                return;
            }

            if (phase == 3) {
                // Phase 3 -> 4: stop Siemens Melody and start endless-loop Siemens Melody
                Melody.stop();
                phase = 4;
                return;
            }

            if (phase == 4) {
                MelodyComposer loopMc = new MelodyComposer();
                loopMc.setBPM(120);
                loopMc.appendNote(MelodyComposer.TONE_C2, MelodyComposer.TONELENGTH_1_8);
                loopMc.appendNote(MelodyComposer.TONE_REPEV, 0);
                loopMc.getMelody().play();
                phase = 5;
                return;
            }

            if (phase == 5) {
                Melody.stop();
                phase = 6;
            }
        } catch (Throwable t) {
            failures++;
        }
    }

    protected void pauseApp() {
    }

    protected void destroyApp(boolean unconditional) {
    }
}
