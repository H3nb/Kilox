// SPDX-License-Identifier: GPL-3.0-only
import com.nokia.mid.ui.frameanimator.FrameAnimator;
import com.nokia.mid.ui.frameanimator.FrameAnimatorListener;
import javax.microedition.lcdui.Display;
import javax.microedition.midlet.MIDlet;

public final class NokiaUi16FrameAnimatorProbe extends MIDlet implements FrameAnimatorListener {
    public static int validationOk;
    public static int concurrencyOk;
    public static int unregisteredCountAfterCleanup;

    public static int callbackCount;
    public static int animatorRefMatched;
    public static int lastX;
    public static int lastY;
    public static int lastDelta;
    public static int lastDeltaX;
    public static int lastDeltaY;
    public static int lastFrameFlag;
    public static int maxDeltaYSeen;
    public static int firstPositiveDeltaY;
    public static int lastPositiveDeltaY;
    public static int monotonicViolation;

    private Display display;
    private NokiaUi16FrameAnimatorCanvas canvas;
    private FrameAnimator primary;
    private boolean initialized;
    private int trackAxis;
    private int prevX;
    private int prevY;

    protected void startApp() {
        if (!this.initialized) {
            this.initialized = true;
            this.display = Display.getDisplay(this);
            this.canvas = new NokiaUi16FrameAnimatorCanvas(this);
            runValidationAndConcurrencyChecks();
            this.display.setCurrent(this.canvas);
        }
    }

    protected void pauseApp() {}

    protected void destroyApp(boolean unconditional) {}

    private void runValidationAndConcurrencyChecks() {
        FrameAnimator a0 = FrameAnimator.createInstance();
        int checks = 0;
        if (a0 != null && !a0.isRegistered() && FrameAnimator.getNumRegisteredFrameAnimators() == 0) {
            checks++;
        }
        try {
            a0.drag(1, 2);
        } catch (IllegalStateException expected) {
            checks++;
        }
        try {
            a0.kineticScroll(100, FrameAnimator.FRAME_ANIMATOR_VERTICAL,
                FrameAnimator.FRAME_ANIMATOR_FRICTION_LOW, 0.0f);
        } catch (IllegalStateException expected) {
            checks++;
        }
        try {
            a0.stop();
        } catch (IllegalStateException expected) {
            checks++;
        }
        try {
            a0.register(0, 0, (short) 0, (short) 0, null);
        } catch (NullPointerException expected) {
            checks++;
        }
        try {
            a0.register(0, 0, (short) -1, (short) 0, this);
        } catch (IllegalArgumentException expected) {
            checks++;
        }
        try {
            a0.register(0, 0, (short) 0, (short) -1, this);
        } catch (IllegalArgumentException expected) {
            checks++;
        }

        // Fill up to FRAME_ANIMATOR_MAX_CONCURRENT (4).
        FrameAnimator[] pool = new FrameAnimator[FrameAnimator.FRAME_ANIMATOR_MAX_CONCURRENT];
        pool[0] = a0;
        boolean allRegistered = a0.register(10, 20, (short) 30, (short) 0, this);
        boolean dupRejected = !a0.register(10, 20, (short) 30, (short) 0, this);
        for (int i = 1; i < pool.length; i++) {
            pool[i] = FrameAnimator.createInstance();
            allRegistered = allRegistered && pool[i].register(0, 0, (short) 0, (short) 0, this);
        }
        FrameAnimator overflow = FrameAnimator.createInstance();
        boolean overflowRejected = !overflow.register(0, 0, (short) 0, (short) 0, this);
        int atCapacity = FrameAnimator.getNumRegisteredFrameAnimators();

        for (int i = 1; i < pool.length; i++) {
            pool[i].unregister();
        }
        unregisteredCountAfterCleanup = FrameAnimator.getNumRegisteredFrameAnimators();
        if (allRegistered && dupRejected && overflowRejected
            && atCapacity == FrameAnimator.FRAME_ANIMATOR_MAX_CONCURRENT
            && a0.isRegistered() && !pool[1].isRegistered()
            && unregisteredCountAfterCleanup == 1) {
            concurrencyOk = 1;
        }

        // Parameter validation for kineticScroll on registered animator.
        try {
            a0.kineticScroll(-10, FrameAnimator.FRAME_ANIMATOR_VERTICAL,
                FrameAnimator.FRAME_ANIMATOR_FRICTION_LOW, 0.0f);
        } catch (IllegalArgumentException expected) {
            checks++;
        }
        try {
            a0.kineticScroll(100, 99, FrameAnimator.FRAME_ANIMATOR_FRICTION_LOW, 0.0f);
        } catch (IllegalArgumentException expected) {
            checks++;
        }
        try {
            a0.kineticScroll(100, FrameAnimator.FRAME_ANIMATOR_VERTICAL, 99, 0.0f);
        } catch (IllegalArgumentException expected) {
            checks++;
        }
        try {
            a0.kineticScroll(100, FrameAnimator.FRAME_ANIMATOR_FREE_ANGLE,
                FrameAnimator.FRAME_ANIMATOR_FRICTION_LOW, Float.NaN);
        } catch (IllegalArgumentException expected) {
            checks++;
        }
        if (checks == 11) {
            validationOk = 1;
        }
        this.primary = a0;
    }

    private void resetMetrics(int axis) {
        callbackCount = 0;
        animatorRefMatched = 0;
        lastDelta = -1;
        lastDeltaX = 0;
        lastDeltaY = 0;
        lastFrameFlag = 0;
        maxDeltaYSeen = 0;
        firstPositiveDeltaY = 0;
        lastPositiveDeltaY = 0;
        monotonicViolation = 0;
        this.trackAxis = axis;
        this.prevX = lastX;
        this.prevY = lastY;
    }

    public void animate(
        FrameAnimator animator,
        int x,
        int y,
        short delta,
        short deltaX,
        short deltaY,
        boolean lastFrame
    ) {
        callbackCount++;
        if (animator == this.primary) {
            animatorRefMatched = 1;
        }
        if (this.trackAxis == 1) {
            if (x != this.prevX || y < this.prevY) {
                monotonicViolation = 1;
            }
        } else if (this.trackAxis == 2) {
            if (y != this.prevY || x < this.prevX) {
                monotonicViolation = 1;
            }
        } else if (this.trackAxis == 3) {
            if (x < this.prevX || y < this.prevY) {
                monotonicViolation = 1;
            }
        }
        if (deltaY > 0) {
            if (firstPositiveDeltaY == 0) {
                firstPositiveDeltaY = deltaY;
            }
            lastPositiveDeltaY = deltaY;
            if (deltaY > maxDeltaYSeen) {
                maxDeltaYSeen = deltaY;
            }
        }
        this.prevX = x;
        this.prevY = y;
        lastX = x;
        lastY = y;
        lastDelta = delta;
        lastDeltaX = deltaX;
        lastDeltaY = deltaY;
        lastFrameFlag = lastFrame ? 1 : 0;
    }

    void handleKey(int keyCode) {
        if (keyCode == 49) {
            resetMetrics(0);
            this.primary.drag(45, 70);
        } else if (keyCode == 50) {
            resetMetrics(1);
            this.primary.kineticScroll(
                600,
                FrameAnimator.FRAME_ANIMATOR_VERTICAL,
                FrameAnimator.FRAME_ANIMATOR_FRICTION_MEDIUM,
                0.0f
            );
        } else if (keyCode == 51) {
            resetMetrics(2);
            this.primary.kineticScroll(
                800,
                FrameAnimator.FRAME_ANIMATOR_HORIZONTAL,
                FrameAnimator.FRAME_ANIMATOR_FRICTION_LOW,
                0.0f
            );
        } else if (keyCode == 52) {
            this.primary.stop();
        } else if (keyCode == 53) {
            resetMetrics(3);
            this.primary.kineticScroll(
                700,
                FrameAnimator.FRAME_ANIMATOR_FREE_ANGLE,
                FrameAnimator.FRAME_ANIMATOR_FRICTION_MEDIUM,
                0.7853982f
            );
        }
    }
}
