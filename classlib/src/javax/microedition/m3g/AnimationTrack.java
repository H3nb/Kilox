// SPDX-License-Identifier: GPL-3.0-only
package javax.microedition.m3g;

/** Clean-room JSR-184 M3G 1.1 AnimationTrack. */
public class AnimationTrack extends Object3D {
    public static final int ALPHA = 256;
    public static final int AMBIENT_COLOR = 257;
    public static final int COLOR = 258;
    public static final int CROP = 259;
    public static final int DENSITY = 260;
    public static final int DIFFUSE_COLOR = 261;
    public static final int EMISSIVE_COLOR = 262;
    public static final int FAR_DISTANCE = 263;
    public static final int FIELD_OF_VIEW = 264;
    public static final int INTENSITY = 265;
    public static final int MORPH_WEIGHTS = 266;
    public static final int NEAR_DISTANCE = 267;
    public static final int ORIENTATION = 268;
    public static final int PICKABILITY = 269;
    public static final int SCALE = 270;
    public static final int SHININESS = 271;
    public static final int SPECULAR_COLOR = 272;
    public static final int SPOT_ANGLE = 273;
    public static final int SPOT_EXPONENT = 274;
    public static final int TRANSLATION = 275;
    public static final int VISIBILITY = 276;

    private final KeyframeSequence sequence;
    private final int property;
    private AnimationController controller;

    public AnimationTrack(KeyframeSequence sequence, int property) {
        if (sequence == null) {
            throw new NullPointerException();
        }
        if (!validSize(property, sequence.getComponentCount())) {
            throw new IllegalArgumentException();
        }
        this.sequence = sequence;
        this.property = property;
    }

    private static boolean validSize(int property, int size) {
        switch (property) {
            case AMBIENT_COLOR: case COLOR: case DIFFUSE_COLOR: case EMISSIVE_COLOR:
            case SPECULAR_COLOR: case TRANSLATION:
                return size == 3;
            case SCALE: return size == 1 || size == 3;
            case CROP: return size == 2 || size == 4;
            case ORIENTATION: return size == 4;
            case MORPH_WEIGHTS: return size > 0;
            default: return property >= ALPHA && property <= VISIBILITY && size == 1;
        }
    }

    boolean supports(Object3D target) {
        switch (property) {
            case ALPHA:
                return target instanceof Node || target instanceof Background
                    || target instanceof Material || target instanceof VertexBuffer;
            case COLOR:
                return target instanceof Background || target instanceof Fog || target instanceof Light
                    || target instanceof Texture2D || target instanceof VertexBuffer;
            case AMBIENT_COLOR: case DIFFUSE_COLOR: case EMISSIVE_COLOR:
            case SPECULAR_COLOR: case SHININESS:
                return target instanceof Material;
            case CROP: return target instanceof Background || target instanceof Sprite3D;
            case DENSITY: return target instanceof Fog;
            case NEAR_DISTANCE: case FAR_DISTANCE: return target instanceof Fog || target instanceof Camera;
            case FIELD_OF_VIEW: return target instanceof Camera;
            case INTENSITY: case SPOT_ANGLE: case SPOT_EXPONENT: return target instanceof Light;
            case MORPH_WEIGHTS: return target instanceof MorphingMesh;
            case PICKABILITY: case VISIBILITY: return target instanceof Node;
            case ORIENTATION: case SCALE: case TRANSLATION: return target instanceof Transformable;
            default: return false;
        }
    }

    Object3D duplicateImpl() {
        AnimationTrack copy = new AnimationTrack(sequence, property);
        copy.controller = this.controller;
        return copy;
    }

    public int getReferences(Object3D[] references) {
        int count = 0;
        if (references != null) references[count] = sequence;
        count++;
        if (controller != null) {
            if (references != null) references[count] = controller;
            count++;
        }
        return count;
    }

    public void setController(AnimationController controller) {
        this.controller = controller;
    }

    public AnimationController getController() {
        return controller;
    }

    public KeyframeSequence getKeyframeSequence() {
        return sequence;
    }

    public int getTargetProperty() {
        return property;
    }
}
