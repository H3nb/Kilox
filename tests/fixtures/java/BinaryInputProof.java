// SPDX-License-Identifier: GPL-3.0-only
import java.io.ByteArrayInputStream;
import java.io.DataInput;
import java.io.DataInputStream;
import java.io.EOFException;
import java.io.IOException;
import java.io.InputStream;
import java.io.UTFDataFormatException;

public final class BinaryInputProof extends DataInputStream {
    private static DataInput retained;

    public BinaryInputProof(InputStream input) {
        super(input);
    }

    public long skip(long length) throws IOException {
        if (length == 1000L) throw new EOFException();
        return super.skip(length);
    }

    public static int answer() throws IOException {
        byte[] bytes = {
            2, (byte) 0x80, (byte) 0xfe, (byte) 0xdc, (byte) 0x80, 1,
            (byte) 0xd8, 0, (byte) 0x89, (byte) 0xab, (byte) 0xcd, (byte) 0xef,
            (byte) 0x81, 0x23, 0x45, 0x67, (byte) 0x89, (byte) 0xab, (byte) 0xcd, (byte) 0xef,
            (byte) 0x80, 0, 0, 0, 0x3f, (byte) 0xf0, 0, 0, 0, 0, 0, 0,
            23, (byte) 0xff,
            0, 7, 65, 0, (byte) 0xc0, (byte) 0x80, (byte) 0xed, (byte) 0xa0, (byte) 0x80,
            0, 1, 66
        };
        ByteArrayInputStream source = new ByteArrayInputStream(bytes);
        BinaryInputProof stream = new BinaryInputProof(source);
        DataInput data = stream;
        if (stream.in != source || !stream.markSupported() || stream.available() != bytes.length) return -1;
        stream.mark(1);
        if (!data.readBoolean()) return -2;
        stream.reset();
        if (!data.readBoolean() || data.readByte() != -128 || data.readUnsignedShort() != 0xfedc
                || data.readShort() != -32767 || data.readChar() != '\ud800') return -3;
        retained = data;
        if (data.readInt() != 0x89abcdef || data.readLong() != 0x8123456789abcdefL) return -4;
        if (!(1.0F / data.readFloat() < 0) || data.readDouble() != 1.0) return -5;
        if (data.skipBytes(-1) != 0 || data.skipBytes(1) != 1 || data.readUnsignedByte() != 255) return -6;
        if (!"A\0\0\ud800".equals(DataInputStream.readUTF(data)) || !"B".equals(data.readUTF())) return -7;
        if (stream.skip(Long.MAX_VALUE) != 0 || stream.read() != -1 || stream.available() != 0) return -8;
        if (new DataInputStream(stream).skipBytes(1000) != 0) return -12;
        stream.close();

        byte[] destination = {9, 9, 9};
        DataInput incomplete = new DataInputStream(new ByteArrayInputStream(new byte[] {7}));
        try {
            incomplete.readFully(destination, 1, 2);
            return -9;
        } catch (EOFException expected) {
            if (destination[0] != 9 || destination[1] != 7 || destination[2] != 9) return -10;
        }
        DataInput malformed = new DataInputStream(new ByteArrayInputStream(new byte[] {0, 1, (byte) 0xf0}));
        try {
            malformed.readUTF();
            return -11;
        } catch (UTFDataFormatException expected) {
            return 42;
        }
    }

    public static int observer() { return 17; }
}
