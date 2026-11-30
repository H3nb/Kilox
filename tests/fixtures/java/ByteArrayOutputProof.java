// SPDX-License-Identifier: GPL-3.0-only
import java.io.ByteArrayOutputStream;
import java.io.IOException;
import java.io.OutputStream;

public final class ByteArrayOutputProof {
    private static ExposedByteArrayOutput retained;
    private static byte[] oldBuffer;
    private static byte[] sharedBuffer;
    private static byte[] copied;
    private static CountingOutput retainedSink;
    private static byte[] paddingOne;
    private static byte[] paddingTwo;
    private static byte[] paddingThree;
    private static ExposedByteArrayOutput pressureOutput;
    private static byte[] pressureOldBuffer;
    private static byte[] pressureCopy;
    private int callbackResult;
    private int launchMarker;

    public ByteArrayOutputProof() { super(); launchMarker = 42; }
    public static int checkpointGate() { return 42; }

    public void aliasesCallback() throws IOException {
        callbackResult = aliasesAndCopies();
    }

    public void fieldsCallback() {
        callbackResult = fieldsBetweenUpdates();
    }

    public void rawCountCallback() {
        callbackResult = rawCountAndReset();
    }

    public void dispatchCallback() throws IOException {
        callbackResult = inheritedAndOverriddenWrites();
    }

    public void defaultWriteCallback() throws IOException {
        callbackResult = defaultWriteReadsEachCurrentSourceByte();
    }

    public void partialFailureCallback() throws IOException {
        callbackResult = partialGuestFailure();
    }

    public void argumentFaultsCallback() {
        callbackResult = argumentFaultsAreAtomic();
    }

    public void overlapCallback() {
        callbackResult = selfBufferRanges();
    }

    public void pressureCallback() {
        callbackResult = pressureAndRetainedAliases();
    }

    public static int aliasesAndCopies() throws IOException {
        ExposedByteArrayOutput output = new ExposedByteArrayOutput(4);
        byte[] original = output.backing();
        output.write(10);
        output.write(-1);
        copied = output.toByteArray();
        output.write(new byte[] {30, 40}, 0, 2);
        if (output.backing() != original || output.used() != 4
                || copied == original || copied.length != 2 || copied[1] != -1) {
            return 0;
        }
        output.write(50);
        if (output.backing() == original || output.used() != 5
                || original[0] != 10 || original[3] != 40 || copied[0] != 10) {
            return 0;
        }
        byte[] grown = output.backing();
        output.reset();
        byte[] empty = output.toByteArray();
        if (output.backing() != grown || output.used() != 0 || empty.length != 0
                || empty == output.toByteArray()) {
            return 0;
        }
        sharedBuffer = new byte[] {1, 2, 3, 4, 5, 6};
        output.replaceFields(sharedBuffer, 2);
        output.write(9);
        if (output.backing() != sharedBuffer || sharedBuffer[2] != 9 || output.used() != 3) {
            return 0;
        }
        oldBuffer = original;
        retained = output;
        if (checkpointGate() != 42) { return 0; }
        retained.write(11);
        return retained.backing() == sharedBuffer && retained.used() == 4
                && sharedBuffer[3] == 11 && oldBuffer[3] == 40 && copied[0] == 10 ? 42 : 0;
    }

    public static int fieldsBetweenUpdates() {
        ExposedByteArrayOutput output = new ExposedByteArrayOutput(4);
        output.write(new byte[] {1, 2, 3}, 0, 3);
        retained = output;
        output.replaceFields(new byte[1], 0);
        return output.size() == 0 && output.backing().length == 1 ? 42 : 0;
    }

    public static int rawCountAndReset() {
        ExposedByteArrayOutput output = new ExposedByteArrayOutput(1);
        output.replaceFields(null, -7);
        retained = output;
        if (checkpointGate() != 42 || output.size() != -7) { return 0; }
        output.reset();
        return output.size() == 0 && output.backing() == null ? 42 : 0;
    }

    public static int textUsesTheWrittenPrefixAndDefaultEncoding() {
        ExposedByteArrayOutput output = new ExposedByteArrayOutput(8);
        output.write(new byte[] {7, (byte) 0xe9, 9}, 1, 1);
        output.backing()[1] = (byte) 'x';
        Object asObject = output;
        String result = output.toString();
        if (result.length() != 1) { return result.length(); }
        if (result.charAt(0) != '\u00e9') { return -result.charAt(0); }
        if (!result.equals(asObject.toString())) { return -1; }
        output.reset();
        return output.toString().length() == 0 ? 42 : 0;
    }

    public static int inheritedAndOverriddenWrites() throws IOException {
        ExposedByteArrayOutput output = new ExposedByteArrayOutput();
        if (output.backing().length != 32) { return 0; }
        OutputStream base = output;
        int singles = output.singles();
        base.write(263);
        if (output.singles() != singles + 1 || output.backing()[0] != 7) { return 0; }
        int bulks = output.bulks();
        base.write(new byte[] {8, 9});
        if (output.bulks() != bulks + 1 || output.size() != 3
                || output.backing()[1] != 8 || output.backing()[2] != 9) {
            return 0;
        }
        BulkCountingOutput overridden = new BulkCountingOutput();
        OutputStream sink = overridden;
        sink.write(new byte[] {1, 2, 3});
        return overridden.bulks() == 1 && overridden.used() == 3
                && overridden.valueAt(2) == 3 ? 42 : 0;
    }

    public static int defaultWriteReadsEachCurrentSourceByte() throws IOException {
        CountingOutput output = new CountingOutput(-1);
        byte[] source = new byte[] {7, 8, 9};
        output.observeSource(source);
        retainedSink = output;
        OutputStream base = output;
        base.write(source, 0, 3);
        return output.used() == 3 && output.valueAt(0) == 7 && output.valueAt(1) == 8
                && output.valueAt(2) == 99 && source[2] == 99 ? 42 : 0;
    }

    public static int partialGuestFailure() throws IOException {
        CountingOutput output = new CountingOutput(2);
        retainedSink = output;
        OutputStream base = output;
        try {
            base.write(new byte[] {1, 2, 3, 4}, 0, 4);
            return 0;
        } catch (RuntimeException expected) {
            return output.used() == 2 && output.valueAt(0) == 1
                    && output.valueAt(1) == 2 ? 42 : 0;
        }
    }

    public static int argumentFaultsAreAtomic() {
        ExposedByteArrayOutput output = new ExposedByteArrayOutput(4);
        output.write(5);
        byte[] before = output.backing();
        try { new ByteArrayOutputStream(-1); return 0; }
        catch (IllegalArgumentException expected) { }
        try { output.write(null, 0, 1); return 0; }
        catch (NullPointerException expected) { }
        try { output.write(new byte[1], -1, 1); return 0; }
        catch (IndexOutOfBoundsException expected) { }
        try { output.write(new byte[1], 0, 2); return 0; }
        catch (IndexOutOfBoundsException expected) { }
        return output.backing() == before && output.size() == 1 && before[0] == 5 ? 42 : 0;
    }

    public static int selfBufferRanges() {
        ExposedByteArrayOutput output = new ExposedByteArrayOutput(0);
        byte[] first = new byte[] {1, 2, 3, 4, 5, 6, 7, 8};
        output.replaceFields(first, 3);
        output.write(first, 2, 4);
        if (output.backing() != first || output.size() != 7
                || first[3] != 3 || first[4] != 4 || first[5] != 5 || first[6] != 6) {
            return 0;
        }
        byte[] second = new byte[] {1, 2, 3, 4, 5};
        output.replaceFields(second, 4);
        output.write(second, 1, 4);
        byte[] replacement = output.backing();
        return replacement != second && output.size() == 8 && second[4] == 5
                && replacement[4] == 2 && replacement[7] == 5 ? 42 : 0;
    }

    public static int bufferLimit() {
        return growFullBuffer(1048576);
    }

    public static int aggregateLimit() {
        paddingOne = new byte[1048576];
        paddingTwo = new byte[1048576];
        paddingThree = new byte[1048576];
        return growFullBuffer(524288);
    }

    private static int growFullBuffer(int capacity) {
        retained = new ExposedByteArrayOutput(capacity);
        oldBuffer = retained.backing();
        oldBuffer[0] = 7;
        oldBuffer[capacity - 1] = 8;
        retained.replaceFields(oldBuffer, capacity);
        retained.write(9);
        return -1;
    }

    public static int pressureAndRetainedAliases() {
        retained = null;
        oldBuffer = null;
        sharedBuffer = null;
        copied = null;
        retainedSink = null;
        pressureOutput = null;
        pressureOldBuffer = null;
        pressureCopy = null;
        ExposedByteArrayOutput output = new ExposedByteArrayOutput(1);
        output.write(7);
        pressureOldBuffer = output.backing();
        pressureCopy = output.toByteArray();
        output.write(8);
        pressureOutput = output;
        for (int i = 0; i < 80; i++) {
            byte[] dead = new byte[1];
            dead[0] = (byte) i;
        }
        if (checkpointGate() != 42) { return 0; }
        return pressureOutput.used() == 2 && pressureOldBuffer.length == 1
                && pressureOldBuffer[0] == 7 && pressureCopy.length == 1
                && pressureCopy[0] == 7 && pressureOutput.backing() != pressureOldBuffer
                && pressureOutput.backing()[0] == 7 && pressureOutput.backing()[1] == 8
                ? 42 : 0;
    }
}
