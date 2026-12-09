// SPDX-License-Identifier: GPL-3.0-only
package javax.microedition.io.file;

import java.util.Enumeration;
import java.util.Vector;

/**
 * Clean-room JSR-75 FileSystemRegistry backed by Kilox's optional VirtualFileSystem.
 */
public class FileSystemRegistry {
    private static final Vector LISTENERS = new Vector();

    private FileSystemRegistry() {
    }

    public static boolean addFileSystemListener(FileSystemListener listener) {
        if (listener == null) {
            throw new NullPointerException();
        }
        if (!nativeIsSupported()) {
            return false;
        }
        synchronized (LISTENERS) {
            if (!LISTENERS.contains(listener)) {
                LISTENERS.addElement(listener);
            }
        }
        return true;
    }

    public static boolean removeFileSystemListener(FileSystemListener listener) {
        if (listener == null) {
            throw new NullPointerException();
        }
        if (!nativeIsSupported()) {
            return false;
        }
        synchronized (LISTENERS) {
            return LISTENERS.removeElement(listener);
        }
    }

    public static Enumeration listRoots() {
        String[] roots = nativeListRoots();
        Vector list = new Vector(roots != null ? roots.length : 0);
        if (roots != null) {
            for (int i = 0; i < roots.length; i++) {
                if (roots[i] != null) {
                    list.addElement(roots[i]);
                }
            }
        }
        return list.elements();
    }

    private static native boolean nativeIsSupported();

    private static native String[] nativeListRoots();
}
