// SPDX-License-Identifier: MPL-2.0
package javax.microedition.media.control;

import javax.microedition.media.Control;

/** Clean-room JSR-135 FramePositioningControl interface. */
public interface FramePositioningControl extends Control {
    int seek(int frameNumber);
    int skip(int framesToSkip);
    long mapFrameToTime(int frameNumber);
    int mapTimeToFrame(long mediaTime);
}
