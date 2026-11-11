// SPDX-License-Identifier: GPL-3.0-only
import javax.microedition.lcdui.Graphics;
import javax.microedition.lcdui.Image;
import org.j2mevm.probe.SessionClock;

public final class ReferenceTypesProof {
    private static Object savedAlias;
    private static Object savedFailure;
    private static Object savedFailureAlias;
    private static Object firstFailure;
    private static Object secondFailure;
    private static Object savedImage;
    private static Object savedGraphics;
    private static int callbackResult;

    public static int nullCast() {
        Object none = keep(null);
        TypeDerived typed = (TypeDerived) none;
        return typed == null ? 0 : 1;
    }

    public static int nullInstanceof() {
        Object none = keep(null);
        return none instanceof TypeDerived ? 1 : 0;
    }

    public static int classInstanceof() {
        Object derived = keep(new TypeDerived());
        if (!(derived instanceof TypeDerived)) return 1;
        if (!(derived instanceof TypeBase)) return 2;

        Object base = keep(new TypeBase());
        if (!(base instanceof TypeBase)) return 3;
        if (base instanceof TypeDerived) return 4;

        Object unrelated = keep(new TypeOther());
        if (unrelated instanceof TypeBase) return 5;
        return 0;
    }

    public static int interfaceInstanceof() {
        Object derived = keep(new TypeDerived());
        if (!(derived instanceof TypeChild)) return 1;
        if (!(derived instanceof TypeRoot)) return 2;

        Object inherited = keep(new TypeBase());
        if (!(inherited instanceof TypeRoot)) return 3;
        if (inherited instanceof TypeChild) return 4;

        Object unrelated = keep(new TypeOther());
        if (unrelated instanceof TypeRoot) return 5;
        if (unrelated instanceof TypeChild) return 6;
        return 0;
    }

    public static int interfaceCastIdentity() {
        Object original = keep(new TypeDerived());
        Object alias = original;
        TypeChild child = (TypeChild) alias;
        TypeRoot parent = (TypeRoot) alias;
        return child == original && parent == original ? 0 : 1;
    }

    public static int subclassCastDispatch() {
        Object original = keep(new TypeDerived());
        Object alias = original;
        TypeBase narrowed = (TypeBase) alias;
        if (narrowed != original) return 1;
        return narrowed.value() == 42 ? 0 : 2;
    }

    public static int intArrayCastIdentity() {
        int[] original = new int[1];
        Object alias = keep(original);
        int[] narrowed = (int[]) alias;
        return narrowed == original ? 0 : 1;
    }

    public static int intArrayInstanceof() {
        Object value = keep(new int[1]);
        if (!(value instanceof int[])) return 1;
        if (value instanceof byte[]) return 2;
        return 0;
    }

    public static int primitiveArrayCastFailure() {
        Object value = keep(new int[1]);
        try {
            byte[] narrowed = (byte[]) value;
            return narrowed.length;
        } catch (ClassCastException failure) {
            savedFailure = failure;
            return 0;
        }
    }

    public static int caughtFailureRethrow() {
        Object unrelated = keep(new TypeOther());
        try {
            TypeDerived narrowed = (TypeDerived) unrelated;
            return narrowed.value();
        } catch (ClassCastException failure) {
            savedFailure = failure;
            savedFailureAlias = savedFailure;
            if (savedFailure != savedFailureAlias) return 1;
            try {
                throw (ClassCastException) savedFailureAlias;
            } catch (RuntimeException repeated) {
                return repeated == savedFailure ? 0 : 2;
            }
        }
    }

    public static int distinctCastFailures() {
        firstFailure = failedCast();
        secondFailure = failedCast();
        if (firstFailure == null || secondFailure == null) return 1;
        return firstFailure == secondFailure ? 2 : 0;
    }

    public static int suspendedCastFailure() {
        Object original = keep(new TypeDerived());
        Object alias = original;
        TypeBase narrowed = (TypeBase) alias;
        savedAlias = alias;

        SessionClock.delayNanos(10);

        if (original != alias || savedAlias != alias) return 1;
        if (narrowed.value() != 42) return 2;
        Object unrelated = keep(new TypeOther());
        try {
            TypeDerived impossible = (TypeDerived) unrelated;
            return impossible.value();
        } catch (ClassCastException failure) {
            savedFailure = failure;
            return 0;
        }
    }

    public void castTick(int value) {
        Object alias = keep(new TypeDerived());
        TypeBase narrowed = (TypeBase) alias;
        savedAlias = alias;

        SessionClock.delayNanos(10);

        callbackResult = narrowed.value() + value;
        try {
            TypeOther impossible = (TypeOther) alias;
            callbackResult = impossible == null ? -1 : -2;
        } catch (ClassCastException failure) {
            savedFailure = failure;
        }
    }

    public static int mixedImageGraphicsCasts() {
        Image image = Image.createImage(1, 1);
        Graphics graphics = image.getGraphics();
        savedImage = image;
        savedGraphics = graphics;

        Image narrowedImage = (Image) savedImage;
        Graphics narrowedGraphics = (Graphics) savedGraphics;
        if (narrowedImage != image || narrowedGraphics != graphics) return 1;
        if (!(savedImage instanceof Image)) return 2;
        if (savedImage instanceof Graphics) return 3;
        if (!(savedGraphics instanceof Graphics)) return 4;
        if (savedGraphics instanceof Image) return 5;
        if (narrowedImage.getWidth() != 1 || !narrowedImage.isMutable()) return 6;
        narrowedGraphics.setColor(0x123456);
        narrowedGraphics.fillRect(0, 0, 1, 1);
        return 0;
    }

    public static int uncaughtCastFailure() {
        TypeDerived narrowed = (TypeDerived) keep(new TypeOther());
        return narrowed.value();
    }

    private static Object keep(Object value) {
        return value;
    }

    private static Object failedCast() {
        Object unrelated = keep(new TypeOther());
        try {
            TypeDerived narrowed = (TypeDerived) unrelated;
            return narrowed;
        } catch (ClassCastException failure) {
            return failure;
        }
    }
}
