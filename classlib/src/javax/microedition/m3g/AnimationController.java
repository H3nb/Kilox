// SPDX-License-Identifier: GPL-3.0-only
package javax.microedition.m3g;

/** Clean-room JSR-184 M3G 1.1 AnimationController. */
public class AnimationController extends Object3D {
    private int activeStart;
    private int activeEnd;
    private float speed = 1.0f;
    private float weight = 1.0f;
    private int refWorldTime;
    private float refSequenceTime;

    public AnimationController() {}

    Object3D duplicateImpl() {
        AnimationController copy = new AnimationController();
        copy.activeStart = this.activeStart;
        copy.activeEnd = this.activeEnd;
        copy.speed = this.speed;
        copy.weight = this.weight;
        copy.refWorldTime = this.refWorldTime;
        copy.refSequenceTime = this.refSequenceTime;
        return copy;
    }

    public void setActiveInterval(int start, int end) {
        if (start > end) {
            throw new IllegalArgumentException();
        }
        this.activeStart = start;
        this.activeEnd = end;
    }

    public int getActiveIntervalStart() {
        return activeStart;
    }

    public int getActiveIntervalEnd() {
        return activeEnd;
    }

    public void setSpeed(float speed, int worldTime) {
        this.refSequenceTime = getPosition(worldTime);
        this.refWorldTime = worldTime;
        this.speed = speed;
    }

    public float getSpeed() {
        return speed;
    }

    public void setPosition(float sequenceTime, int worldTime) {
        this.refSequenceTime = sequenceTime;
        this.refWorldTime = worldTime;
    }

    public float getPosition(int worldTime) {
        return refSequenceTime + speed * (float) (worldTime - refWorldTime);
    }

    public void setWeight(float weight) {
        if (weight < 0.0f) {
            throw new IllegalArgumentException();
        }
        this.weight = weight;
    }

    public float getWeight() {
        return weight;
    }

    public int getRefWorldTime() {
        return refWorldTime;
    }

    boolean isActive(int worldTime) {
        if (weight <= 0.0f) {
            return false;
        }
        return activeStart == activeEnd || (worldTime >= activeStart && worldTime < activeEnd);
    }
}
