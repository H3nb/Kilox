// SPDX-License-Identifier: MPL-2.0
package javax.microedition.io.file;

/**
 * Clean-room JSR-75 FileSystemListener interface.
 */
public interface FileSystemListener {
    int ROOT_ADDED = 0;
    int ROOT_REMOVED = 1;

    void rootChanged(int state, String rootName);
}
