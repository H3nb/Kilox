// SPDX-License-Identifier: GPL-3.0-only
import java.io.OutputStream;

public class CountingOutput extends OutputStream {
    private byte[] bytes;
    private byte[] sourceAlias;
    private int count;
    private int failAt;

    public CountingOutput(int failAfter) {
        super();
        bytes = new byte[16];
        failAt = failAfter;
    }

    public void observeSource(byte[] source) { sourceAlias = source; }
    public int used() { return count; }
    public int valueAt(int index) { return bytes[index] & 255; }

    public void write(int value) {
        if (count == failAt) {
            throw new RuntimeException();
        }
        bytes[count] = (byte) value;
        count = count + 1;
        if (sourceAlias != null && count == 1) {
            sourceAlias[2] = 99;
        }
    }
}
