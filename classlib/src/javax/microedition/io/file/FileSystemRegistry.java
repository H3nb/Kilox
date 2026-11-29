// SPDX-License-Identifier: GPL-3.0-only
package javax.microedition.io.file;

import java.util.Enumeration;
import java.util.Vector;

/**
 * Clean-room JSR-75 FileSystemRegistry stub returning an empty root list.
 */
public class FileSystemRegistry {
    private FileSystemRegistry() {
    }

    public static boolean addFileSystemListener(FileSystemListener listener) {
        if (listener == null) {
            throw new NullPointerException();
        }
        return false;
    }

    public static boolean removeFileSystemListener(FileSystemListener listener) {
        if (listener == null) {
            throw new NullPointerException();
        }
        return false;
    }

    public static Enumeration listRoots() {
        return new Vector().elements();
    }
}
