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
        if (zRef == yRef && zTarget != NONE && zTarget == yTarget) {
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
        Node ref = reference != null ? reference : this;
        if (reference != null && rootOf(this) != rootOf(reference)) {
            throw new IllegalArgumentException();
        }
        alignRecursive(ref, new Transform(), new Transform(), new float[3]);
    }

    private static Node rootOf(Node node) {
        Node cur = node;
        while (cur.parent != null) {
            cur = cur.parent;
        }
        return cur;
    }

    void alignRecursive(Node ref, Transform refToParent, Transform scratch, float[] vec) {
        alignSelf(ref, refToParent, scratch, vec);
        if (this instanceof Group) {
            Group g = (Group) this;
            int n = g.getChildCount();
            for (int i = 0; i < n; i++) {
                g.getChild(i).alignRecursive(ref, refToParent, scratch, vec);
            }
        } else if (this instanceof SkinnedMesh) {
            ((SkinnedMesh) this).getSkeleton().alignRecursive(ref, refToParent, scratch, vec);
        }
    }

    private void alignSelf(Node ref, Transform refToParent, Transform scratch, float[] vec) {
        if (zTarget == NONE && yTarget == NONE) {
            return;
        }
        Node effZRef = zTarget != NONE ? (zRef != null ? zRef : ref) : null;
        Node effYRef = yTarget != NONE ? (yRef != null ? yRef : ref) : null;
        if (effZRef == this) {
            effZRef = null;
        }
        if (effYRef == this) {
            effYRef = null;
        }
        if (effZRef == null && effYRef == null) {
            return;
        }
        Node targetSpace = this.parent;
        if (targetSpace == null) {
            Node myRoot = rootOf(this);
            if ((effZRef != null && rootOf(effZRef) != myRoot)
                || (effYRef != null && rootOf(effYRef) != myRoot)) {
                throw new IllegalStateException();
            }
            return;
        }

        boolean hasZ = false;
        double zx = 0.0, zy = 0.0, zz = 0.0;
        if (effZRef != null) {
            if (!effZRef.getTransformTo(targetSpace, refToParent)) {
                throw new IllegalStateException();
            }
            extractAlignVector(zTarget, refToParent.m, tx, ty, tz, vec);
            double zLen = Math.sqrt((double) vec[0] * vec[0] + (double) vec[1] * vec[1] + (double) vec[2] * vec[2]);
            if (zLen > 1e-12) {
                zx = vec[0] / zLen;
                zy = vec[1] / zLen;
                zz = vec[2] / zLen;
                hasZ = true;
            }
        }

        boolean hasY = false;
        double yx = 0.0, yy = 0.0, yz = 0.0;
        if (effYRef != null) {
            if (effYRef != effZRef) {
                if (!effYRef.getTransformTo(targetSpace, refToParent)) {
                    throw new IllegalStateException();
                }
            }
            extractAlignVector(yTarget, refToParent.m, tx, ty, tz, vec);
            double yLen = Math.sqrt((double) vec[0] * vec[0] + (double) vec[1] * vec[1] + (double) vec[2] * vec[2]);
            if (yLen > 1e-12) {
                yx = vec[0] / yLen;
                yy = vec[1] / yLen;
                yz = vec[2] / yLen;
                hasY = true;
            }
        }

        if (hasZ && hasY) {
            double xx = yy * zz - yz * zy;
            double xy = yz * zx - yx * zz;
            double xz = yx * zy - yy * zx;
            double xLen = Math.sqrt(xx * xx + xy * xy + xz * xz);
            if (xLen > 1e-7) {
                xx /= xLen;
                xy /= xLen;
                xz /= xLen;
                yx = zy * xz - zz * xy;
                yy = zz * xx - zx * xz;
                yz = zx * xy - zy * xx;
                setOrientationFromMatrix3x3(xx, yx, zx, xy, yy, zy, xz, yz, zz);
                return;
            }
        }
        if (hasZ) {
            alignSingleAxis(2, zx, zy, zz, refToParent, scratch);
        } else if (hasY) {
            alignSingleAxis(1, yx, yy, yz, refToParent, scratch);
        }
    }

    private static void extractAlignVector(
        int target, float[] m, float nodeTx, float nodeTy, float nodeTz, float[] out
    ) {
        if (target == X_AXIS) {
            out[0] = m[0]; out[1] = m[4]; out[2] = m[8];
        } else if (target == Y_AXIS) {
            out[0] = m[1]; out[1] = m[5]; out[2] = m[9];
        } else if (target == Z_AXIS) {
            out[0] = m[2]; out[1] = m[6]; out[2] = m[10];
        } else {
            // Node.ORIGIN: vector from this node's origin toward reference node's origin.
            out[0] = m[3] - nodeTx;
            out[1] = m[7] - nodeTy;
            out[2] = m[11] - nodeTz;
        }
    }

    private void alignSingleAxis(
        int axisCol, double vx, double vy, double vz, Transform curRot, Transform delta
    ) {
        curRot.setIdentity();
        if (rotAngle != 0.0f) {
            curRot.postRotate(rotAngle, rotX, rotY, rotZ);
        }
        float[] cm = curRot.m;
        double ux = cm[axisCol];
        double uy = cm[4 + axisCol];
        double uz = cm[8 + axisCol];
        double dot = ux * vx + uy * vy + uz * vz;
        if (dot >= 1.0 - 1e-7) {
            return;
        }
        delta.setIdentity();
        if (dot <= -1.0 + 1e-7) {
            // Rotate 180 degrees around current +X axis (orthogonal to both +Y and +Z).
            delta.postRotate(180.0f, cm[0], cm[4], cm[8]);
        } else {
            double cx = uy * vz - uz * vy;
            double cy = uz * vx - ux * vz;
            double cz = ux * vy - uy * vx;
            double sinA = Math.sqrt(cx * cx + cy * cy + cz * cz);
            if (sinA < 1e-12) {
                return;
            }
            double rad;
            if (dot > 0.7071067811865476) {
                rad = Math.PI * 0.5 - acosApprox(sinA);
            } else if (dot < -0.7071067811865476) {
                rad = Math.PI * 0.5 + acosApprox(sinA);
            } else {
                rad = acosApprox(dot);
            }
            delta.postRotate(
                (float) Math.toDegrees(rad),
                (float) (cx / sinA),
                (float) (cy / sinA),
                (float) (cz / sinA)
            );
        }
        delta.postMultiply(curRot);
        float[] dm = delta.m;
        setOrientationFromMatrix3x3(
            dm[0], dm[1], dm[2],
            dm[4], dm[5], dm[6],
            dm[8], dm[9], dm[10]
        );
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
