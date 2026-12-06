// SPDX-License-Identifier: GPL-3.0-only
package javax.microedition.m3g;

/** Clean-room JSR-184 M3G 1.1 Group scene-graph container node. */
public class Group extends Node {
    private Node[] children = new Node[4];
    private int childCount;

    public Group() {}

    void copyGroupTo(Group dst) {
        copyNodeTo(dst);
        for (int i = 0; i < childCount; i++) {
            Node childCopy = (Node) children[i].duplicate();
            dst.addChild(childCopy);
        }
    }

    Object3D duplicateImpl() {
        Group copy = new Group();
        copyGroupTo(copy);
        return copy;
    }

    public int getReferences(Object3D[] references) {
        if (references != null) {
            for (int i = 0; i < childCount; i++) {
                references[i] = children[i];
            }
        }
        return childCount;
    }

    public void addChild(Node child) {
        if (child == null) {
            throw new NullPointerException();
        }
        if (child == this || child instanceof World || child.parent != null) {
            throw new IllegalArgumentException();
        }
        // Prevent cycles: child must not be an ancestor of this group.
        Node ancestor = this.parent;
        while (ancestor != null) {
            if (ancestor == child) {
                throw new IllegalArgumentException();
            }
            ancestor = ancestor.parent;
        }
        if (childCount == children.length) {
            Node[] next = new Node[children.length * 2];
            System.arraycopy(children, 0, next, 0, childCount);
            children = next;
        }
        children[childCount++] = child;
        child.parent = this;
    }

    public void removeChild(Node child) {
        if (child == null || child.parent != this) {
            return;
        }
        for (int i = 0; i < childCount; i++) {
            if (children[i] == child) {
                int remaining = childCount - i - 1;
                if (remaining > 0) {
                    System.arraycopy(children, i + 1, children, i, remaining);
                }
                children[--childCount] = null;
                child.parent = null;
                return;
            }
        }
    }

    public int getChildCount() {
        return childCount;
    }

    public Node getChild(int index) {
        if (index < 0 || index >= childCount) {
            throw new IndexOutOfBoundsException();
        }
        return children[index];
    }

    public boolean pick(
        int scope,
        float ox, float oy, float oz,
        float dx, float dy, float dz,
        RayIntersection ri
    ) {
        if (dx == 0.0f && dy == 0.0f && dz == 0.0f) {
            throw new IllegalArgumentException();
        }
        RayIntersection best = new RayIntersection();
        best.distance = Float.POSITIVE_INFINITY;
        best.ray[0] = ox;
        best.ray[1] = oy;
        best.ray[2] = oz;
        best.ray[3] = dx;
        best.ray[4] = dy;
        best.ray[5] = dz;

        pickSubtree(this, new Transform(), scope, ox, oy, oz, dx, dy, dz, null, null, 0.0f, 0.0f, 0.0f, 0.0f, 0, 0, best);
        if (best.intersected == null) {
            return false;
        }
        copyBest(best, ri);
        return true;
    }

    public boolean pick(int scope, float x, float y, Camera camera, RayIntersection ri) {
        if (camera == null) {
            throw new NullPointerException();
        }
        Transform camToGroup = new Transform();
        if (!camera.getTransformTo(this, camToGroup)) {
            throw new IllegalStateException();
        }
        Transform groupToCam = new Transform(camToGroup);
        groupToCam.invert();
        Transform proj = new Transform();
        camera.getProjection(proj);
        Transform invProj = new Transform(proj);
        invProj.invert();

        float ndcX = x * 2.0f - 1.0f;
        float ndcY = 1.0f - y * 2.0f;
        float[] pNearCam = new float[] { ndcX, ndcY, -1.0f, 1.0f };
        float[] pFarCam = new float[] { ndcX, ndcY, 1.0f, 1.0f };
        invProj.transform(pNearCam);
        invProj.transform(pFarCam);
        if (pNearCam[3] != 0.0f) {
            pNearCam[0] /= pNearCam[3];
            pNearCam[1] /= pNearCam[3];
            pNearCam[2] /= pNearCam[3];
            pNearCam[3] = 1.0f;
        }
        if (pFarCam[3] != 0.0f) {
            pFarCam[0] /= pFarCam[3];
            pFarCam[1] /= pFarCam[3];
            pFarCam[2] /= pFarCam[3];
            pFarCam[3] = 1.0f;
        }
        float nearCamZ = pNearCam[2];
        float farCamZ = pFarCam[2];

        float[] pNear = new float[] { pNearCam[0], pNearCam[1], pNearCam[2], 1.0f };
        float[] pFar = new float[] { pFarCam[0], pFarCam[1], pFarCam[2], 1.0f };
        camToGroup.transform(pNear);
        camToGroup.transform(pFar);
        float dx = pFar[0] - pNear[0];
        float dy = pFar[1] - pNear[1];
        float dz = pFar[2] - pNear[2];
        if (dx == 0.0f && dy == 0.0f && dz == 0.0f) {
            return false;
        }

        RayIntersection best = new RayIntersection();
        best.distance = Float.POSITIVE_INFINITY;
        best.ray[0] = pNear[0];
        best.ray[1] = pNear[1];
        best.ray[2] = pNear[2];
        best.ray[3] = dx;
        best.ray[4] = dy;
        best.ray[5] = dz;

        Graphics3D g3d = Graphics3D.getInstance();
        int vpW = g3d.getViewportWidth();
        int vpH = g3d.getViewportHeight();

        pickSubtree(
            this, new Transform(), scope,
            pNear[0], pNear[1], pNear[2], dx, dy, dz,
            groupToCam, proj, ndcX, ndcY, nearCamZ, farCamZ, vpW, vpH,
            best
        );
        if (best.intersected == null) {
            return false;
        }
        if (best.intersected instanceof Sprite3D) {
            // Transform camera-space +Z normal into group coordinate space.
            float nx = camToGroup.m[2];
            float ny = camToGroup.m[6];
            float nz = camToGroup.m[10];
            double len = Math.sqrt((double) nx * nx + (double) ny * ny + (double) nz * nz);
            if (len > 1e-12) {
                best.normalX = (float) (nx / len);
                best.normalY = (float) (ny / len);
                best.normalZ = (float) (nz / len);
            }
        }
        copyBest(best, ri);
        return true;
    }

    private static void copyBest(RayIntersection best, RayIntersection ri) {
        if (ri != null) {
            ri.intersected = best.intersected;
            ri.distance = best.distance;
            ri.submeshIndex = best.submeshIndex;
            ri.texS[0] = best.texS[0];
            ri.texS[1] = best.texS[1];
            ri.texT[0] = best.texT[0];
            ri.texT[1] = best.texT[1];
            ri.normalX = best.normalX;
            ri.normalY = best.normalY;
            ri.normalZ = best.normalZ;
            System.arraycopy(best.ray, 0, ri.ray, 0, 6);
        }
    }

    private static void pickSubtree(
        Group group,
        Transform groupToRoot,
        int scope,
        float ox, float oy, float oz,
        float dx, float dy, float dz,
        Transform groupToCam,
        Transform proj,
        float ndcX, float ndcY,
        float nearCamZ, float farCamZ,
        int vpW, int vpH,
        RayIntersection best
    ) {
        if (!group.isPickingEnabled()) {
            return;
        }
        Transform local = new Transform();
        for (int i = 0; i < group.childCount; i++) {
            Node child = group.children[i];
            if (!child.isPickingEnabled()) {
                continue;
            }
            child.getCompositeTransform(local);
            Transform childToRoot = new Transform(groupToRoot);
            childToRoot.postMultiply(local);
            if (child instanceof Mesh && (child.getScope() & scope) != 0) {
                pickMesh((Mesh) child, childToRoot, ox, oy, oz, dx, dy, dz, best);
            } else if (child instanceof Sprite3D && groupToCam != null && (child.getScope() & scope) != 0) {
                pickSprite(
                    (Sprite3D) child, childToRoot, groupToCam, proj,
                    ndcX, ndcY, nearCamZ, farCamZ, vpW, vpH, best
                );
            } else if (child instanceof Group) {
                pickSubtree(
                    (Group) child, childToRoot, scope, ox, oy, oz, dx, dy, dz,
                    groupToCam, proj, ndcX, ndcY, nearCamZ, farCamZ, vpW, vpH, best
                );
            }
        }
    }

    private static float det3x3(float[] m) {
        return m[0] * (m[5] * m[10] - m[6] * m[9])
             - m[1] * (m[4] * m[10] - m[6] * m[8])
             + m[2] * (m[4] * m[9] - m[5] * m[8]);
    }

    private static void computeNormalMatrix3x3(float[] m, float[] nm) {
        float m00 = m[0], m01 = m[1], m02 = m[2];
        float m10 = m[4], m11 = m[5], m12 = m[6];
        float m20 = m[8], m21 = m[9], m22 = m[10];
        float c00 = m11 * m22 - m12 * m21;
        float c01 = -(m10 * m22 - m12 * m20);
        float c02 = m10 * m21 - m11 * m20;
        float det = m00 * c00 + m01 * c01 + m02 * c02;
        if (det > -1e-12f && det < 1e-12f) {
            nm[0] = m00; nm[1] = m01; nm[2] = m02;
            nm[3] = m10; nm[4] = m11; nm[5] = m12;
            nm[6] = m20; nm[7] = m21; nm[8] = m22;
            return;
        }
        float invDet = 1.0f / det;
        nm[0] = c00 * invDet;
        nm[1] = c01 * invDet;
        nm[2] = c02 * invDet;
        nm[3] = -(m01 * m22 - m02 * m21) * invDet;
        nm[4] = (m00 * m22 - m02 * m20) * invDet;
        nm[5] = -(m00 * m21 - m01 * m20) * invDet;
        nm[6] = (m01 * m12 - m02 * m11) * invDet;
        nm[7] = -(m00 * m12 - m02 * m10) * invDet;
        nm[8] = (m00 * m11 - m01 * m10) * invDet;
    }

    private static void pickMesh(
        Mesh mesh,
        Transform meshToRoot,
        float ox, float oy, float oz,
        float dx, float dy, float dz,
        RayIntersection best
    ) {
        VertexBuffer vb = mesh instanceof SkinnedMesh
            ? ((SkinnedMesh) mesh).evaluateSkinnedBuffer()
            : (mesh instanceof MorphingMesh ? ((MorphingMesh) mesh).evaluateMorphedBuffer() : mesh.vertices);
        if (vb == null || vb.positions == null) {
            return;
        }
        int vCount = vb.positions.vertexCount;
        float[] pts = new float[vCount * 4];
        for (int v = 0; v < vCount; v++) {
            int o = v * 4;
            pts[o] = vb.positions.getComponentAsFloat(v, 0) * vb.posScale + vb.posBias[0];
            pts[o + 1] = vb.positions.getComponentAsFloat(v, 1) * vb.posScale + vb.posBias[1];
            pts[o + 2] = vb.positions.getComponentAsFloat(v, 2) * vb.posScale + vb.posBias[2];
            pts[o + 3] = 1.0f;
        }
        meshToRoot.transform(pts);

        boolean mirrored = det3x3(meshToRoot.m) < 0.0f;
        float[] normalMat = null;
        if (vb.normals != null && vb.normals.vertexCount >= vCount) {
            normalMat = new float[9];
            computeNormalMatrix3x3(meshToRoot.m, normalMat);
        }
        Transform texMat = null;
        float[] tcVec = null;

        int subCount = mesh.getSubmeshCount();
        for (int s = 0; s < subCount; s++) {
            Appearance app = mesh.getAppearance(s);
            if (app == null) {
                continue;
            }
            int culling = PolygonMode.CULL_BACK;
            int winding = PolygonMode.WINDING_CCW;
            PolygonMode pm = app.getPolygonMode();
            if (pm != null) {
                culling = pm.getCulling();
                winding = pm.getWinding();
            }

            IndexBuffer ib = mesh.getIndexBuffer(s);
            int idxCount = ib.getIndexCount();
            if (idxCount < 3) {
                continue;
            }
            int[] indices = new int[idxCount];
            ib.getIndices(indices);
            for (int t = 0; t + 2 < idxCount; t += 3) {
                int vi0 = indices[t];
                int vi1 = indices[t + 1];
                int vi2 = indices[t + 2];
                int i0 = vi0 * 4;
                int i1 = vi1 * 4;
                int i2 = vi2 * 4;
                if (i0 < 0 || i1 < 0 || i2 < 0 || i0 + 2 >= pts.length || i1 + 2 >= pts.length || i2 + 2 >= pts.length) {
                    continue;
                }
                float v0x = pts[i0], v0y = pts[i0 + 1], v0z = pts[i0 + 2];
                float e1x = pts[i1] - v0x, e1y = pts[i1 + 1] - v0y, e1z = pts[i1 + 2] - v0z;
                float e2x = pts[i2] - v0x, e2y = pts[i2 + 1] - v0y, e2z = pts[i2 + 2] - v0z;

                // Moller-Trumbore ray-triangle intersection.
                float px = dy * e2z - dz * e2y;
                float py = dz * e2x - dx * e2z;
                float pz = dx * e2y - dy * e2x;
                float det = e1x * px + e1y * py + e1z * pz;
                if (det > -1e-7f && det < 1e-7f) {
                    continue;
                }
                if (culling != PolygonMode.CULL_NONE) {
                    boolean frontFacing = (winding == PolygonMode.WINDING_CW) ? (det < 0.0f) : (det > 0.0f);
                    if (mirrored) {
                        frontFacing = !frontFacing;
                    }
                    if ((culling == PolygonMode.CULL_BACK && !frontFacing)
                        || (culling == PolygonMode.CULL_FRONT && frontFacing)) {
                        continue;
                    }
                }
                float invDet = 1.0f / det;
                float tx = ox - v0x, ty = oy - v0y, tz = oz - v0z;
                float u = (tx * px + ty * py + tz * pz) * invDet;
                if (u < 0.0f || u > 1.0f) {
                    continue;
                }
                float qx = ty * e1z - tz * e1y;
                float qy = tz * e1x - tx * e1z;
                float qz = tx * e1y - ty * e1x;
                float v = (dx * qx + dy * qy + dz * qz) * invDet;
                if (v < 0.0f || u + v > 1.0f) {
                    continue;
                }
                float dist = (e2x * qx + e2y * qy + e2z * qz) * invDet;
                if (dist >= 0.0f && dist < best.distance) {
                    float w0 = 1.0f - u - v;
                    best.intersected = mesh;
                    best.distance = dist;
                    best.submeshIndex = s;

                    // Interpolate texture coordinates per texture unit and apply Texture2D transform.
                    for (int unit = 0; unit < VertexBuffer.MAX_TEX_UNITS; unit++) {
                        VertexArray tc = vb.texCoords[unit];
                        if (tc != null && vi0 < tc.vertexCount && vi1 < tc.vertexCount && vi2 < tc.vertexCount) {
                            float sc = vb.texScale[unit];
                            float[] bs = vb.texBias[unit];
                            float sVal = (w0 * tc.getComponentAsFloat(vi0, 0)
                                + u * tc.getComponentAsFloat(vi1, 0)
                                + v * tc.getComponentAsFloat(vi2, 0)) * sc + bs[0];
                            float tVal = (w0 * tc.getComponentAsFloat(vi0, 1)
                                + u * tc.getComponentAsFloat(vi1, 1)
                                + v * tc.getComponentAsFloat(vi2, 1)) * sc + bs[1];
                            float rVal = tc.componentCount >= 3
                                ? (w0 * tc.getComponentAsFloat(vi0, 2)
                                    + u * tc.getComponentAsFloat(vi1, 2)
                                    + v * tc.getComponentAsFloat(vi2, 2)) * sc + bs[2]
                                : 0.0f;
                            Texture2D tex = app.getTexture(unit);
                            if (tex != null) {
                                if (texMat == null) {
                                    texMat = new Transform();
                                    tcVec = new float[4];
                                }
                                tex.getCompositeTransform(texMat);
                                tcVec[0] = sVal;
                                tcVec[1] = tVal;
                                tcVec[2] = rVal;
                                tcVec[3] = 1.0f;
                                texMat.transform(tcVec);
                                float q = tcVec[3];
                                if (q != 0.0f && q != 1.0f) {
                                    sVal = tcVec[0] / q;
                                    tVal = tcVec[1] / q;
                                } else {
                                    sVal = tcVec[0];
                                    tVal = tcVec[1];
                                }
                            }
                            best.texS[unit] = sVal;
                            best.texT[unit] = tVal;
                        } else {
                            best.texS[unit] = 0.0f;
                            best.texT[unit] = 0.0f;
                        }
                    }

                    // Interpolate vertex normals if present, otherwise use geometric face normal.
                    float nx, ny, nz;
                    if (normalMat != null) {
                        float lnx = w0 * vb.normals.getComponentAsFloat(vi0, 0)
                            + u * vb.normals.getComponentAsFloat(vi1, 0)
                            + v * vb.normals.getComponentAsFloat(vi2, 0);
                        float lny = w0 * vb.normals.getComponentAsFloat(vi0, 1)
                            + u * vb.normals.getComponentAsFloat(vi1, 1)
                            + v * vb.normals.getComponentAsFloat(vi2, 1);
                        float lnz = w0 * vb.normals.getComponentAsFloat(vi0, 2)
                            + u * vb.normals.getComponentAsFloat(vi1, 2)
                            + v * vb.normals.getComponentAsFloat(vi2, 2);
                        nx = normalMat[0] * lnx + normalMat[1] * lny + normalMat[2] * lnz;
                        ny = normalMat[3] * lnx + normalMat[4] * lny + normalMat[5] * lnz;
                        nz = normalMat[6] * lnx + normalMat[7] * lny + normalMat[8] * lnz;
                    } else {
                        nx = e1y * e2z - e1z * e2y;
                        ny = e1z * e2x - e1x * e2z;
                        nz = e1x * e2y - e1y * e2x;
                    }
                    double nLen = Math.sqrt((double) nx * nx + (double) ny * ny + (double) nz * nz);
                    if (nLen > 1e-12) {
                        best.normalX = (float) (nx / nLen);
                        best.normalY = (float) (ny / nLen);
                        best.normalZ = (float) (nz / nLen);
                    }
                }
            }
        }
    }

    private static void pickSprite(
        Sprite3D sprite,
        Transform spriteToRoot,
        Transform groupToCam,
        Transform proj,
        float ndcX, float ndcY,
        float nearCamZ, float farCamZ,
        int vpW, int vpH,
        RayIntersection best
    ) {
        Appearance app = sprite.getAppearance();
        Image2D image = sprite.getImage();
        if (app == null || image == null) {
            return;
        }
        int cropX = sprite.getCropX();
        int cropY = sprite.getCropY();
        int width = Math.abs(sprite.getCropWidth());
        int height = Math.abs(sprite.getCropHeight());
        int left = Math.max(0, cropX);
        int top = Math.max(0, cropY);
        int right = (int) Math.min(image.width, (long) cropX + width);
        int bottom = (int) Math.min(image.height, (long) cropY + height);
        if (width == 0 || height == 0 || left >= right || top >= bottom) {
            return;
        }
        if (!sprite.isScaled() && (vpW <= 0 || vpH <= 0)) {
            return;
        }

        Transform mv = new Transform(groupToCam);
        mv.postMultiply(spriteToRoot);

        float[] eye = { 0, 0, 0, 1,  1, 0, 0, 1,  0, 1, 0, 1 };
        mv.transform(eye);
        if (eye[3] == 0.0f) {
            return;
        }
        eye[0] /= eye[3]; eye[1] /= eye[3]; eye[2] /= eye[3]; eye[3] = 1.0f;
        float eyeZ = eye[2];
        if (sprite.isScaled()) {
            if (eye[7] == 0.0f || eye[11] == 0.0f) {
                return;
            }
            eye[4] /= eye[7]; eye[5] /= eye[7]; eye[6] /= eye[7]; eye[7] = 1.0f;
            eye[8] /= eye[11]; eye[9] /= eye[11]; eye[10] /= eye[11]; eye[11] = 1.0f;
            float dx = (float) Math.sqrt(
                (double) (eye[4] - eye[0]) * (eye[4] - eye[0])
                + (double) (eye[5] - eye[1]) * (eye[5] - eye[1])
                + (double) (eye[6] - eye[2]) * (eye[6] - eye[2])
            );
            float dy = (float) Math.sqrt(
                (double) (eye[8] - eye[0]) * (eye[8] - eye[0])
                + (double) (eye[9] - eye[1]) * (eye[9] - eye[1])
                + (double) (eye[10] - eye[2]) * (eye[10] - eye[2])
            );
            eye[4] = eye[0] + dx; eye[5] = eye[1]; eye[6] = eyeZ;
            eye[8] = eye[0]; eye[9] = eye[1] + dy; eye[10] = eyeZ;
        }
        proj.transform(eye);
        if (eye[3] <= 0.0f) {
            return;
        }
        eye[0] /= eye[3]; eye[1] /= eye[3]; eye[2] /= eye[3]; eye[3] = 1.0f;
        if (Math.abs(eye[2]) > 1.0f) {
            return;
        }

        float displayWidth, displayHeight, displayLeft, displayTop;
        if (sprite.isScaled()) {
            if (eye[7] == 0.0f || eye[11] == 0.0f) {
                return;
            }
            eye[4] /= eye[7]; eye[5] /= eye[7]; eye[6] /= eye[7];
            eye[8] /= eye[11]; eye[9] /= eye[11]; eye[10] /= eye[11];
            displayWidth = (float) Math.sqrt(
                (double) (eye[4] - eye[0]) * (eye[4] - eye[0])
                + (double) (eye[5] - eye[1]) * (eye[5] - eye[1])
                + (double) (eye[6] - eye[2]) * (eye[6] - eye[2])
            );
            displayHeight = (float) Math.sqrt(
                (double) (eye[8] - eye[0]) * (eye[8] - eye[0])
                + (double) (eye[9] - eye[1]) * (eye[9] - eye[1])
                + (double) (eye[10] - eye[2]) * (eye[10] - eye[2])
            );
            displayLeft = eye[0] - displayWidth * 0.5f;
            displayTop = eye[1] + displayHeight * 0.5f;
        } else {
            float pixelLeft = (eye[0] + 1.0f) * 0.5f * vpW - width * 0.5f;
            float pixelTop = (1.0f - eye[1]) * 0.5f * vpH - height * 0.5f;
            displayWidth = 2.0f * width / vpW;
            displayHeight = 2.0f * height / vpH;
            displayLeft = (float) Math.floor(pixelLeft + 0.5f) * 2.0f / vpW - 1.0f;
            displayTop = 1.0f - (float) Math.floor(pixelTop + 0.5f) * 2.0f / vpH;
        }
        if (displayWidth <= 0.0f || displayHeight <= 0.0f) {
            return;
        }

        boolean flipX = sprite.getCropWidth() < 0;
        boolean flipY = sprite.getCropHeight() < 0;
        float visibleLeft = (float) (flipX ? width - (right - cropX) : left - cropX) / width;
        float visibleTop = (float) (flipY ? height - (bottom - cropY) : top - cropY) / height;
        float visibleWidth = (float) (right - left) / width;
        float visibleHeight = (float) (bottom - top) / height;

        float quadLeft = displayLeft + displayWidth * visibleLeft;
        float quadRight = quadLeft + displayWidth * visibleWidth;
        float quadTop = displayTop - displayHeight * visibleTop;
        float quadBottom = quadTop - displayHeight * visibleHeight;

        if (ndcX < quadLeft || ndcX > quadRight || ndcY < quadBottom || ndcY > quadTop) {
            return;
        }

        float fx = (ndcX - quadLeft) / (quadRight - quadLeft);
        float fy = (quadTop - ndcY) / (quadTop - quadBottom);
        float texU = flipX
            ? ((float) right - fx * (float) (right - left)) / (float) image.width
            : ((float) left + fx * (float) (right - left)) / (float) image.width;
        float texV = flipY
            ? ((float) bottom - fy * (float) (bottom - top)) / (float) image.height
            : ((float) top + fy * (float) (bottom - top)) / (float) image.height;

        // Honor CompositingMode alpha threshold against sprite texel alpha.
        CompositingMode cm = app.getCompositingMode();
        if (cm != null && cm.getAlphaThreshold() > 0.0f) {
            int px = (int) Math.floor(texU * image.width);
            int py = (int) Math.floor(texV * image.height);
            if (px < 0) px = 0; else if (px >= image.width) px = image.width - 1;
            if (py < 0) py = 0; else if (py >= image.height) py = image.height - 1;
            float alpha = sampleImageAlpha(image, px, py);
            if (alpha < cm.getAlphaThreshold()) {
                return;
            }
        }

        float zSpan = farCamZ - nearCamZ;
        if (zSpan > -1e-12f && zSpan < 1e-12f) {
            return;
        }
        float dist = (eyeZ - nearCamZ) / zSpan;
        if (dist >= 0.0f && dist < best.distance) {
            best.intersected = sprite;
            best.distance = dist;
            best.submeshIndex = 0;
            best.texS[0] = texU;
            best.texT[0] = texV;
            best.texS[1] = 0.0f;
            best.texT[1] = 0.0f;
            best.normalX = 0.0f;
            best.normalY = 0.0f;
            best.normalZ = 1.0f;
        }
    }

    private static float sampleImageAlpha(Image2D image, int x, int y) {
        int idx = y * image.width + x;
        switch (image.format) {
            case Image2D.ALPHA:
                return (float) (image.pixels[idx] & 0xff) / 255.0f;
            case Image2D.LUMINANCE_ALPHA:
                return (float) (image.pixels[idx * 2 + 1] & 0xff) / 255.0f;
            case Image2D.RGBA:
                return (float) (image.pixels[idx * 4 + 3] & 0xff) / 255.0f;
            default:
                return 1.0f;
        }
    }
}
