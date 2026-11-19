// SPDX-License-Identifier: GPL-3.0-only
import java.io.ByteArrayOutputStream;

public final class ExposedByteArrayOutput extends ByteArrayOutputStream {
    private int singleCalls;
    private int bulkCalls;

    public ExposedByteArrayOutput() { super(); }
    public ExposedByteArrayOutput(int capacity) { super(capacity); }

    public byte[] backing() { return buf; }
    public int used() { return count; }
    public int singles() { return singleCalls; }
    public int bulks() { return bulkCalls; }

    public void replaceFields(byte[] replacement, int used) {
        buf = replacement;
        count = used;
    }

    public void write(int value) {
        singleCalls = singleCalls + 1;
        super.write(value);
    }

    public void write(byte[] bytes, int offset, int length) {
        bulkCalls = bulkCalls + 1;
        super.write(bytes, offset, length);
    }
}
