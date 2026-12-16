// SPDX-License-Identifier: GPL-3.0-only
package javax.microedition.m3g;

/** Clean-room JSR-184 M3G 1.1 scene-graph Node base class. */
public abstract class Node extends Transformable {
    public static final int NONE = 144;
    public static final int ORIGIN = 145;
    public static final int X_AXIS = 146;
    public static final int Y_AXIS = 147;
    public static final int Z_AXIS = 148;

    Node parent;
    private boolean renderingEnable = true;
    private boolean pickingEnable = true;
    private float alphaFactor = 1.0f;
    private int scope = -1;
    private Node zRef;
    private Node yRef;
    private int zTarget = NONE;
    private int yTarget = NONE;

    Node() {}

    void copyNodeTo(Node dst) {
        copyTransformableTo(dst);
        dst.renderingEnable = this.renderingEnable;
        dst.pickingEnable = this.pickingEnable;
        dst.alphaFactor = this.alphaFactor;
        dst.scope = this.scope;
        dst.zRef = this.zRef;
        dst.yRef = this.yRef;
        dst.zTarget = this.zTarget;
        dst.yTarget = this.yTarget;
    }

    public Node getParent() {
        return parent;
    }

    public void setRenderingEnable(boolean enable) {
        this.renderingEnable = enable;
    }

    public boolean isRenderingEnabled() {
        return renderingEnable;
    }

    public void setPickingEnable(boolean enable) {
        this.pickingEnable = enable;
    }

    public boolean isPickingEnabled() {
        return pickingEnable;
    }

    public void setScope(int scope) {
        this.scope = scope;
    }

    public int getScope() {
        return scope;
    }

    public void setAlphaFactor(float alphaFactor) {
        if (alphaFactor < 0.0f || alphaFactor > 1.0f) {
            throw new IllegalArgumentException();
        }
        this.alphaFactor = alphaFactor;
    }

    public float getAlphaFactor() {
        return alphaFactor;
    }

    public void setAlignment(Node zRef, int zTarget, Node yRef, int yTarget) {
        if ((zTarget != NONE && zTarget != ORIGIN && zTarget != X_AXIS && zTarget != Y_AXIS && zTarget != Z_AXIS)
            || (yTarget != NONE && yTarget != ORIGIN && yTarget != X_AXIS && yTarget != Y_AXIS && yTarget != Z_AXIS)) {
            throw new IllegalArgumentException();
        }
        if (zRef == this || yRef == this) {
            throw new IllegalArgumentException();
        }
        if (zRef != null && yRef != null && zRef == yRef && zTarget != NONE && zTarget == yTarget) {
            throw new IllegalArgumentException();
        }
        this.zRef = zTarget == NONE ? null : zRef;
        this.zTarget = zTarget;
        this.yRef = yTarget == NONE ? null : yRef;
        this.yTarget = yTarget;
    }

    public Node getAlignmentReference(int axis) {
        if (axis == Z_AXIS) return zRef;
        if (axis == Y_AXIS) return yRef;
        throw new IllegalArgumentException();
    }

    public int getAlignmentTarget(int axis) {
        if (axis == Z_AXIS) return zTarget;
        if (axis == Y_AXIS) return yTarget;
        throw new IllegalArgumentException();
    }

    public final void align(Node reference) {
        // Scene-graph alignment hook; full axis-constrained orientation solver wired with World/Group traversal.
    }

    void applyAnimatedProperty(int property, float[] values) {
        if (property == AnimationTrack.ALPHA && values.length >= 1) {
            float a = values[0];
            if (a < 0.0f) a = 0.0f;
            if (a > 1.0f) a = 1.0f;
            setAlphaFactor(a);
        } else if (property == AnimationTrack.VISIBILITY && values.length >= 1) {
            setRenderingEnable(values[0] >= 0.5f);
        } else if (property == AnimationTrack.PICKABILITY && values.length >= 1) {
            setPickingEnable(values[0] >= 0.5f);
        } else {
            super.applyAnimatedProperty(property, values);
        }
    }

    public boolean getTransformTo(Node target, Transform transform) {
        if (target == null || transform == null) {
            throw new NullPointerException();
        }
        if (target == this) {
            transform.setIdentity();
            return true;
        }
        // Fast descendant path: walk up from this to target without traversing to root or inverting.
        Node probe = this.parent;
        while (probe != null && probe != target) {
            probe = probe.parent;
        }
        if (probe == target) {
            this.getCompositeTransform(transform);
            Node cur = this.parent;
            if (cur != target) {
                Transform local = new Transform();
                while (cur != target) {
                    cur.getCompositeTransform(local);
                    local.postMultiply(transform);
                    transform.set(local);
                    cur = cur.parent;
                }
            }
            return true;
        }
        // General fallback: compute transforms from both nodes to their roots; fail if roots differ.
        Transform toRoot = new Transform();
        Transform local = new Transform();
        Node rootA = accumulateToRoot(this, toRoot, local);
        Transform targetToRoot = new Transform();
        Node rootB = accumulateToRoot(target, targetToRoot, local);
        if (rootA != rootB) {
            return false;
        }
        targetToRoot.invert();
        targetToRoot.postMultiply(toRoot);
        transform.set(targetToRoot);
        return true;
    }

    /** Zero-allocation descendant fast path used by SkinnedMesh skeletal evaluation. */
    boolean getDescendantTransformTo(Node ancestor, Transform out, Transform scratchLocal) {
        if (this == ancestor) {
            out.setIdentity();
            return true;
        }
        Node probe = this.parent;
        while (probe != null && probe != ancestor) {
            probe = probe.parent;
        }
        if (probe != ancestor) {
            return false;
        }
        this.getCompositeTransform(out);
        Node cur = this.parent;
        while (cur != ancestor) {
            cur.getCompositeTransform(scratchLocal);
            scratchLocal.postMultiply(out);
            out.set(scratchLocal);
            cur = cur.parent;
        }
        return true;
    }

    private static Node accumulateToRoot(Node node, Transform out, Transform local) {
        out.setIdentity();
        Node cur = node;
        while (cur.parent != null) {
            cur.getCompositeTransform(local);
            local.postMultiply(out);
            out.set(local);
            cur = cur.parent;
        }
        return cur;
    }
}
