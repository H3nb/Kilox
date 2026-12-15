// SPDX-License-Identifier: GPL-3.0-only
package com.nokia.mid.ui.gestures;

import com.nokia.mid.ui.NokiaGestureSink;
import com.nokia.mid.ui.NokiaTouchDispatcher;

/**
 * Pure-Java deterministic gesture recognizer driven by VM virtual timestamps.
 */
final class GestureRecognizer implements NokiaGestureSink {
    private static final int DRAG_SLOP_SQ = 16; // 4 px threshold
    private static final int FLICK_MIN_SPEED = 250; // px/sec
    private static final long FLICK_MAX_DURATION_MS = 500L;
    private static final int MAX_POINTERS = NokiaTouchDispatcher.MAX_POINTERS;

    private final Object[] containers = new Object[MAX_POINTERS];
    private final boolean[] active = new boolean[MAX_POINTERS];
    private final int[] startX = new int[MAX_POINTERS];
    private final int[] startY = new int[MAX_POINTERS];
    private final int[] lastX = new int[MAX_POINTERS];
    private final int[] lastY = new int[MAX_POINTERS];
    private final long[] startTimeMs = new long[MAX_POINTERS];
    private final boolean[] dragged = new boolean[MAX_POINTERS];
    private final boolean[] pinched = new boolean[MAX_POINTERS];
    private final int[] longPressTicks = new int[MAX_POINTERS];
    private final long[] nextLongPressMs = new long[MAX_POINTERS];

    private boolean pinching;
    private int pinchPointerA = -1;
    private int pinchPointerB = -1;
    private int pinchStartX;
    private int pinchStartY;
    private int pinchStartDist;
    private int pinchLastDist;
    private int pinchLastCenterX;
    private int pinchLastCenterY;

    GestureRecognizer() {
        for (int i = 0; i < MAX_POINTERS; i++) {
            this.nextLongPressMs[i] = -1L;
        }
    }

    public void onPointer(Object container, int pointerId, int state, int x, int y, long timeMs) {
        if (pointerId < 0 || pointerId >= MAX_POINTERS) {
            return;
        }
        GestureContainerEntry entry = GestureRegistrationManager.findEntry(container);
        if (entry == null || entry.listener == null) {
            updateRawPointer(pointerId, state, x, y, timeMs);
            return;
        }
        if (state == 1) {
            // POINTER_PRESSED
            this.containers[pointerId] = container;
            this.active[pointerId] = true;
            this.startX[pointerId] = x;
            this.startY[pointerId] = y;
            this.lastX[pointerId] = x;
            this.lastY[pointerId] = y;
            this.startTimeMs[pointerId] = timeMs;
            this.dragged[pointerId] = false;
            this.pinched[pointerId] = false;
            this.longPressTicks[pointerId] = 0;
            this.nextLongPressMs[pointerId] = -1L;

            dispatchZones(
                container,
                entry,
                x,
                y,
                GestureInteractiveZone.GESTURE_RECOGNITION_START,
                GestureEventImpl.basic(GestureInteractiveZone.GESTURE_RECOGNITION_START, x, y)
            );
            maybeStartPinch();
            if (!this.pinched[pointerId]) {
                armLongPress(pointerId, entry, x, y, timeMs);
            }
            rescheduleTimer();
            return;
        }
        if (state == 3) {
            // POINTER_DRAGGED
            if (!this.active[pointerId]) {
                return;
            }
            int dx = x - this.lastX[pointerId];
            int dy = y - this.lastY[pointerId];
            this.lastX[pointerId] = x;
            this.lastY[pointerId] = y;

            if (this.pinching && (pointerId == this.pinchPointerA || pointerId == this.pinchPointerB)) {
                int ax = this.lastX[this.pinchPointerA];
                int ay = this.lastY[this.pinchPointerA];
                int bx = this.lastX[this.pinchPointerB];
                int by = this.lastY[this.pinchPointerB];
                int dist = distance(ax, ay, bx, by);
                int centerX = (ax + bx) / 2;
                int centerY = (ay + by) / 2;
                int distChange = dist - this.pinchLastDist;
                int centerChangeX = centerX - this.pinchLastCenterX;
                int centerChangeY = centerY - this.pinchLastCenterY;
                this.pinchLastDist = dist;
                this.pinchLastCenterX = centerX;
                this.pinchLastCenterY = centerY;
                this.dragged[this.pinchPointerA] = true;
                this.dragged[this.pinchPointerB] = true;

                GestureEvent pinchEvent = GestureEventImpl.pinch(
                    this.pinchStartX,
                    this.pinchStartY,
                    this.pinchStartDist,
                    dist,
                    distChange,
                    centerX,
                    centerY,
                    centerChangeX,
                    centerChangeY
                );
                dispatchZones(
                    container,
                    entry,
                    this.pinchStartX,
                    this.pinchStartY,
                    GestureInteractiveZone.GESTURE_PINCH,
                    pinchEvent
                );
                return;
            }

            if (this.pinched[pointerId]) {
                return;
            }

            int totalDx = x - this.startX[pointerId];
            int totalDy = y - this.startY[pointerId];
            if (!this.dragged[pointerId] && (totalDx * totalDx + totalDy * totalDy) >= DRAG_SLOP_SQ) {
                this.dragged[pointerId] = true;
                this.nextLongPressMs[pointerId] = -1L;
                rescheduleTimer();
                dx = totalDx;
                dy = totalDy;
            }
            if (this.dragged[pointerId]) {
                GestureEvent dragEvent = GestureEventImpl.drag(
                    GestureInteractiveZone.GESTURE_DRAG,
                    this.startX[pointerId],
                    this.startY[pointerId],
                    dx,
                    dy
                );
                dispatchZones(
                    container,
                    entry,
                    this.startX[pointerId],
                    this.startY[pointerId],
                    GestureInteractiveZone.GESTURE_DRAG,
                    dragEvent
                );
            }
            return;
        }
        if (state == 2) {
            // POINTER_RELEASED
            if (!this.active[pointerId]) {
                return;
            }
            int sx = this.startX[pointerId];
            int sy = this.startY[pointerId];
            int dx = x - this.lastX[pointerId];
            int dy = y - this.lastY[pointerId];
            int totalDx = x - sx;
            int totalDy = y - sy;
            long dtMs = timeMs - this.startTimeMs[pointerId];
            boolean wasDragged = this.dragged[pointerId];
            boolean hadLongPress = this.longPressTicks[pointerId] > 0;
            boolean inActivePinch =
                this.pinching && (pointerId == this.pinchPointerA || pointerId == this.pinchPointerB);
            boolean wasPinchPointer = this.pinched[pointerId] || inActivePinch;

            this.containers[pointerId] = null;
            this.active[pointerId] = false;
            this.dragged[pointerId] = false;
            this.pinched[pointerId] = false;
            this.longPressTicks[pointerId] = 0;
            this.nextLongPressMs[pointerId] = -1L;
            if (inActivePinch) {
                this.pinching = false;
                this.pinchPointerA = -1;
                this.pinchPointerB = -1;
            }
            rescheduleTimer();

            if (!wasPinchPointer) {
                if (wasDragged) {
                    boolean flickPossible = dtMs > 0L && dtMs <= FLICK_MAX_DURATION_MS;
                    int speedX = flickPossible ? (int) ((totalDx * 1000L) / dtMs) : 0;
                    int speedY = flickPossible ? (int) ((totalDy * 1000L) / dtMs) : 0;
                    int speed = flickPossible
                        ? (int) Math.sqrt((double) speedX * (double) speedX + (double) speedY * (double) speedY)
                        : 0;
                    boolean isFlick = flickPossible && speed >= FLICK_MIN_SPEED;
                    float direction = isFlick ? approxAtan2((double) speedY, (double) speedX) : 0.0f;

                    GestureInteractiveZone[] zones = entry.snapshotZones();
                    for (int i = 0; i < zones.length; i++) {
                        GestureInteractiveZone zone = zones[i];
                        if (!zone.contains(sx, sy)) {
                            continue;
                        }
                        int mask = zone.getGestures();
                        if (isFlick && (mask & GestureInteractiveZone.GESTURE_FLICK) != 0) {
                            entry.listener.gestureAction(
                                container,
                                zone,
                                GestureEventImpl.flick(sx, sy, direction, speed, speedX, speedY)
                            );
                        } else if ((mask & GestureInteractiveZone.GESTURE_DROP) != 0) {
                            entry.listener.gestureAction(
                                container,
                                zone,
                                GestureEventImpl.drag(GestureInteractiveZone.GESTURE_DROP, sx, sy, dx, dy)
                            );
                        }
                    }
                } else if (!hadLongPress) {
                    GestureInteractiveZone[] zones = entry.snapshotZones();
                    for (int i = 0; i < zones.length; i++) {
                        GestureInteractiveZone zone = zones[i];
                        if (!zone.contains(sx, sy) || !zone.contains(x, y)) {
                            continue;
                        }
                        int mask = zone.getGestures();
                        int interval = zone.getLongPressTimeInterval();
                        if ((mask & GestureInteractiveZone.GESTURE_LONG_PRESS) != 0
                                && interval > 0
                                && dtMs >= (long) interval) {
                            entry.listener.gestureAction(
                                container,
                                zone,
                                GestureEventImpl.basic(GestureInteractiveZone.GESTURE_LONG_PRESS, sx, sy)
                            );
                        } else if ((mask & GestureInteractiveZone.GESTURE_TAP) != 0) {
                            entry.listener.gestureAction(
                                container,
                                zone,
                                GestureEventImpl.basic(GestureInteractiveZone.GESTURE_TAP, sx, sy)
                            );
                        }
                    }
                }
            }

            dispatchZones(
                container,
                entry,
                sx,
                sy,
                GestureInteractiveZone.GESTURE_RECOGNITION_END,
                GestureEventImpl.basic(GestureInteractiveZone.GESTURE_RECOGNITION_END, sx, sy)
            );
        }
    }

    public void onTick(long timeMs) {
        for (int p = 0; p < MAX_POINTERS; p++) {
            if (!this.active[p]
                    || this.dragged[p]
                    || this.pinched[p]
                    || this.nextLongPressMs[p] < 0L
                    || timeMs < this.nextLongPressMs[p]) {
                continue;
            }
            Object container = this.containers[p];
            GestureContainerEntry entry =
                container == null ? null : GestureRegistrationManager.findEntry(container);
            if (entry == null || entry.listener == null) {
                this.nextLongPressMs[p] = -1L;
                continue;
            }
            int sx = this.startX[p];
            int sy = this.startY[p];
            int lx = this.lastX[p];
            int ly = this.lastY[p];
            this.longPressTicks[p]++;
            int tickNum = this.longPressTicks[p];
            int repeatInterval = 0;
            GestureInteractiveZone[] zones = entry.snapshotZones();
            for (int i = 0; i < zones.length; i++) {
                GestureInteractiveZone zone = zones[i];
                if (!zone.contains(sx, sy) || !zone.contains(lx, ly)) {
                    continue;
                }
                int interval = zone.getLongPressTimeInterval();
                if (interval <= 0) {
                    continue;
                }
                int mask = zone.getGestures();
                if (tickNum == 1) {
                    if ((mask & GestureInteractiveZone.GESTURE_LONG_PRESS) != 0) {
                        entry.listener.gestureAction(
                            container,
                            zone,
                            GestureEventImpl.basic(GestureInteractiveZone.GESTURE_LONG_PRESS, sx, sy)
                        );
                    } else if ((mask & GestureInteractiveZone.GESTURE_LONG_PRESS_REPEATED) != 0) {
                        entry.listener.gestureAction(
                            container,
                            zone,
                            GestureEventImpl.basic(
                                GestureInteractiveZone.GESTURE_LONG_PRESS_REPEATED,
                                sx,
                                sy
                            )
                        );
                    }
                } else if ((mask & GestureInteractiveZone.GESTURE_LONG_PRESS_REPEATED) != 0) {
                    entry.listener.gestureAction(
                        container,
                        zone,
                        GestureEventImpl.basic(
                            GestureInteractiveZone.GESTURE_LONG_PRESS_REPEATED,
                            sx,
                            sy
                        )
                    );
                }
                if ((mask & GestureInteractiveZone.GESTURE_LONG_PRESS_REPEATED) != 0
                        && (repeatInterval == 0 || interval < repeatInterval)) {
                    repeatInterval = interval;
                }
            }
            if (repeatInterval > 0) {
                this.nextLongPressMs[p] =
                    this.startTimeMs[p] + (long) (tickNum + 1) * (long) repeatInterval;
            } else {
                this.nextLongPressMs[p] = -1L;
            }
        }
        rescheduleTimer();
    }

    private void armLongPress(
        int pointerId,
        GestureContainerEntry entry,
        int x,
        int y,
        long timeMs
    ) {
        int minInterval = 0;
        GestureInteractiveZone[] zones = entry.snapshotZones();
        int longMask =
            GestureInteractiveZone.GESTURE_LONG_PRESS
            | GestureInteractiveZone.GESTURE_LONG_PRESS_REPEATED;
        for (int i = 0; i < zones.length; i++) {
            GestureInteractiveZone zone = zones[i];
            if ((zone.getGestures() & longMask) == 0 || !zone.contains(x, y)) {
                continue;
            }
            int interval = zone.getLongPressTimeInterval();
            if (interval > 0 && (minInterval == 0 || interval < minInterval)) {
                minInterval = interval;
            }
        }
        this.nextLongPressMs[pointerId] = minInterval > 0 ? timeMs + (long) minInterval : -1L;
    }

    private void rescheduleTimer() {
        long earliest = -1L;
        for (int i = 0; i < MAX_POINTERS; i++) {
            long deadline = this.nextLongPressMs[i];
            if (this.active[i] && deadline >= 0L && (earliest < 0L || deadline < earliest)) {
                earliest = deadline;
            }
        }
        NokiaTouchDispatcher.nativeScheduleGestureTimer(earliest);
    }

    private void updateRawPointer(int pointerId, int state, int x, int y, long timeMs) {
        if (state == 1) {
            this.containers[pointerId] = null;
            this.active[pointerId] = true;
            this.startX[pointerId] = x;
            this.startY[pointerId] = y;
            this.lastX[pointerId] = x;
            this.lastY[pointerId] = y;
            this.startTimeMs[pointerId] = timeMs;
            this.dragged[pointerId] = false;
            this.pinched[pointerId] = false;
            this.longPressTicks[pointerId] = 0;
            this.nextLongPressMs[pointerId] = -1L;
        } else if (state == 3 && this.active[pointerId]) {
            this.lastX[pointerId] = x;
            this.lastY[pointerId] = y;
        } else if (state == 2) {
            this.containers[pointerId] = null;
            this.active[pointerId] = false;
            this.dragged[pointerId] = false;
            this.pinched[pointerId] = false;
            this.longPressTicks[pointerId] = 0;
            this.nextLongPressMs[pointerId] = -1L;
            rescheduleTimer();
        }
    }

    private void maybeStartPinch() {
        if (this.pinching) {
            return;
        }
        int first = -1;
        int second = -1;
        for (int i = 0; i < MAX_POINTERS; i++) {
            if (this.active[i]) {
                if (first < 0) {
                    first = i;
                } else {
                    second = i;
                    break;
                }
            }
        }
        if (first >= 0 && second >= 0) {
            this.pinching = true;
            this.pinchPointerA = first;
            this.pinchPointerB = second;
            this.pinched[first] = true;
            this.pinched[second] = true;
            this.nextLongPressMs[first] = -1L;
            this.nextLongPressMs[second] = -1L;
            int ax = this.lastX[first];
            int ay = this.lastY[first];
            int bx = this.lastX[second];
            int by = this.lastY[second];
            this.pinchStartX = (ax + bx) / 2;
            this.pinchStartY = (ay + by) / 2;
            this.pinchStartDist = distance(ax, ay, bx, by);
            this.pinchLastDist = this.pinchStartDist;
            this.pinchLastCenterX = this.pinchStartX;
            this.pinchLastCenterY = this.pinchStartY;
        }
    }

    private static void dispatchZones(
        Object container,
        GestureContainerEntry entry,
        int originX,
        int originY,
        int gestureFlag,
        GestureEvent event
    ) {
        GestureInteractiveZone[] zones = entry.snapshotZones();
        for (int i = 0; i < zones.length; i++) {
            GestureInteractiveZone zone = zones[i];
            if ((zone.getGestures() & gestureFlag) != 0 && zone.contains(originX, originY)) {
                entry.listener.gestureAction(container, zone, event);
            }
        }
    }

    private static int distance(int ax, int ay, int bx, int by) {
        double dx = (double) (bx - ax);
        double dy = (double) (by - ay);
        return (int) (Math.sqrt(dx * dx + dy * dy) + 0.5);
    }

    /**
     * Pure-CLDC atan2(y, x) approximation (accurate to < 0.005 rad) since CLDC 1.1
     * java.lang.Math omits atan2.
     */
    private static float approxAtan2(double y, double x) {
        if (x == 0.0 && y == 0.0) {
            return 0.0f;
        }
        double absY = y < 0.0 ? -y : y;
        double angle;
        if (x >= 0.0) {
            double r = (x - absY) / (x + absY);
            angle = 0.7853981633974483 - 0.7853981633974483 * r + (0.1963 * r * r - 0.1963) * r;
        } else {
            double r = (x + absY) / (absY - x);
            angle = 2.356194490192345 - 0.7853981633974483 * r + (0.1963 * r * r - 0.1963) * r;
        }
        return (float) (y < 0.0 ? -angle : angle);
    }
}
