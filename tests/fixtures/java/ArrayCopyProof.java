// SPDX-License-Identifier: GPL-3.0-only
public final class ArrayCopyProof {
    private static int[] ints;
    private static int[] sourceInts;
    private static Object alias;
    private static byte[] bytes;
    private static int[] errors;

    private static void copy(Object from, int fromOffset, Object to, int toOffset, int length) {
        System.arraycopy(from, fromOffset, to, toOffset, length);
    }

    public static int shiftRight() {
        ints = new int[] {1, 2, 3, 4};
        alias = ints;
        copy(alias, 0, ints, 1, 3);
        return ints[3];
    }

    public static int shiftLeft() {
        ints = new int[] {1, 2, 3, 4};
        copy(ints, 1, ints, 0, 3);
        return ints[0];
    }

    public static int distinctInts() {
        sourceInts = new int[] {11, 22, 33};
        ints = new int[] {1, 2, 3, 4};
        copy(sourceInts, 1, ints, 1, 2);
        return ints[2];
    }

    public static int distinctBytes() {
        bytes = new byte[3];
        byte[] from = new byte[] {(byte) 128, (byte) 255, 127};
        copy(from, 0, bytes, 0, 3);
        return bytes[0];
    }

    public static int overlapBytes() {
        bytes = new byte[] {(byte) 128, (byte) 255, 127, 0};
        copy(bytes, 0, bytes, 1, 3);
        copy(bytes, 1, bytes, 0, 3);
        return bytes[1];
    }

    public static int wideDispatch() {
        ints = new int[1];
        ArrayCopyReceiver receiver = new ArrayCopyReceiver();
        ArrayCopyDispatch contract = receiver;
        int first = contract.mix(ints, 1, 2, 5L, 3, 4, 6, 7);
        return first + receiver.mix(ints, 7, 6, 5L, 4, 3, 2, 1);
    }

    private static int failure(Object from, int fromOffset, Object to, int toOffset, int length) {
        try {
            copy(from, fromOffset, to, toOffset, length);
            return 0;
        } catch (NullPointerException error) {
            return 1;
        } catch (ArrayStoreException error) {
            return 2;
        } catch (IndexOutOfBoundsException error) {
            return 3;
        }
    }

    public static int failures() {
        sourceInts = new int[] {1, 2};
        ints = new int[] {9, 8};
        byte[] wrong = new byte[2];
        Object ordinary = new ArrayCopyProof();
        errors = new int[12];
        errors[0] = failure(null, -1, ints, -1, -1);
        errors[1] = failure(ordinary, -1, null, -1, -1);
        errors[2] = failure(sourceInts, 0, wrong, 0, 0);
        errors[3] = failure(ordinary, -1, ints, -1, -1);
        errors[4] = failure(sourceInts, -1, ordinary, -1, -1);
        errors[5] = failure(sourceInts, -1, ints, 0, 1);
        errors[6] = failure(sourceInts, 0, ints, -1, 1);
        errors[7] = failure(sourceInts, 0, ints, 0, -1);
        errors[8] = failure(sourceInts, 1, ints, 1, 2);
        int huge = 32767;
        huge = huge * huge;
        huge = huge + huge;
        errors[9] = failure(sourceInts, huge, ints, 0, huge);
        errors[10] = failure(sourceInts, 2, ints, 2, 0);
        errors[11] = failure(ints, 0, ints, 0, 0);
        return errors.length;
    }

    private static int afterFault(int result) {
        return result;
    }

    public static int caughtCopy() {
        ints = new int[] {9, 8};
        try {
            copy(new byte[2], 0, ints, 0, 1);
            return 0;
        } catch (ArrayStoreException error) {
            return afterFault(2);
        }
    }
}
