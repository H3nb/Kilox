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
        // Animate own tracks.
        if (trackCount > 0) {
            for (int i = 0; i < trackCount; i++) {
                AnimationTrack track = tracks[i];
                AnimationController ctrl = track.getController();
                if (ctrl == null || !ctrl.isActive(time)) {
                    continue;
                }
                KeyframeSequence seq = track.getKeyframeSequence();
                float[] sampled = new float[seq.getComponentCount()];
                seq.sample(ctrl.getPosition(time), sampled);
                applyAnimatedProperty(track.getTargetProperty(), sampled);
            }
        }
        // Recursively animate referenced child objects (Scene graph / Appearance / Material / etc.).
        int count = getReferences(null);
        if (count > 0) {
            Object3D[] refs = new Object3D[count];
            int filled = getReferences(refs);
            for (int i = 0; i < filled; i++) {
                if (refs[i] != null) {
                    refs[i].animate(time);
                }
            }
        }
        return 0x7fffffff;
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
