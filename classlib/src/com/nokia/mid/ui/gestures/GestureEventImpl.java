// SPDX-License-Identifier: GPL-3.0-only
package com.nokia.mid.ui.gestures;

/**
 * Package-private concrete implementation of {@link GestureEvent}.
 */
final class GestureEventImpl implements GestureEvent {
    private final int type;
    private final int startX;
    private final int startY;
    private final int dragDistanceX;
    private final int dragDistanceY;
    private final float flickDirection;
    private final int flickSpeed;
    private final int flickSpeedX;
    private final int flickSpeedY;
    private final int pinchDistanceStarting;
    private final int pinchDistanceCurrent;
    private final int pinchDistanceChange;
    private final int pinchCenterX;
    private final int pinchCenterY;
    private final int pinchCenterChangeX;
    private final int pinchCenterChangeY;

    GestureEventImpl(
        int type,
        int startX,
        int startY,
        int dragDistanceX,
        int dragDistanceY,
        float flickDirection,
        int flickSpeed,
        int flickSpeedX,
        int flickSpeedY,
        int pinchDistanceStarting,
        int pinchDistanceCurrent,
        int pinchDistanceChange,
        int pinchCenterX,
        int pinchCenterY,
        int pinchCenterChangeX,
        int pinchCenterChangeY
    ) {
        this.type = type;
        this.startX = startX;
        this.startY = startY;
        this.dragDistanceX = dragDistanceX;
        this.dragDistanceY = dragDistanceY;
        this.flickDirection = flickDirection;
        this.flickSpeed = flickSpeed;
        this.flickSpeedX = flickSpeedX;
        this.flickSpeedY = flickSpeedY;
        this.pinchDistanceStarting = pinchDistanceStarting;
        this.pinchDistanceCurrent = pinchDistanceCurrent;
        this.pinchDistanceChange = pinchDistanceChange;
        this.pinchCenterX = pinchCenterX;
        this.pinchCenterY = pinchCenterY;
        this.pinchCenterChangeX = pinchCenterChangeX;
        this.pinchCenterChangeY = pinchCenterChangeY;
    }

    static GestureEventImpl basic(int type, int startX, int startY) {
        return new GestureEventImpl(type, startX, startY, 0, 0, 0.0f, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0);
    }

    static GestureEventImpl drag(int type, int startX, int startY, int dx, int dy) {
        return new GestureEventImpl(type, startX, startY, dx, dy, 0.0f, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0);
    }

    static GestureEventImpl flick(
        int startX,
        int startY,
        float direction,
        int speed,
        int speedX,
        int speedY
    ) {
        return new GestureEventImpl(
            GestureInteractiveZone.GESTURE_FLICK,
            startX,
            startY,
            0,
            0,
            direction,
            speed,
            speedX,
            speedY,
            0,
            0,
            0,
            0,
            0,
            0,
            0
        );
    }

    static GestureEventImpl pinch(
        int startX,
        int startY,
        int distStart,
        int distCurrent,
        int distChange,
        int centerX,
        int centerY,
        int centerChangeX,
        int centerChangeY
    ) {
        return new GestureEventImpl(
            GestureInteractiveZone.GESTURE_PINCH,
            startX,
            startY,
            0,
            0,
            0.0f,
            0,
            0,
            0,
            distStart,
            distCurrent,
            distChange,
            centerX,
            centerY,
            centerChangeX,
            centerChangeY
        );
    }

    public int getType() {
        return this.type;
    }

    public int getStartX() {
        return this.startX;
    }

    public int getStartY() {
        return this.startY;
    }

    public int getDragDistanceX() {
        requireDragOrDrop();
        return this.dragDistanceX;
    }

    public int getDragDistanceY() {
        requireDragOrDrop();
        return this.dragDistanceY;
    }

    public float getFlickDirection() {
        requireFlick();
        return this.flickDirection;
    }

    public int getFlickSpeed() {
        requireFlick();
        return this.flickSpeed;
    }

    public int getFlickSpeedX() {
        requireFlick();
        return this.flickSpeedX;
    }

    public int getFlickSpeedY() {
        requireFlick();
        return this.flickSpeedY;
    }

    public int getPinchDistanceStarting() {
        requirePinch();
        return this.pinchDistanceStarting;
    }

    public int getPinchDistanceCurrent() {
        requirePinch();
        return this.pinchDistanceCurrent;
    }

    public int getPinchDistanceChange() {
        requirePinch();
        return this.pinchDistanceChange;
    }

    public int getPinchCenterX() {
        requirePinch();
        return this.pinchCenterX;
    }

    public int getPinchCenterY() {
        requirePinch();
        return this.pinchCenterY;
    }

    public int getPinchCenterChangeX() {
        requirePinch();
        return this.pinchCenterChangeX;
    }

    public int getPinchCenterChangeY() {
        requirePinch();
        return this.pinchCenterChangeY;
    }

    private void requireDragOrDrop() {
        if (this.type != GestureInteractiveZone.GESTURE_DRAG
                && this.type != GestureInteractiveZone.GESTURE_DROP) {
            throw new IllegalStateException();
        }
    }

    private void requireFlick() {
        if (this.type != GestureInteractiveZone.GESTURE_FLICK) {
            throw new IllegalStateException();
        }
    }

    private void requirePinch() {
        if (this.type != GestureInteractiveZone.GESTURE_PINCH) {
            throw new IllegalStateException();
        }
    }
}
