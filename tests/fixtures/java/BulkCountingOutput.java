// SPDX-License-Identifier: GPL-3.0-only
import java.io.IOException;

public final class BulkCountingOutput extends CountingOutput {
    private int bulkCalls;

    public BulkCountingOutput() { super(-1); }
    public int bulks() { return bulkCalls; }

    public void write(byte[] bytes, int offset, int length) throws IOException {
        bulkCalls = bulkCalls + 1;
        super.write(bytes, offset, length);
    }
}
