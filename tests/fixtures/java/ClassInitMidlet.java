// SPDX-License-Identifier: GPL-3.0-only
import javax.microedition.midlet.MIDlet;

public final class ClassInitMidlet extends MIDlet {
    private static int boot = 42;
    static int constructorSeen;
    static int verified;
    static Error firstFailure;
    static NoClassDefFoundError retryFailure;

    public ClassInitMidlet() {
        constructorSeen = boot;
    }

    protected void startApp() {
        if (constructorSeen != 42) return;
        Thread worker = new Thread(new InitReader());
        worker.start();
        while (InitLog.phase == 0) Thread.yield();
        if (InitChild.value() != 5) return;
        while (InitLog.result == 0) Thread.yield();
        if (InitLog.result != 5 || InitLog.order != 123) return;

        if (InitInterface.VALUE != 7 || InitLog.order != 1237) return;
        if (InitParentInterface.VALUE != 8 || InitLog.order != 12378) return;

        InitNewChild[] rows = new InitNewChild[1];
        if (rows.length != 1 || InitLog.initializedByNew != 0) return;
        rows[0] = new InitNewChild();
        if (rows[0] == null || InitLog.initializedByNew != 1) return;

        try {
            BrokenChild.touch();
            return;
        } catch (NoClassDefFoundError unexpected) {
            return;
        } catch (Error expected) {
            firstFailure = expected;
        }
        try {
            BrokenChild.touch();
            return;
        } catch (NoClassDefFoundError expected) {
            retryFailure = expected;
        }
        if (InitLog.failedAttempts == 1) verified = 1;
    }

    protected void pauseApp() {
        if (InitChild.value() != 5 || InitLog.order != 12378) return;
        try {
            BrokenChild.touch();
        } catch (NoClassDefFoundError expected) {
            if (InitLog.failedAttempts == 1) verified = 2;
        }
    }
    protected void destroyApp(boolean unconditional) {}
}

final class InitLog {
    public static int order, phase, result, initializedByNew, failedAttempts;
    public InitLog() {}
    public static int note(int value) {
        order = order * 10 + value;
        return value;
    }
}

final class InitReader implements Runnable {
    public InitReader() {}
    public void run() {
        InitLog.result = InitChild.value();
    }
}

class InitBase {
    public static int base = initialize();
    public InitBase() {}
    private static int initialize() {
        InitLog.note(1);
        if (InitChild.recursiveValue() != 0) return -10;
        InitLog.phase = 1;
        try {
            Thread.sleep(10L);
        } catch (InterruptedException unexpected) {
            return -20;
        }
        return InitLog.note(2);
    }
}

final class InitChild extends InitBase implements InitInterface {
    public static int child = InitLog.note(3);
    public InitChild() {}
    public static int recursiveValue() { return child; }
    public static int value() { return base + child; }
}

interface InitParentInterface {
    int VALUE = InitLog.note(8);
}

interface InitInterface extends InitParentInterface {
    int VALUE = InitLog.note(7);
}

class InitNewBase {
    static { InitLog.initializedByNew++; }
    public InitNewBase() {}
}

final class InitNewChild extends InitNewBase {
    public InitNewChild() {}
}

class BrokenBase {
    public static int value = fail();
    public BrokenBase() {}
    private static int fail() {
        InitLog.failedAttempts++;
        int zero = 0;
        return 1 / zero;
    }
}

final class BrokenChild extends BrokenBase {
    public BrokenChild() {}
    public static int touch() { return value; }
}
