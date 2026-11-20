// SPDX-License-Identifier: GPL-3.0-only
public final class ConstructorUnwindProof {
    public static Object escaped;
    public static Object catchAlias;
    public static int caught;

    public static int droppedAfterSuperThrow() {
        escaped = null;
        catchAlias = null;
        caught = 0;
        try {
            new DroppedAfterSuperThrow();
            return -1;
        } catch (RuntimeException expected) {
            caught = 1;
            pauseWork();
            return escaped == null && catchAlias == null ? 42 : -2;
        }
    }

    public static int publishedAfterSuperThrow() {
        escaped = null;
        catchAlias = null;
        caught = 0;
        try {
            new PublishedAfterSuperThrow();
            return -1;
        } catch (RuntimeException expected) {
            caught = 2;
            catchAlias = escaped;
            pauseWork();
            PublishedAfterSuperThrow saved =
                    (PublishedAfterSuperThrow) catchAlias;
            return saved != null && saved.value() == 23 ? 42 : -2;
        }
    }

    public static int nestedSuperThrowsAfterPublication() {
        escaped = null;
        catchAlias = null;
        caught = 0;
        try {
            new NestedLeaf();
            return -1;
        } catch (RuntimeException expected) {
            caught = 3;
            catchAlias = escaped;
            pauseWork();
            NestedLeaf saved = (NestedLeaf) catchAlias;
            return saved != null && saved.value() == 31
                    && saved.leafValue == 0 ? 42 : -2;
        }
    }

    public static int superArgumentThrowsBeforeInitialization() {
        escaped = null;
        catchAlias = null;
        caught = 0;
        try {
            new ArgumentReceiver();
            return -1;
        } catch (RuntimeException expected) {
            caught = 4;
            pauseWork();
            return escaped == null && catchAlias == null ? 42 : -2;
        }
    }

    static int failArgument() {
        throw new RuntimeException();
    }

    private static void pauseWork() {
        int remaining = 12;
        while (remaining > 0) {
            remaining--;
        }
    }
}

class DroppedAfterSuperThrow {
    DroppedAfterSuperThrow() {
        super();
        throw new RuntimeException();
    }
}

class PublishedAfterSuperThrow {
    private int marker;

    PublishedAfterSuperThrow() {
        super();
        marker = 23;
        ConstructorUnwindProof.escaped = this;
        throw new RuntimeException();
    }

    int value() {
        return marker;
    }
}

class PublishingConstructorBase {
    int marker;

    PublishingConstructorBase() {
        super();
        marker = 31;
        ConstructorUnwindProof.escaped = this;
        throw new RuntimeException();
    }
}

class NestedMiddle extends PublishingConstructorBase {
    int middleValue;

    NestedMiddle() {
        super();
        middleValue = 7;
    }
}

class NestedLeaf extends NestedMiddle {
    int leafValue;

    NestedLeaf() {
        super();
        leafValue = 11;
    }

    int value() {
        return marker + middleValue + leafValue;
    }
}

class ArgumentBase {
    ArgumentBase(int ignored) {
        super();
    }
}

class ArgumentReceiver extends ArgumentBase {
    ArgumentReceiver() {
        super(ConstructorUnwindProof.failArgument());
    }
}
