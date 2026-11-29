// SPDX-License-Identifier: GPL-3.0-only
package javax.microedition.media.control;

import javax.microedition.media.MediaException;

/** Clean-room JSR-135 MMAPI VideoControl interface. */
public interface VideoControl extends GUIControl {
    int USE_DIRECT_VIDEO = 1;

    Object initDisplayMode(int mode, Object arg);
    void setDisplayLocation(int x, int y);
    int getDisplayX();
    int getDisplayY();
    void setVisible(boolean visible);
    void setDisplaySize(int width, int height) throws MediaException;
    void setDisplayFullScreen(boolean fullScreenMode) throws MediaException;
    int getSourceWidth();
    int getSourceHeight();
    int getDisplayWidth();
    int getDisplayHeight();
    byte[] getSnapshot(String imageType) throws MediaException;
}
