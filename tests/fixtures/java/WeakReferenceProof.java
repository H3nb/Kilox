// SPDX-License-Identifier: GPL-3.0-only
import java.lang.ref.WeakReference;

class WeakNode {
    int value;
    WeakNode next;

    WeakNode(int value) {
        this.value = value;
    }
}

class RetainedWeakReference extends WeakReference {
    Object retained;

    RetainedWeakReference(Object referent, Object retained) {
        super(referent);
        this.retained = retained;
    }
}

public class WeakReferenceProof {
    static WeakReference liveReference;
    static WeakNode liveTarget;
    static int liveReady;
    static WeakReference clearedReference;
    static int clearedReady;

    public static int answer() {
        WeakNode strong = new WeakNode(7);
        WeakReference retained = new WeakReference(strong);
        if (retained.get() != strong) return 1;
        System.gc();
        if (retained.get() != strong) return 2;
        retained.clear();
        if (retained.get() != null) return 3;
        retained.clear();
        if (retained.get() != null) return 4;

        WeakNode first = new WeakNode(11);
        WeakNode second = new WeakNode(13);
        first.next = second;
        WeakReference firstReference = new WeakReference(first);
        WeakReference secondReference = new WeakReference(second);
        first = null;
        second = null;
        System.gc();
        if (firstReference.get() != null || secondReference.get() != null) return 5;

        WeakNode weakOnly = new WeakNode(17);
        WeakNode stronglyRetained = new WeakNode(19);
        RetainedWeakReference subclass = new RetainedWeakReference(weakOnly, stronglyRetained);
        weakOnly = null;
        stronglyRetained = null;
        System.gc();
        if (subclass.get() != null) return 6;
        if (subclass.retained == null || ((WeakNode) subclass.retained).value != 19) return 7;
        return 42;
    }

    public static int liveCheckpoint() {
        WeakNode target = new WeakNode(23);
        WeakNode retained = new WeakNode(29);
        liveTarget = target;
        liveReference = new RetainedWeakReference(target, retained);
        target = null;
        retained = null;
        System.gc();
        liveReady = 1;
        return verifyLive();
    }

    public static int clearedCheckpoint() {
        clearedReference = makeUnrootedReference();
        System.gc();
        clearedReady = 1;
        return verifyCleared();
    }

    private static WeakReference makeUnrootedReference() {
        WeakNode target = new WeakNode(31);
        return new WeakReference(target);
    }

    private static int verifyLive() {
        if (liveReference.get() != liveTarget) return 51;
        Object retained = ((RetainedWeakReference) liveReference).retained;
        if (retained == null || ((WeakNode) retained).value != 29) return 52;
        return 42;
    }

    private static int verifyCleared() {
        return clearedReference.get() == null ? 42 : 61;
    }
}
