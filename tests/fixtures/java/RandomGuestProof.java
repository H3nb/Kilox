// SPDX-License-Identifier: GPL-3.0-only
import java.util.Random;

public final class RandomGuestProof {
    private static final long CLOCK_SEED = 0x123456789abL;

    static int seedCalls;
    static int ready;
    static int release;
    static Random shared;
    static int nextLockReady;
    static int nextCallerStarted;
    static int nextCallerCompleted;
    static int seedLockReady;
    static int seedCallerStarted;
    static int seedCallerCompleted;
    static Random retained;

    private RandomGuestProof() {
    }

    public static int seededMethods() {
        Random random = new Random(0L);
        if (random.nextInt() != -1155484576) {
            return 0;
        }
        if (random.nextInt() != -723955400) {
            return 0;
        }
        random.setSeed(0L);
        if (random.nextInt() != -1155484576) {
            return 0;
        }

        random = new Random(0L);
        if (random.nextLong() != -4962768465676381896L) {
            return 0;
        }
        if (random.nextInt() != 1033096058) {
            return 0;
        }

        random = new Random(0L);
        if (random.nextInt(1) != 0 || random.nextInt() != -723955400) {
            return 0;
        }
        float nextFloat = random.nextFloat();
        double nextDouble = random.nextDouble();
        return nextFloat >= 0.0f && nextFloat < 1.0f
                && nextDouble >= 0.0 && nextDouble < 1.0 ? 1 : 0;
    }

    public static int boundContract() {
        Random random = new Random(0L);
        int value = random.nextInt(7);
        if (value < 0 || value >= 7) {
            return 0;
        }
        try {
            random.nextInt(0);
            return 0;
        } catch (IllegalArgumentException expected) {
            return 1;
        }
    }

    public static int randomArrayType() {
        Random[] values = new Random[1];
        values[0] = new Random(0L);
        return values[0].nextInt() == -1155484576 ? 1 : 0;
    }

    public static int virtualDispatch() {
        seedCalls = 0;
        ScriptedRandom random = new ScriptedRandom();
        if (seedCalls != 1 || random.nextInt() != 3201) {
            return 0;
        }
        if (random.nextInt(7) != 1) {
            return 0;
        }
        if (random.nextFloat() != 2403.0f / 16777216.0f) {
            return 0;
        }
        double expectedDouble = ((((long) 2604) << 27) + 2705) / (double) (1L << 53);
        if (random.nextDouble() != expectedDouble) {
            return 0;
        }
        long expectedLong = (((long) 3206) << 32) + 3207;
        if (random.nextLong() != expectedLong) {
            return 0;
        }
        random.setSeed(99L);
        return seedCalls == 2 && random.draws == 7 ? 1 : 0;
    }

    public static int noArgUsesGuestClock() {
        Random implicit = new Random();
        Random explicit = new Random(CLOCK_SEED);
        return implicit.nextInt() == explicit.nextInt() ? 1 : 0;
    }

    public static int randomMonitorHolder() {
        Random random = new Random(0L);
        shared = random;
        synchronized (random) {
            nextLockReady = 1;
            while (nextCallerStarted == 0) {
            }
            if (nextCallerCompleted != 0) {
                return 0;
            }
        }
        while (nextCallerCompleted == 0) {
        }
        synchronized (random) {
            seedLockReady = 1;
            while (seedCallerStarted == 0) {
            }
            if (seedCallerCompleted != 0) {
                return 0;
            }
        }
        return 1;
    }

    public static int randomMonitorCaller() {
        while (nextLockReady == 0) {
        }
        nextCallerStarted = 1;
        shared.nextInt();
        nextCallerCompleted = 1;
        while (seedLockReady == 0) {
        }
        seedCallerStarted = 1;
        shared.setSeed(0L);
        seedCallerCompleted = 1;
        return 1;
    }

    public static int observer() {
        return 0;
    }

    public static int randomWorker() {
        retained = new Random(0L);
        retained.nextInt();
        ready = 1;
        while (release == 0) {
        }
        return retained.nextInt();
    }

    public static int randomReleaser() {
        while (ready == 0) {
        }
        release = 1;
        return 0;
    }

    private static final class ScriptedRandom extends Random {
        int draws;

        ScriptedRandom() {
            super(123L);
        }

        public void setSeed(long seed) {
            seedCalls++;
        }

        protected int next(int bits) {
            draws++;
            return bits * 100 + draws;
        }
    }
}
