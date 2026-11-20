// SPDX-License-Identifier: GPL-3.0-only
package java.io;

// Compile-only CLDC 1.1 declaration; never package this class.
public class InputStreamReader extends Reader {
    public InputStreamReader(InputStream input) {}
    public int read() throws IOException { return 0; }
    public int read(char[] destination, int offset, int length) throws IOException { return 0; }
    public void close() throws IOException {}
}
