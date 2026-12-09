// SPDX-License-Identifier: GPL-3.0-only
package javax.microedition.io;

import java.io.IOException;

/** Compile-time stub matching Kilox VM's built-in javax.microedition.io.Connector. */
public class Connector {
    public static final int READ = 1;
    public static final int WRITE = 2;
    public static final int READ_WRITE = 3;

    public static Connection open(String name) throws IOException {
        throw new IOException();
    }

    public static Connection open(String name, int mode) throws IOException {
        throw new IOException();
    }

    public static Connection open(String name, int mode, boolean timeouts) throws IOException {
        throw new IOException();
    }
}
