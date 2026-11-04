/* SPDX-License-Identifier: GPL-3.0-only */
public final class LongSchedulerProof {
    private static volatile int publicationReady;
    private static volatile long publicationValue;

    public LongSchedulerProof() {
    }

    public static int reader() {
        while (publicationReady == 0) {
        }
        return publicationValue == 0x1122334455667788L ? 41 : 99;
    }

    public static int publisher() {
        publicationValue = 0x1122334455667788L;
        publicationReady = 1;
        long local = publicationValue;
        int count = 0;
        while (count < 100) {
            count++;
        }
        return (int) (local - publicationValue);
    }

    public static int busy() {
        int count = 0;
        while (count < 200) {
            count++;
        }
        return 0;
    }
}
