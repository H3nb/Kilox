// SPDX-License-Identifier: GPL-3.0-only
package audio;

import java.io.DataInputStream;
import java.io.DataOutputStream;
import java.io.IOException;
import java.io.InputStream;
import java.io.OutputStream;
import java.util.Enumeration;
import java.util.Vector;
import javax.microedition.io.ConnectionNotFoundException;
import javax.microedition.io.Connector;
import javax.microedition.io.file.ConnectionClosedException;
import javax.microedition.io.file.FileConnection;
import javax.microedition.io.file.FileSystemListener;
import javax.microedition.io.file.FileSystemRegistry;
import javax.microedition.io.file.IllegalModeException;
import javax.microedition.midlet.MIDlet;

/**
 * Clean-room JSR-75 FileConnection probe verifying security, modes, URL escaping,
 * streaming I/O, wildcard listing, directory navigation, quotas, and default-deny.
 */
public final class FileConnectionProbe extends MIDlet implements FileSystemListener {
    static int defaultDenyOk;
    static int propsAndPermsOk;
    static int rootsAndListenersOk;
    static int ioLifecycleOk;
    static int modesAndClosedOk;
    static int securityAndHostileOk;
    static int readOnlyRootOk;
    static int shorthandStreamsOk;
    static int failures;

    public void rootChanged(int state, String rootName) {
    }

    private boolean runDefaultDenyChecks() {
        if (System.getProperty("microedition.io.file.FileConnection.version") != null) {
            return false;
        }
        if (System.getProperty("file.separator") != null) {
            return false;
        }
        if (System.getProperty("fileconn.dir.photos") != null) {
            return false;
        }
        if (FileSystemRegistry.listRoots().hasMoreElements()) {
            return false;
        }
        if (FileSystemRegistry.addFileSystemListener(this)) {
            return false;
        }
        if (checkPermission("javax.microedition.io.Connector.file.read") != 0
                || checkPermission("javax.microedition.io.Connector.file.write") != 0) {
            return false;
        }
        boolean cnf = false;
        try {
            Connector.open("file:///c/");
        } catch (ConnectionNotFoundException e) {
            cnf = true;
        } catch (IOException ignored) {
        }
        return cnf;
    }

    private boolean checkPropsAndPerms() {
        if (!"1.0".equals(System.getProperty("microedition.io.file.FileConnection.version"))) {
            return false;
        }
        if (!"/".equals(System.getProperty("file.separator"))) {
            return false;
        }
        if (!"file:///c/Photos/".equals(System.getProperty("fileconn.dir.photos"))) {
            return false;
        }
        if (!"file:///e/".equals(System.getProperty("fileconn.dir.memorycard"))) {
            return false;
        }
        return checkPermission("javax.microedition.io.Connector.file.read") == 1
            && checkPermission("javax.microedition.io.Connector.file.write") == 1;
    }

    private boolean checkRootsAndListeners() {
        Enumeration e = FileSystemRegistry.listRoots();
        Vector roots = new Vector();
        while (e.hasMoreElements()) {
            roots.addElement(e.nextElement());
        }
        if (roots.size() < 2
                || !"c/".equals(roots.elementAt(0))
                || !"e/".equals(roots.elementAt(1))) {
            return false;
        }
        boolean added = FileSystemRegistry.addFileSystemListener(this);
        boolean removed = FileSystemRegistry.removeFileSystemListener(this);
        boolean removedAgain = FileSystemRegistry.removeFileSystemListener(this);
        return added && removed && !removedAgain;
    }

    private boolean checkIoLifecycle() throws IOException {
        FileConnection dir = (FileConnection) Connector.open("file:///c/My%20Saves/");
        try {
            if (dir.exists()) {
                return false;
            }
            dir.mkdir();
            if (!dir.exists() || !dir.isDirectory()) {
                return false;
            }
            if (!"/c/".equals(dir.getPath())
                    || !"My Saves/".equals(dir.getName())
                    || !"file:///c/My%20Saves/".equals(dir.getURL())) {
                return false;
            }
        } finally {
            dir.close();
        }

        // Open using unescaped spaces & verify escaped getURL() + unescaped getPath()/getName()
        FileConnection fc = (FileConnection) Connector.open("file:///c/My Saves/slot 1.dat");
        try {
            if (fc.exists()) {
                return false;
            }
            fc.create();
            if (!fc.exists() || fc.isDirectory() || !fc.canRead() || !fc.canWrite()) {
                return false;
            }
            if (!"/c/My Saves/".equals(fc.getPath())
                    || !"slot 1.dat".equals(fc.getName())
                    || !"file:///c/My%20Saves/slot%201.dat".equals(fc.getURL())) {
                return false;
            }

            // Write initial 10 bytes
            OutputStream out = fc.openOutputStream();
            // Second concurrent OutputStream must throw IOException
            boolean secondOutRejected = false;
            try {
                fc.openOutputStream();
            } catch (IOException e) {
                secondOutRejected = true;
            }
            if (!secondOutRejected) {
                out.close();
                return false;
            }
            out.write("0123456789".getBytes());
            out.flush();
            out.close();
            if (fc.fileSize() != 10L) {
                return false;
            }

            // In-place overwrite at offset 3 without truncating tail
            OutputStream patch = fc.openOutputStream(3L);
            patch.write("ABC".getBytes());
            patch.close();
            if (fc.fileSize() != 10L) {
                return false;
            }

            // Append beyond EOF
            OutputStream append = fc.openOutputStream(999L);
            append.write((int) '!');
            append.close();
            if (fc.fileSize() != 11L) {
                return false;
            }

            // Read back & verify single concurrent InputStream rule
            InputStream in = fc.openInputStream();
            boolean secondInRejected = false;
            try {
                fc.openInputStream();
            } catch (IOException e) {
                secondInRejected = true;
            }
            byte[] buf = new byte[16];
            int n = in.read(buf, 0, buf.length);
            in.close();
            if (!secondInRejected || n != 11 || !"012ABC6789!".equals(new String(buf, 0, n))) {
                return false;
            }

            // Truncate to 6 bytes -> "012ABC"
            fc.truncate(6L);
            if (fc.fileSize() != 6L) {
                return false;
            }

            // Hidden flag + wildcard listing
            fc.setHidden(true);
            if (!fc.isHidden()) {
                return false;
            }

            FileConnection parent = (FileConnection) Connector.open("file:///c/My%20Saves/");
            try {
                if (parent.list().hasMoreElements()) {
                    return false;
                }
                Enumeration all = parent.list("*.dat", true);
                if (!all.hasMoreElements() || !"slot 1.dat".equals(all.nextElement())
                        || all.hasMoreElements()) {
                    return false;
                }
                if (parent.directorySize(true) != 6L) {
                    return false;
                }
            } finally {
                parent.close();
            }

            // Rename within same directory
            fc.rename("slot2.dat");
            if (!"slot2.dat".equals(fc.getName()) || fc.fileSize() != 6L) {
                return false;
            }
            if (fc.totalSize() <= 0L || fc.usedSize() < 6L || fc.availableSize() <= 0L) {
                return false;
            }
        } finally {
            fc.close();
        }

        // setFileConnection navigation & root escape block
        FileConnection nav = (FileConnection) Connector.open("file:///c/My%20Saves/");
        try {
            // Non-empty directory delete must fail
            boolean nonEmptyDeleteRejected = false;
            try {
                nav.delete();
            } catch (IOException e) {
                nonEmptyDeleteRejected = true;
            }
            if (!nonEmptyDeleteRejected) {
                return false;
            }
            nav.setFileConnection("slot2.dat");
            if (!"slot2.dat".equals(nav.getName()) || nav.isDirectory()) {
                return false;
            }
            nav.close();

            FileConnection up = (FileConnection) Connector.open("file:///c/My%20Saves/");
            try {
                up.setFileConnection("..");
                if (!"c/".equals(up.getName()) || !"/".equals(up.getPath())) {
                    return false;
                }
                boolean rootEscapeRejected = false;
                try {
                    up.setFileConnection("..");
                } catch (IOException e) {
                    rootEscapeRejected = true;
                }
                if (!rootEscapeRejected) {
                    return false;
                }
            } finally {
                up.close();
            }
        } finally {
            if (nav.isOpen()) {
                nav.close();
            }
        }
        return true;
    }

    private boolean checkModesAndClosed() throws IOException {
        FileConnection ro = (FileConnection) Connector.open(
            "file:///c/My%20Saves/slot2.dat",
            Connector.READ
        );
        boolean readBlocksWrite = false;
        try {
            ro.delete();
        } catch (IllegalModeException e) {
            readBlocksWrite = true;
        }
        ro.close();
        boolean closedBlocksExists = false;
        try {
            ro.exists();
        } catch (ConnectionClosedException e) {
            closedBlocksExists = true;
        }

        FileConnection wo = (FileConnection) Connector.open(
            "file:///c/My%20Saves/slot2.dat",
            Connector.WRITE
        );
        boolean writeBlocksRead = false;
        try {
            wo.exists();
        } catch (IllegalModeException e) {
            writeBlocksRead = true;
        }
        wo.close();
        return readBlocksWrite && closedBlocksExists && writeBlocksRead;
    }

    private boolean checkHostileUrls() {
        String[] bad = new String[] {
            "file:///c/../secret.txt",
            "file:///c/%2e%2e/secret.txt",
            "file://evil.host/c/file.txt",
            "file:///c/ads:stream",
            "file:///c/sub\\file.txt"
        };
        for (int i = 0; i < bad.length; i++) {
            boolean rejected = false;
            try {
                Connector.open(bad[i]);
            } catch (IllegalArgumentException e) {
                rejected = true;
            } catch (IOException ignored) {
            }
            if (!rejected) {
                return false;
            }
        }
        return true;
    }

    private boolean checkReadOnlyRoot() {
        boolean deniedWrite = false;
        try {
            Connector.open("file:///ro/test.txt", Connector.READ_WRITE);
        } catch (SecurityException e) {
            deniedWrite = true;
        } catch (IOException ignored) {
        }
        boolean allowedRead = false;
        try {
            FileConnection ro = (FileConnection) Connector.open("file:///ro/", Connector.READ);
            allowedRead = ro.exists() && ro.isDirectory() && !ro.canWrite();
            ro.close();
        } catch (IOException ignored) {
        }
        return deniedWrite && allowedRead;
    }

    private boolean checkShorthandStreams() throws IOException {
        DataOutputStream dos = Connector.openDataOutputStream("file:///c/My%20Saves/slot2.dat");
        dos.writeInt(0x12345678);
        dos.close();
        DataInputStream dis = Connector.openDataInputStream("file:///c/My%20Saves/slot2.dat");
        int v = dis.readInt();
        dis.close();
        return v == 0x12345678;
    }

    protected void startApp() {
        try {
            if (System.getProperty("microedition.io.file.FileConnection.version") == null) {
                defaultDenyOk = runDefaultDenyChecks() ? 1 : 0;
                return;
            }
            propsAndPermsOk = checkPropsAndPerms() ? 1 : 0;
            rootsAndListenersOk = checkRootsAndListeners() ? 1 : 0;
            ioLifecycleOk = checkIoLifecycle() ? 1 : 0;
            modesAndClosedOk = checkModesAndClosed() ? 1 : 0;
            securityAndHostileOk = checkHostileUrls() ? 1 : 0;
            readOnlyRootOk = checkReadOnlyRoot() ? 1 : 0;
            shorthandStreamsOk = checkShorthandStreams() ? 1 : 0;
        } catch (Throwable t) {
            failures++;
        }
    }

    protected void pauseApp() {
    }

    protected void destroyApp(boolean unconditional) {
    }
}
