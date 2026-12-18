// SPDX-License-Identifier: GPL-3.0-only
package javax.microedition.m3g;

/** Clean-room JSR-184 M3G 1.1 Object3D base class with AnimationTrack support. */
public abstract class Object3D {
    private int userID;
    private Object userObject;
    private AnimationTrack[] tracks;
    private int trackCount;

    Object3D() {}

    public final Object3D duplicate() {
        Object3D copy = duplicateImpl();
        copy.userID = this.userID;
        copy.userObject = this.userObject;
        for (int i = 0; i < trackCount; i++) {
            copy.addAnimationTrack(tracks[i]);
        }
        return copy;
    }

    abstract Object3D duplicateImpl();

    public int getReferences(Object3D[] references) {
        return 0;
    }

    public Object3D find(int userID) {
        if (this.userID == userID) {
            return this;
        }
        int count = getReferences(null);
        if (count > 0) {
            Object3D[] refs = new Object3D[count];
            int filled = getReferences(refs);
            for (int i = 0; i < filled; i++) {
                Object3D child = refs[i];
                if (child != null) {
                    Object3D found = child.find(userID);
                    if (found != null) {
                        return found;
                    }
                }
            }
        }
        for (int i = 0; i < trackCount; i++) {
            Object3D found = tracks[i].find(userID);
            if (found != null) {
                return found;
            }
        }
        return null;
    }

    public void addAnimationTrack(AnimationTrack animationTrack) {
        if (animationTrack == null) {
            throw new NullPointerException();
        }
        if (!animationTrack.supports(this)) throw new IllegalArgumentException();
        for (int i = 0; i < trackCount; i++) {
            AnimationTrack other = tracks[i];
            if (other == animationTrack || (other.getTargetProperty() == animationTrack.getTargetProperty()
                    && other.getKeyframeSequence().getComponentCount()
                        != animationTrack.getKeyframeSequence().getComponentCount())) {
                throw new IllegalArgumentException();
            }
        }
        if (tracks == null) {
            tracks = new AnimationTrack[4];
        } else if (trackCount == tracks.length) {
            AnimationTrack[] next = new AnimationTrack[tracks.length * 2];
            System.arraycopy(tracks, 0, next, 0, trackCount);
            tracks = next;
        }
        tracks[trackCount++] = animationTrack;
    }

    public AnimationTrack getAnimationTrack(int index) {
        if (index < 0 || index >= trackCount) {
            throw new IndexOutOfBoundsException();
        }
        return tracks[index];
    }

    public void removeAnimationTrack(AnimationTrack animationTrack) {
        if (animationTrack == null || tracks == null) {
            return;
        }
        for (int i = 0; i < trackCount; i++) {
            if (tracks[i] == animationTrack) {
                int rem = trackCount - i - 1;
                if (rem > 0) {
                    System.arraycopy(tracks, i + 1, tracks, i, rem);
                }
                tracks[--trackCount] = null;
                return;
            }
        }
    }

    public int getAnimationTrackCount() {
        return trackCount;
    }

    public final int animate(int time) {
        int validity = Integer.MAX_VALUE;
        // Animate own tracks with JSR-184 AnimationController weight accumulation.
        if (trackCount > 0) {
            boolean[] visited = new boolean[trackCount];
            for (int i = 0; i < trackCount; i++) {
                if (visited[i]) {
                    continue;
                }
                AnimationTrack first = tracks[i];
                int prop = first.getTargetProperty();
                float[] accum = null;
                float[] firstQuat = null;
                boolean anyApplied = false;
                for (int j = i; j < trackCount; j++) {
                    AnimationTrack track = tracks[j];
                    if (track.getTargetProperty() != prop) {
                        continue;
                    }
                    visited[j] = true;
                    AnimationController ctrl = track.getController();
                    if (ctrl == null) continue;
                    if (!ctrl.isActive(time)) {
                        long untilStart = (long) ctrl.getActiveIntervalStart() - time;
                        if (ctrl.getWeight() > 0 && untilStart > 0 && untilStart < validity) {
                            validity = (int) untilStart;
                        }
                        continue;
                    }
                    // A changing track can invalidate the result on the very next tick.
                    validity = 0;
                    float weight = ctrl.getWeight();
                    if (weight <= 0.0f) {
                        continue;
                    }
                    KeyframeSequence seq = track.getKeyframeSequence();
                    int comps = seq.getComponentCount();
                    float[] sampled = new float[comps];
                    seq.sample(ctrl.getPosition(time), sampled);
                    if (accum == null) {
                        accum = new float[comps];
                    }
                    int n = Math.min(accum.length, comps);
                    if (prop == AnimationTrack.ORIENTATION && n == 4) {
                        float sign = 1.0f;
                        if (firstQuat == null) {
                            firstQuat = new float[] { sampled[0], sampled[1], sampled[2], sampled[3] };
                        } else {
                            float dot = firstQuat[0] * sampled[0] + firstQuat[1] * sampled[1]
                                + firstQuat[2] * sampled[2] + firstQuat[3] * sampled[3];
                            if (dot < 0.0f) {
                                sign = -1.0f;
                            }
                        }
                        for (int c = 0; c < 4; c++) {
                            accum[c] += sampled[c] * sign * weight;
                        }
                    } else {
                        for (int c = 0; c < n; c++) {
                            accum[c] += sampled[c] * weight;
                        }
                    }
                    anyApplied = true;
                }
                if (anyApplied && accum != null) {
                    if (prop == AnimationTrack.ORIENTATION && accum.length == 4) {
                        double len = Math.sqrt((double) accum[0] * accum[0] + (double) accum[1] * accum[1]
                            + (double) accum[2] * accum[2] + (double) accum[3] * accum[3]);
                        if (len > 1e-12) {
                            float inv = (float) (1.0 / len);
                            accum[0] *= inv;
                            accum[1] *= inv;
                            accum[2] *= inv;
                            accum[3] *= inv;
                        }
                    }
                    applyAnimatedProperty(prop, accum);
                }
            }
        }
        // Recursively animate referenced child objects (Scene graph / Appearance / Material / etc.).
        int count = getReferences(null);
        if (count > 0) {
            Object3D[] refs = new Object3D[count];
            int filled = getReferences(refs);
            for (int i = 0; i < filled; i++) {
                if (refs[i] != null) {
                    validity = Math.min(validity, refs[i].animate(time));
                }
            }
        }
        return validity;
    }

    static int channel(float value) {
        return (int) (Math.max(0f, Math.min(1f, value)) * 255f + 0.5f);
    }

    static int animatedRgb(float[] values) {
        return (channel(values[0]) << 16) | (channel(values[1]) << 8) | channel(values[2]);
    }

    static int animatedArgb(int current, int property, float[] values) {
        if (property == AnimationTrack.ALPHA) {
            return (current & 0xffffff) | (channel(values[0]) << 24);
        }
        return (current & 0xff000000) | animatedRgb(values);
    }

    void applyAnimatedProperty(int property, float[] values) {}

    public void setUserID(int userID) {
        this.userID = userID;
    }

    public int getUserID() {
        return userID;
    }

    public void setUserObject(Object userObject) {
        this.userObject = userObject;
    }

    public Object getUserObject() {
        return userObject;
    }
}
