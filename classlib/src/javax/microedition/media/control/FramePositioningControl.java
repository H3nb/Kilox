// SPDX-License-Identifier: GPL-3.0-only
package javax.microedition.media.control;

import javax.microedition.media.Control;

/** Clean-room JSR-135 FramePositioningControl interface. */
public interface FramePositioningControl extends Control {
    int seek(int frameNumber);
    int skip(int framesToSkip);
    long mapFrameToTime(int frameNumber);
    int mapTimeToFrame(long mediaTime);
}
