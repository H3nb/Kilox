// SPDX-License-Identifier: GPL-3.0-only
package com.nokia.mid.ui.frameanimator;

public final class FrameAnimator {
    public static final int FRAME_ANIMATOR_MAX_CONCURRENT = 4;

    public static final int FRAME_ANIMATOR_VERTICAL = 0;
    public static final int FRAME_ANIMATOR_HORIZONTAL = 1;
    public static final int FRAME_ANIMATOR_FREE_ANGLE = 2;

    public static final int FRAME_ANIMATOR_FRICTION_LOW = 0;
    public static final int FRAME_ANIMATOR_FRICTION_MEDIUM = 1;
    public static final int FRAME_ANIMATOR_FRICTION_HIGH = 2;

    public static final int FRAME_ANIMATOR_UNLIMITED_FPS = 0;
    public static final int FRAME_ANIMATOR_LIMITED_FPS = 1;

    private static final long DEFAULT_FRAME_INTERVAL_MS = 33L;
    private static final long MIN_FRAME_INTERVAL_MS = 16L;

    private static final double DECEL_LOW = 400.0;
    private static final double DECEL_MEDIUM = 900.0;
    private static final double DECEL_HIGH = 1800.0;

    private static final FrameAnimator[] REGISTERED =
        new FrameAnimator[FRAME_ANIMATOR_MAX_CONCURRENT];
    private static int registeredCount;

    private boolean registered;
    private FrameAnimatorListener listener;
    private int currentX;
    private int currentY;
    private short maxFps;
    private short maxPps;
    private long frameIntervalMs;
    private long lastFrameMs;

    private boolean pendingDrag;
    private int dragTargetX;
    private int dragTargetY;

    private boolean kineticActive;
    private double posX;
    private double posY;
    private double dirX;
    private double dirY;
    private double speedPps;
    private double decelPps2;
    private long nextTickMs;

    private FrameAnimator() {
        this.frameIntervalMs = DEFAULT_FRAME_INTERVAL_MS;
        this.lastFrameMs = -1L;
        this.nextTickMs = -1L;
    }

    private static native long nativeNowMillis();
    private static native void nativeScheduleTick(long deadlineMs);

    public static FrameAnimator createInstance() {
        return new FrameAnimator();
    }

    public static int getNumRegisteredFrameAnimators() {
        return registeredCount;
    }

    public static boolean isLimitedFps() {
        return false;
    }

    public boolean isRegistered() {
        return this.registered;
    }

    public boolean register(
        int x,
        int y,
        short maxFps,
        short maxPps,
        FrameAnimatorListener listener
    ) {
        if (listener == null) {
            throw new NullPointerException();
        }
        if (maxFps < 0 || maxPps < 0) {
            throw new IllegalArgumentException();
        }
        if (this.registered || registeredCount >= FRAME_ANIMATOR_MAX_CONCURRENT) {
            return false;
        }
        REGISTERED[registeredCount++] = this;
        this.registered = true;
        this.listener = listener;
        this.currentX = x;
        this.currentY = y;
        this.posX = (double) x;
        this.posY = (double) y;
        this.maxFps = maxFps;
        this.maxPps = maxPps;
        if (maxFps > 0) {
            long interval = 1000L / (long) maxFps;
            this.frameIntervalMs =
                interval < MIN_FRAME_INTERVAL_MS ? MIN_FRAME_INTERVAL_MS : interval;
        } else {
            this.frameIntervalMs = DEFAULT_FRAME_INTERVAL_MS;
        }
        this.lastFrameMs = -1L;
        this.pendingDrag = false;
        this.kineticActive = false;
        this.speedPps = 0.0;
        this.nextTickMs = -1L;
        return true;
    }

    public void unregister() {
        if (!this.registered) {
            return;
        }
        for (int i = 0; i < registeredCount; i++) {
            if (REGISTERED[i] == this) {
                int last = registeredCount - 1;
                for (int j = i; j < last; j++) {
                    REGISTERED[j] = REGISTERED[j + 1];
                }
                REGISTERED[last] = null;
                registeredCount = last;
                break;
            }
        }
        this.registered = false;
        this.listener = null;
        this.pendingDrag = false;
        this.kineticActive = false;
        this.speedPps = 0.0;
        this.nextTickMs = -1L;
        rescheduleGlobalTick();
    }

    public void drag(int x, int y) {
        if (!this.registered) {
            throw new IllegalStateException();
        }
        this.kineticActive = false;
        this.speedPps = 0.0;
        this.pendingDrag = true;
        this.dragTargetX = x;
        this.dragTargetY = y;
        this.nextTickMs = nativeNowMillis();
        rescheduleGlobalTick();
    }

    public void kineticScroll(int speed, int direction, int friction, float angle) {
        if (!this.registered) {
            throw new IllegalStateException();
        }
        if (speed < 0) {
            throw new IllegalArgumentException();
        }
        double dx;
        double dy;
        if (direction == FRAME_ANIMATOR_VERTICAL) {
            dx = 0.0;
            dy = Math.sin((double) angle) < 0.0 ? -1.0 : 1.0;
        } else if (direction == FRAME_ANIMATOR_HORIZONTAL) {
            dx = Math.cos((double) angle) < 0.0 ? -1.0 : 1.0;
            dy = 0.0;
        } else if (direction == FRAME_ANIMATOR_FREE_ANGLE) {
            if (Float.isNaN(angle) || Float.isInfinite(angle)) {
                throw new IllegalArgumentException();
            }
            dx = Math.cos((double) angle);
            dy = Math.sin((double) angle);
        } else {
            throw new IllegalArgumentException();
        }
        double decel;
        if (friction == FRAME_ANIMATOR_FRICTION_LOW) {
            decel = DECEL_LOW;
        } else if (friction == FRAME_ANIMATOR_FRICTION_MEDIUM) {
            decel = DECEL_MEDIUM;
        } else if (friction == FRAME_ANIMATOR_FRICTION_HIGH) {
            decel = DECEL_HIGH;
        } else {
            throw new IllegalArgumentException();
        }

        double effectiveSpeed = (double) speed;
        if (this.maxPps > 0 && effectiveSpeed > (double) this.maxPps) {
            effectiveSpeed = (double) this.maxPps;
        }
        long nowMs = nativeNowMillis();
        this.pendingDrag = false;
        this.posX = (double) this.currentX;
        this.posY = (double) this.currentY;
        this.dirX = dx;
        this.dirY = dy;
        this.speedPps = effectiveSpeed;
        this.decelPps2 = decel;
        this.kineticActive = true;
        this.lastFrameMs = nowMs;
        this.nextTickMs = effectiveSpeed <= 0.0 ? nowMs : (nowMs + this.frameIntervalMs);
        rescheduleGlobalTick();
    }

    public void stop() {
        if (!this.registered) {
            throw new IllegalStateException();
        }
        boolean wasActive = this.kineticActive || this.pendingDrag;
        FrameAnimatorListener cb = this.listener;
        this.kineticActive = false;
        this.pendingDrag = false;
        this.speedPps = 0.0;
        this.nextTickMs = -1L;
        rescheduleGlobalTick();
        if (wasActive && cb != null) {
            long nowMs = nativeNowMillis();
            short dt = (this.lastFrameMs >= 0L && nowMs >= this.lastFrameMs)
                ? clampShort(nowMs - this.lastFrameMs)
                : (short) 0;
            this.lastFrameMs = nowMs;
            cb.animate(this, this.currentX, this.currentY, dt, (short) 0, (short) 0, true);
        }
    }

    static void dispatchTick(long nowMs) {
        int count = registeredCount;
        if (count == 0) {
            nativeScheduleTick(-1L);
            return;
        }
        FrameAnimator[] snapshot = new FrameAnimator[count];
        for (int i = 0; i < count; i++) {
            snapshot[i] = REGISTERED[i];
        }
        for (int i = 0; i < count; i++) {
            FrameAnimator anim = snapshot[i];
            if (anim != null && anim.registered && anim.nextTickMs >= 0L && anim.nextTickMs <= nowMs) {
                anim.stepTick(nowMs);
            }
        }
        rescheduleGlobalTick();
    }

    private void stepTick(long nowMs) {
        FrameAnimatorListener cb = this.listener;
        if (cb == null) {
            this.pendingDrag = false;
            this.kineticActive = false;
            this.nextTickMs = -1L;
            return;
        }
        if (this.pendingDrag) {
            int nx = this.dragTargetX;
            int ny = this.dragTargetY;
            short dx = clampShort((long) nx - (long) this.currentX);
            short dy = clampShort((long) ny - (long) this.currentY);
            short dt = (this.lastFrameMs >= 0L && nowMs >= this.lastFrameMs)
                ? clampShort(nowMs - this.lastFrameMs)
                : (short) 0;
            this.currentX = nx;
            this.currentY = ny;
            this.posX = (double) nx;
            this.posY = (double) ny;
            this.lastFrameMs = nowMs;
            this.pendingDrag = false;
            this.nextTickMs = -1L;
            cb.animate(this, nx, ny, dt, dx, dy, false);
            return;
        }
        if (this.kineticActive) {
            long dtMs = (this.lastFrameMs >= 0L && nowMs > this.lastFrameMs)
                ? (nowMs - this.lastFrameMs)
                : 0L;
            double dtSec = (double) dtMs / 1000.0;
            double v0 = this.speedPps;
            double v1 = v0 - this.decelPps2 * dtSec;
            boolean lastFrame;
            if (v0 <= 0.0 || v1 <= 0.0) {
                double actualDt = (v0 > 0.0 && this.decelPps2 > 0.0) ? (v0 / this.decelPps2) : 0.0;
                if (actualDt > dtSec) {
                    actualDt = dtSec;
                }
                double dist = 0.5 * v0 * actualDt;
                this.posX += this.dirX * dist;
                this.posY += this.dirY * dist;
                this.speedPps = 0.0;
                this.kineticActive = false;
                this.nextTickMs = -1L;
                lastFrame = true;
            } else {
                double dist = 0.5 * (v0 + v1) * dtSec;
                this.posX += this.dirX * dist;
                this.posY += this.dirY * dist;
                this.speedPps = v1;
                this.nextTickMs = nowMs + this.frameIntervalMs;
                lastFrame = false;
            }
            int nx = (int) Math.floor(this.posX + 0.5);
            int ny = (int) Math.floor(this.posY + 0.5);
            short dx = clampShort((long) nx - (long) this.currentX);
            short dy = clampShort((long) ny - (long) this.currentY);
            short dt = clampShort(dtMs);
            this.currentX = nx;
            this.currentY = ny;
            this.lastFrameMs = nowMs;
            cb.animate(this, nx, ny, dt, dx, dy, lastFrame);
            return;
        }
        this.nextTickMs = -1L;
    }

    private static void rescheduleGlobalTick() {
        long earliest = -1L;
        for (int i = 0; i < registeredCount; i++) {
            FrameAnimator anim = REGISTERED[i];
            if (anim != null && anim.registered && anim.nextTickMs >= 0L) {
                if (earliest < 0L || anim.nextTickMs < earliest) {
                    earliest = anim.nextTickMs;
                }
            }
        }
        nativeScheduleTick(earliest);
    }

    private static short clampShort(long value) {
        if (value > 32767L) {
            return (short) 32767;
        }
        if (value < -32768L) {
            return (short) -32768;
        }
        return (short) value;
    }
}
