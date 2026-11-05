// SPDX-License-Identifier: GPL-3.0-only
public class BundleRoot {
    private static BundleAction saved;

    public static int virtual() {
        BundleBase value = new BundleLeft();
        return value.value();
    }

    public static int privateAndSuper() {
        BundleLeft value = new BundleLeft();
        return value.privateAndSuper(3);
    }

    public static int hiddenFieldsAndStatics() {
        BundleLeft value = new BundleLeft();
        value.setBaseValue(11);
        value.mark(21);
        return value.baseValue() + value.value() + BundleBase.count + BundleLeft.count;
    }

    public static int interfaceCall() {
        BundleAction action = new BundleLeft();
        return action.act(4);
    }

    public static int interfaceJoin() {
        BundleAction action;
        if (saved == null) {
            action = new BundleLeft();
        } else {
            action = new BundleRight();
        }
        saved = action;
        accept(action);
        return saved.act(1);
    }

    public static int interfaceRight() {
        BundleAction action = new BundleRight();
        return action.act(2);
    }

    public static int interfaceLongVoid() {
        BundleAction action = new BundleLeft();
        long result = action.wide(0x123400005678L);
        action.mark(22);
        return (int) (result - 0x123400005678L) + action.act(1);
    }

    public static int guestException() {
        try {
            throwFault();
        } catch (BundleFault fault) {
            return fault.code();
        }
        return -1;
    }

    private static void throwFault() {
        throw new BundleFault();
    }

    public static int nullVirtual() {
        BundleBase value = null;
        try {
            return value.value();
        } catch (NullPointerException expected) {
            return 61;
        }
    }

    public static int nullInterface() {
        BundleAction value = null;
        try {
            return value.act(1);
        } catch (NullPointerException expected) {
            return 62;
        }
    }

    public static int process() {
        BundleLeft value = new BundleLeft();
        return 5 + value.rewrittenReceiver();
    }

    private static void accept(BundleAction action) {
        action.mark(18);
    }
}
