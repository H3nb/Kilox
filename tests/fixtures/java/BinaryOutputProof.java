// SPDX-License-Identifier: GPL-3.0-only
import java.io.ByteArrayInputStream;
import java.io.ByteArrayOutputStream;
import java.io.DataInputStream;
import java.io.DataOutput;
import java.io.DataOutputStream;
import java.io.IOException;
import java.io.UTFDataFormatException;

public final class BinaryOutputProof extends ByteArrayOutputStream {
    private int closePhase;
    private static ByteArrayOutputStream retained;
    private static int didClose;

    public void flush() {
        closePhase = 1;
    }

    public void close() throws IOException {
        closePhase = closePhase == 1 ? 2 : -1;
        super.close();
    }

    public static int answer() throws IOException {
        BinaryOutputProof sink = new BinaryOutputProof();
        DataOutputStream stream = new DataOutputStream(sink);
        DataOutput data = stream;
        data.writeBoolean(true);
        data.writeBoolean(false);
        data.writeByte(0x181);
        data.writeShort(0x80fe);
        data.writeChar(0xd800);
        retained = sink;
        data.writeInt(0x89abcdef);
        data.writeLong(0x8123456789abcdefL);
        data.writeFloat(-0.0F);
        DataInputStream raw = new DataInputStream(
            new ByteArrayInputStream(new byte[] {0x7f, (byte) 0x80, 0, 1}));
        data.writeFloat(raw.readFloat());
        data.writeDouble(1.5);
        data.writeChars("A\ud800");
        data.writeUTF("B\0\ud800");
        byte[] chunk = {7, 8, 9};
        data.write(chunk, 1, 2);
        data.write(chunk);
        data.write(0x1af);
        int size = sink.size();
        try {
            data.writeUTF(new String(new char[32768]));
            return -1;
        } catch (UTFDataFormatException expected) {
            if (sink.size() != size) return -2;
        }
        stream.close();
        if (sink.closePhase != 2) return -3;
        didClose = 1;
        try {
            stream.writeByte(33);
            return -4;
        } catch (IOException expected) {
            if (sink.size() != size) return -5;
        }

        DataInputStream input = new DataInputStream(new ByteArrayInputStream(sink.toByteArray()));
        if (!input.readBoolean() || input.readBoolean() || input.readByte() != -127
                || input.readShort() != -32514 || input.readChar() != '\ud800') return -6;
        if (input.readInt() != 0x89abcdef || input.readLong() != 0x8123456789abcdefL) return -7;
        if (!(1.0F / input.readFloat() < 0) || input.readInt() != 0x7fc00000
                || input.readDouble() != 1.5) return -8;
        if (input.readChar() != 'A' || input.readChar() != '\ud800'
                || !"B\0\ud800".equals(input.readUTF())) return -9;
        if (input.read() != 8 || input.read() != 9 || input.read() != 7
                || input.read() != 8 || input.read() != 9 || input.read() != 0xaf
                || input.read() != -1) return -10;
        return 42;
    }

    public static int observer() { return 17; }
}
