// SPDX-License-Identifier: GPL-3.0-only
package java.io;

public class DataOutputStream extends OutputStream implements DataOutput {
    protected OutputStream out;

    public DataOutputStream(OutputStream out) { this.out = out; }

    public void write(int value) throws IOException { out.write(value); }
    public void write(byte[] src, int offset, int length) throws IOException {
        out.write(src, offset, length);
    }
    public void flush() throws IOException { out.flush(); }
    public void close() throws IOException {
        flush();
        out.close();
    }

    public final void writeBoolean(boolean value) throws IOException { out.write(value ? 1 : 0); }
    public final void writeByte(int value) throws IOException { out.write(value & 255); }
    public final void writeShort(int value) throws IOException {
        out.write((value >>> 8) & 255);
        out.write(value & 255);
    }
    public final void writeChar(int value) throws IOException { writeShort(value); }
    public final void writeInt(int value) throws IOException {
        writeShort(value >>> 16);
        writeShort(value);
    }
    public final void writeLong(long value) throws IOException {
        writeInt((int) (value >>> 32));
        writeInt((int) value);
    }
    public final void writeFloat(float value) throws IOException { writeInt(Float.floatToIntBits(value)); }
    public final void writeDouble(double value) throws IOException { writeLong(Double.doubleToLongBits(value)); }

    public final void writeChars(String value) throws IOException {
        for (int i = 0; i < value.length(); i++) writeChar(value.charAt(i));
    }

    public final void writeUTF(String value) throws IOException {
        int length = 0;
        for (int i = 0; i < value.length(); i++) {
            int unit = value.charAt(i);
            length += unit != 0 && unit < 0x80 ? 1 : unit < 0x800 ? 2 : 3;
            if (length > 65535) throw new UTFDataFormatException();
        }
        byte[] bytes = new byte[length + 2];
        bytes[0] = (byte) (length >>> 8);
        bytes[1] = (byte) length;
        int pos = 2;
        for (int i = 0; i < value.length(); i++) {
            int unit = value.charAt(i);
            if (unit != 0 && unit < 0x80) {
                bytes[pos++] = (byte) unit;
                continue;
            }
            if (unit < 0x800) {
                bytes[pos++] = (byte) (0xc0 | (unit >>> 6));
            } else {
                bytes[pos++] = (byte) (0xe0 | (unit >>> 12));
                bytes[pos++] = (byte) (0x80 | ((unit >>> 6) & 0x3f));
            }
            bytes[pos++] = (byte) (0x80 | (unit & 0x3f));
        }
        out.write(bytes);
    }
}
