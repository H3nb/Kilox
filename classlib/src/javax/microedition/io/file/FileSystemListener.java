// SPDX-License-Identifier: GPL-3.0-only
package javax.microedition.io.file;

/**
 * Clean-room JSR-75 FileSystemListener interface.
 */
public interface FileSystemListener {
    int ROOT_ADDED = 0;
    int ROOT_REMOVED = 1;

    void rootChanged(int state, String rootName);
}
