// SPDX-License-Identifier: GPL-3.0-only
package javax.microedition.m3g;

import java.util.Hashtable;
import javax.microedition.lcdui.Graphics;

/** Clean-room JSR-184 M3G 1.1 Graphics3D immediate-mode rendering context. */
public class Graphics3D {
    public static final int ANTIALIAS = 2;
    public static final int DITHER = 4;
    public static final int TRUE_COLOR = 8;
    public static final int OVERWRITE = 16;

    private static final int VALID_HINTS = ANTIALIAS | DITHER | TRUE_COLOR | OVERWRITE;
    private static final int MAX_LIGHTS = 8;
    private static final int MAX_TEX_UNITS = 2;

    private static Graphics3D instance;

    private Object boundTarget;
    private Graphics boundGraphics;
    private Image2D boundImage;
    private boolean depthBufferEnabled;
    private int hints;

    private int viewportX;
    private int viewportY;
    private int viewportWidth;
    private int viewportHeight;
    private float depthRangeNear = 0.0f;
    private float depthRangeFar = 1.0f;

    private Camera camera;
    private final Transform cameraTransform = new Transform();
    private final Transform invCameraTransform = new Transform();
    private Light[] lights = new Light[MAX_LIGHTS];
    private Transform[] lightTransforms = new Transform[MAX_LIGHTS];
    private int lightCount;

    // Reusable transfer buffers for nativeDrawBatch (zero per-draw heap churn).
    private final int[] stateInts = new int[49];
    private final float[] stateFloats = new float[276];
    private M3gSpriteQuad spriteQuad;
    private final Transform scratchProjection = new Transform();
    private final Transform scratchModelView = new Transform();
    private final Transform scratchTexTransform = new Transform();
    private final float[] scratchVec = new float[4];
    private final VertexArray[] scratchUvArrs = new VertexArray[MAX_TEX_UNITS];
    private int[] scratchTriIndices = new int[0];
    private int lastTriIndexCount;

    private Graphics3D() {}

    public static final Graphics3D getInstance() {
        if (instance == null) {
            instance = new Graphics3D();
        }
        return instance;
    }

    public static final Hashtable getProperties() {
        Hashtable props = new Hashtable();
        props.put("supportAntialiasing", Boolean.FALSE);
        props.put("supportTrueColor", Boolean.TRUE);
        props.put("supportDithering", Boolean.FALSE);
        props.put("supportMipmapping", Boolean.TRUE);
        props.put("supportPerspectiveCorrection", Boolean.TRUE);
        props.put("supportLocalCameraLighting", Boolean.TRUE);
        props.put("maxLights", new Integer(MAX_LIGHTS));
        props.put("maxViewportWidth", new Integer(1024));
        props.put("maxViewportHeight", new Integer(1024));
        props.put("maxViewportDimension", new Integer(1024));
        props.put("maxTextureDimension", new Integer(1024));
        props.put("maxSpriteCropDimension", new Integer(Sprite3D.MAX_CROP_DIMENSION));
        props.put("maxTransformsPerVertex", new Integer(4));
        props.put("numTextureUnits", new Integer(MAX_TEX_UNITS));
        return props;
    }

    public void bindTarget(Object target) {
        bindTarget(target, true, 0);
    }

    public void bindTarget(Object target, boolean depthBuffer, int hints) {
        if (target == null) {
            throw new NullPointerException();
        }
        if (boundTarget != null) {
            throw new IllegalStateException();
        }
        if ((hints & ~VALID_HINTS) != 0) {
            throw new IllegalArgumentException();
        }

        int[] viewport = new int[4];
        if (target instanceof Graphics) {
            Graphics g = (Graphics) target;
            nativeBindTarget(g, 0, 0, 0, null, depthBuffer, hints, viewport);
            this.boundGraphics = g;
            this.boundImage = null;
        } else if (target instanceof Image2D) {
            Image2D img = (Image2D) target;
            int fmt = img.getFormat();
            if (!img.isMutable() || (fmt != Image2D.RGB && fmt != Image2D.RGBA)) {
                throw new IllegalArgumentException();
            }
            nativeBindTarget(null, img.width, img.height, fmt, img.pixels, depthBuffer, hints, viewport);
            this.boundGraphics = null;
            this.boundImage = img;
        } else {
            throw new IllegalArgumentException();
        }

        this.boundTarget = target;
        this.depthBufferEnabled = depthBuffer;
        this.hints = hints;
        this.viewportX = viewport[0];
        this.viewportY = viewport[1];
        this.viewportWidth = viewport[2];
        this.viewportHeight = viewport[3];
    }

    public void releaseTarget() {
        if (boundTarget == null) {
            return;
        }
        if (boundGraphics != null) {
            nativeReleaseTarget(boundGraphics, 0, null);
        } else if (boundImage != null) {
            nativeReleaseTarget(null, boundImage.format, boundImage.pixels);
            boundImage.version++;
        }
        boundTarget = null;
        boundGraphics = null;
        boundImage = null;
    }

    public Object getTarget() {
        return boundTarget;
    }

    public boolean isDepthBufferEnabled() {
        return depthBufferEnabled;
    }

    public int getHints() {
        return hints;
    }

    public void setViewport(int x, int y, int width, int height) {
        if (width <= 0 || height <= 0 || width > 1024 || height > 1024) {
            throw new IllegalArgumentException();
        }
        this.viewportX = x;
        this.viewportY = y;
        this.viewportWidth = width;
        this.viewportHeight = height;
    }

    public int getViewportX() {
        return viewportX;
    }

    public int getViewportY() {
        return viewportY;
    }

    public int getViewportWidth() {
        return viewportWidth;
    }

    public int getViewportHeight() {
        return viewportHeight;
    }

    public void setDepthRange(float near, float far) {
        if (near < 0.0f || near > 1.0f || far < 0.0f || far > 1.0f) {
            throw new IllegalArgumentException();
        }
        this.depthRangeNear = near;
        this.depthRangeFar = far;
    }

    public float getDepthRangeNear() {
        return depthRangeNear;
    }

    public float getDepthRangeFar() {
        return depthRangeFar;
    }

    public void setCamera(Camera camera, Transform transform) {
        this.camera = camera;
        if (transform != null) {
            this.cameraTransform.set(transform);
            this.invCameraTransform.set(transform);
            this.invCameraTransform.invert();
        } else {
            this.cameraTransform.setIdentity();
            this.invCameraTransform.setIdentity();
        }
    }

    public Camera getCamera(Transform transform) {
        if (transform != null && camera != null) {
            transform.set(cameraTransform);
        }
        return camera;
    }

    public int addLight(Light light, Transform transform) {
        if (light == null) {
            throw new NullPointerException();
        }
        int idx = lightCount;
        if (idx == lights.length) {
            int nextCap = lights.length * 2;
            Light[] nextLights = new Light[nextCap];
            Transform[] nextTransforms = new Transform[nextCap];
            System.arraycopy(lights, 0, nextLights, 0, idx);
            System.arraycopy(lightTransforms, 0, nextTransforms, 0, idx);
            lights = nextLights;
            lightTransforms = nextTransforms;
        }
        lights[idx] = light;
        lightTransforms[idx] = transform != null ? new Transform(transform) : new Transform();
        lightCount = idx + 1;
        return idx;
    }

    public void setLight(int index, Light light, Transform transform) {
        if (index < 0 || index >= lightCount) {
            throw new IndexOutOfBoundsException();
        }
        lights[index] = light;
        lightTransforms[index] = transform != null ? new Transform(transform) : new Transform();
    }

    public void resetLights() {
        for (int i = 0; i < lightCount; i++) {
            lights[i] = null;
            lightTransforms[i] = null;
        }
        lightCount = 0;
    }

    public int getLightCount() {
        return lightCount;
    }

    public Light getLight(int index, Transform transform) {
        if (index < 0 || index >= lightCount) {
            throw new IndexOutOfBoundsException();
        }
        Light light = lights[index];
        if (transform != null && light != null) {
            transform.set(lightTransforms[index]);
        }
        return light;
    }

    public void clear(Background background) {
        if (boundTarget == null) {
            throw new IllegalStateException();
        }
        if (background == null) {
            nativeClear(viewportX, viewportY, viewportWidth, viewportHeight,
                true, 0x00000000, true, 0, 0, 0, null, 0, 0, 0, 0, Background.BORDER, Background.BORDER);
            return;
        }
        Image2D bgImg = background.isColorClearEnabled() ? background.getImage() : null;
        if (bgImg != null) {
            nativeClear(
                viewportX, viewportY, viewportWidth, viewportHeight,
                background.isColorClearEnabled(), background.getColor(),
                background.isDepthClearEnabled(),
                bgImg.format, bgImg.width, bgImg.height, bgImg.pixels,
                background.getCropX(), background.getCropY(),
                background.getCropWidth(), background.getCropHeight(),
                background.getImageModeX(), background.getImageModeY()
            );
        } else {
            nativeClear(
                viewportX, viewportY, viewportWidth, viewportHeight,
                background.isColorClearEnabled(), background.getColor(),
                background.isDepthClearEnabled(),
                0, 0, 0, null, 0, 0, 0, 0, Background.BORDER, Background.BORDER
            );
        }
    }

    public void render(World world) {
        if (world == null) {
            throw new NullPointerException();
        }
        if (boundTarget == null) {
            throw new IllegalStateException();
        }
        Camera activeCam = world.getActiveCamera();
        if (activeCam == null) {
            throw new IllegalStateException();
        }
        Transform camToWorld = new Transform();
        if (!activeCam.getTransformTo(world, camToWorld)) {
            throw new IllegalStateException();
        }
        setCamera(activeCam, camToWorld);
        clear(world.getBackground());

        // Collect all enabled lights in the world graph.
        resetLights();
        collectWorldLights(world, new Transform());

        // Traverse and render all visible meshes sorted by Appearance layer.
        renderSceneNode(world, new Transform(), 1.0f);
    }

    public void render(Node node, Transform transform) {
        if (node == null) {
            throw new NullPointerException();
        }
        if (boundTarget == null || camera == null) {
            throw new IllegalStateException();
        }
        if (!(node instanceof Mesh) && !(node instanceof Group) && !(node instanceof Sprite3D)) {
            throw new IllegalArgumentException();
        }
        Transform rootTransform = transform != null ? new Transform(transform) : new Transform();
        renderSceneNode(node, rootTransform, 1.0f);
    }

    private void collectWorldLights(Group group, Transform parentToWorld) {
        if (!group.isRenderingEnabled()) {
            return;
        }
        int count = group.getChildCount();
        Transform local = new Transform();
        for (int i = 0; i < count; i++) {
            Node child = group.getChild(i);
            if (!child.isRenderingEnabled()) {
                continue;
            }
            child.getCompositeTransform(local);
            Transform childToWorld = new Transform(parentToWorld);
            childToWorld.postMultiply(local);
            if (child instanceof Light) {
                addLight((Light) child, childToWorld);
            } else if (child instanceof Group) {
                collectWorldLights((Group) child, childToWorld);
            }
        }
    }

    private void renderSceneNode(Node root, Transform rootTransform, float rootAlpha) {
        if (!root.isRenderingEnabled()) {
            return;
        }
        int camScope = camera.getScope();
        // Collect render items into flat parallel arrays (avoids inner-class .class files).
        int cap = 16;
        Node[] nodes = new Node[cap];
        int[] submeshIndices = new int[cap];
        Transform[] transforms = new Transform[cap];
        int[] layers = new int[cap];
        float[] alphas = new float[cap];
        int[] countBox = new int[] { 0 };

        Object[] arrays = new Object[] { nodes, submeshIndices, transforms, layers, alphas };
        collectRenderItems(root, rootTransform, rootAlpha * root.getAlphaFactor(), camScope, arrays, countBox);

        nodes = (Node[]) arrays[0];
        submeshIndices = (int[]) arrays[1];
        transforms = (Transform[]) arrays[2];
        layers = (int[]) arrays[3];
        alphas = (float[]) arrays[4];
        int count = countBox[0];

        // Stable sort by layer, with REPLACE before blended draws in each layer.
        for (int i = 1; i < count; i++) {
            Node kn = nodes[i];
            int ksi = submeshIndices[i];
            Transform kt = transforms[i];
            int kl = layers[i];
            float ka = alphas[i];
            int j = i - 1;
            while (j >= 0 && layers[j] > kl) {
                nodes[j + 1] = nodes[j];
                submeshIndices[j + 1] = submeshIndices[j];
                transforms[j + 1] = transforms[j];
                layers[j + 1] = layers[j];
                alphas[j + 1] = alphas[j];
                j--;
            }
            nodes[j + 1] = kn;
            submeshIndices[j + 1] = ksi;
            transforms[j + 1] = kt;
            layers[j + 1] = kl;
            alphas[j + 1] = ka;
        }

        for (int i = 0; i < count; i++) {
            Node item = nodes[i];
            if (item instanceof Mesh) {
                Mesh mesh = (Mesh) item;
                int sub = submeshIndices[i];
                Appearance app = mesh.getAppearance(sub);
                if (app != null) {
                    VertexBuffer vb = mesh instanceof SkinnedMesh
                        ? ((SkinnedMesh) mesh).evaluateSkinnedBuffer()
                        : (mesh instanceof MorphingMesh
                            ? ((MorphingMesh) mesh).evaluateMorphedBuffer()
                            : mesh.getVertexBuffer());
                    renderInternal(
                        vb,
                        mesh.getIndexBuffer(sub),
                        app,
                        transforms[i],
                        mesh.getScope(),
                        alphas[i]
                    );
                }
            } else if (item instanceof Sprite3D) {
                renderSprite3D((Sprite3D) item, transforms[i], alphas[i]);
            }
        }
    }

    private void renderSprite3D(Sprite3D sprite, Transform spriteToWorld, float alpha) {
        camera.getProjection(scratchProjection);
        scratchModelView.set(invCameraTransform);
        scratchModelView.postMultiply(spriteToWorld);
        Appearance appearance = M3gSpriteQuad.prepare(sprite, scratchModelView, scratchProjection,
                                                       viewportWidth, viewportHeight);
        if (appearance != null) {
            if (spriteQuad == null) {
                spriteQuad = new M3gSpriteQuad();
            }
            drawGeometry(spriteQuad.vertices, spriteQuad.indices, appearance, sprite.getScope(), alpha);
        }
    }

    private void collectRenderItems(
        Node node,
        Transform nodeToWorld,
        float alpha,
        int camScope,
        Object[] arrays,
        int[] countBox
    ) {
        if (!node.isRenderingEnabled() || (!(node instanceof Group) && (node.getScope() & camScope) == 0)) {
            return;
        }
        if (node instanceof Mesh) {
            Mesh mesh = (Mesh) node;
            int subCount = mesh.getSubmeshCount();
            for (int s = 0; s < subCount; s++) {
                Appearance app = mesh.getAppearance(s);
                if (app == null) {
                    continue;
                }
                appendRenderItem(mesh, s, nodeToWorld, app, alpha, arrays, countBox);
            }
        } else if (node instanceof Sprite3D) {
            Sprite3D sprite = (Sprite3D) node;
            Appearance app = sprite.getAppearance();
            if (app != null) {
                appendRenderItem(sprite, 0, nodeToWorld, app, alpha, arrays, countBox);
            }
        } else if (node instanceof Group) {
            Group group = (Group) node;
            int childCount = group.getChildCount();
            Transform local = new Transform();
            for (int i = 0; i < childCount; i++) {
                Node child = group.getChild(i);
                if (!child.isRenderingEnabled()) {
                    continue;
                }
                child.getCompositeTransform(local);
                Transform childToWorld = new Transform(nodeToWorld);
                childToWorld.postMultiply(local);
                collectRenderItems(child, childToWorld, alpha * child.getAlphaFactor(), camScope, arrays, countBox);
            }
        }
    }

    private static void appendRenderItem(
        Node node,
        int submeshIndex,
        Transform nodeToWorld,
        Appearance appearance,
        float alpha,
        Object[] arrays,
        int[] countBox
    ) {
        int idx = countBox[0];
        Node[] nodes = (Node[]) arrays[0];
        if (idx == nodes.length) {
            int nextCap = nodes.length * 2;
            Node[] nn = new Node[nextCap];
            int[] ns = new int[nextCap];
            Transform[] nt = new Transform[nextCap];
            int[] nl = new int[nextCap];
            float[] na = new float[nextCap];
            System.arraycopy(nodes, 0, nn, 0, idx);
            System.arraycopy((int[]) arrays[1], 0, ns, 0, idx);
            System.arraycopy((Transform[]) arrays[2], 0, nt, 0, idx);
            System.arraycopy((int[]) arrays[3], 0, nl, 0, idx);
            System.arraycopy((float[]) arrays[4], 0, na, 0, idx);
            arrays[0] = nn;
            arrays[1] = ns;
            arrays[2] = nt;
            arrays[3] = nl;
            arrays[4] = na;
            nodes = nn;
        }
        nodes[idx] = node;
        ((int[]) arrays[1])[idx] = submeshIndex;
        ((Transform[]) arrays[2])[idx] = nodeToWorld;
        CompositingMode mode = appearance.getCompositingMode();
        int blended = mode == null || mode.getBlending() == CompositingMode.REPLACE ? 0 : 1;
        ((int[]) arrays[3])[idx] = 2 * appearance.getLayer() + blended;
        ((float[]) arrays[4])[idx] = alpha;
        countBox[0] = idx + 1;
    }

    public void render(VertexBuffer vertices, IndexBuffer triangles, Appearance appearance, Transform transform) {
        render(vertices, triangles, appearance, transform, -1);
    }

    public void render(
        VertexBuffer vertices,
        IndexBuffer triangles,
        Appearance appearance,
        Transform transform,
        int scope
    ) {
        renderInternal(vertices, triangles, appearance, transform, scope, 1.0f);
    }

    private void renderInternal(
        VertexBuffer vertices,
        IndexBuffer triangles,
        Appearance appearance,
        Transform transform,
        int scope,
        float alphaFactor
    ) {
        if (vertices == null || triangles == null || appearance == null) {
            throw new NullPointerException();
        }
        if (boundTarget == null || camera == null || vertices.positions == null) {
            throw new IllegalStateException();
        }
        if ((camera.getScope() & scope) == 0) {
            return;
        }
        // Compute projection and modelView = inv(cameraTransform) * modelTransform.
        camera.getProjection(scratchProjection);
        scratchModelView.set(invCameraTransform);
        if (transform != null) {
            scratchModelView.postMultiply(transform);
        }

        drawGeometry(vertices, triangles, appearance, scope, alphaFactor);
    }

    private void drawGeometry(
        VertexBuffer vertices, IndexBuffer triangles, Appearance appearance, int scope, float alphaFactor
    ) {
        VertexArray posArr = vertices.positions;
        int triIndexCount = triangles.getIndexCount();
        if (triIndexCount <= 0) {
            return;
        }
        if (scratchTriIndices.length < triIndexCount) {
            scratchTriIndices = new int[triIndexCount];
        } else if (triIndexCount < lastTriIndexCount) {
            for (int i = triIndexCount; i < lastTriIndexCount; i++) {
                scratchTriIndices[i] = -1;
            }
        }
        lastTriIndexCount = triIndexCount;
        triangles.getIndices(scratchTriIndices);

        PolygonMode pm = appearance.getPolygonMode();
        CompositingMode cm = appearance.getCompositingMode();
        Material mat = appearance.getMaterial();
        Fog fog = appearance.getFog();

        int cull = pm != null ? pm.getCulling() : PolygonMode.CULL_BACK;
        int winding = pm != null ? pm.getWinding() : PolygonMode.WINDING_CCW;
        int shading = pm != null ? pm.getShading() : PolygonMode.SHADE_SMOOTH;
        boolean persp = pm == null || pm.isPerspectiveCorrectionEnabled();
        boolean twoSided = pm != null && pm.isTwoSidedLightingEnabled();
        boolean localCam = pm != null && pm.isLocalCameraLightingEnabled();

        boolean depthTest = cm == null || cm.isDepthTestEnabled();
        boolean depthWrite = cm == null || cm.isDepthWriteEnabled();
        boolean colorWrite = cm == null || cm.isColorWriteEnabled();
        boolean alphaWrite = cm == null || cm.isAlphaWriteEnabled();
        int blendMode = cm != null ? cm.getBlending() : CompositingMode.REPLACE;
        float alphaThresh = cm != null ? cm.getAlphaThreshold() : 0.0f;
        float offsetFactor = cm != null ? cm.getDepthOffsetFactor() : 0.0f;
        float offsetUnits = cm != null ? cm.getDepthOffsetUnits() : 0.0f;

        boolean lightingEnabled = mat != null;
        boolean colorMat = mat != null && mat.isVertexColorTrackingEnabled();
        boolean fogEnabled = fog != null;
        boolean fogExp = fog != null && fog.getMode() == Fog.EXPONENTIAL;

        int flags = 0;
        if (depthTest) flags |= 1 << 0;
        if (depthWrite) flags |= 1 << 1;
        if (colorWrite) flags |= 1 << 2;
        if (alphaWrite) flags |= 1 << 3;
        if (persp) flags |= 1 << 4;
        if (twoSided) flags |= 1 << 5;
        if (localCam) flags |= 1 << 6;
        if (lightingEnabled) flags |= 1 << 7;
        if (colorMat) flags |= 1 << 8;
        if (fogEnabled) flags |= 1 << 9;
        if (fogExp) flags |= 1 << 10;

        VertexArray normArr = vertices.normals;
        VertexArray colArr = vertices.colors;

        stateInts[0] = viewportX;
        stateInts[1] = viewportY;
        stateInts[2] = viewportWidth;
        stateInts[3] = viewportHeight;
        stateInts[4] = cull;
        stateInts[5] = winding;
        stateInts[6] = shading;
        stateInts[7] = flags;
        stateInts[8] = blendMode;
        int defColor = vertices.defaultColor;
        if (alphaFactor < 1.0f) {
            int a = (int) (((defColor >>> 24) & 0xff) * alphaFactor + 0.5f);
            if (a < 0) a = 0;
            if (a > 255) a = 255;
            defColor = (a << 24) | (defColor & 0x00ffffff);
        }
        stateInts[9] = defColor;
        stateInts[10] = posArr.vertexCount;
        stateInts[11] = posArr.componentSize;
        stateInts[12] = normArr != null ? normArr.componentSize : 0;
        byte[] colBytes = colArr != null ? colArr.byteValues : null;
        int colComps = colArr != null ? colArr.componentCount : 0;
        if (colBytes != null && alphaFactor < 1.0f && (colComps == 3 || colComps == 4)) {
            int vc = posArr.vertexCount;
            if (colBytes.length >= vc * colComps) {
                byte[] scaled = new byte[vc * 4];
                for (int v = 0; v < vc; v++) {
                    int so = v * colComps;
                    int doff = v * 4;
                    scaled[doff] = colBytes[so];
                    scaled[doff + 1] = colBytes[so + 1];
                    scaled[doff + 2] = colBytes[so + 2];
                    int srcA = colComps == 4 ? (colBytes[so + 3] & 0xff) : 255;
                    int a = (int) (srcA * alphaFactor + 0.5f);
                    if (a < 0) a = 0;
                    if (a > 255) a = 255;
                    scaled[doff + 3] = (byte) a;
                }
                colBytes = scaled;
                colComps = 4;
            }
        }
        stateInts[13] = colComps;

        scratchProjection.writeColumnMajor(stateFloats, 0);
        scratchModelView.writeColumnMajor(stateFloats, 16);
        stateFloats[32] = depthRangeNear;
        stateFloats[33] = depthRangeFar;
        stateFloats[34] = alphaThresh;
        stateFloats[35] = offsetFactor;
        stateFloats[36] = offsetUnits;
        stateFloats[37] = vertices.posScale;
        stateFloats[38] = vertices.posBias[0];
        stateFloats[39] = vertices.posBias[1];
        stateFloats[40] = vertices.posBias[2];

        // Material floats [41..58]
        if (mat != null) {
            writeRgbFloats(mat.getColor(Material.AMBIENT), 1.0f, stateFloats, 41);
            int diff = mat.getColor(Material.DIFFUSE);
            writeRgbFloats(diff, (((diff >>> 24) & 0xff) / 255.0f) * alphaFactor, stateFloats, 45);
            writeRgbFloats(mat.getColor(Material.SPECULAR), 1.0f, stateFloats, 49);
            writeRgbFloats(mat.getColor(Material.EMISSIVE), 1.0f, stateFloats, 53);
            stateFloats[57] = mat.getShininess();
        } else {
            for (int i = 41; i < 58; i++) stateFloats[i] = 0.0f;
        }

        // Fog floats [58..65]
        if (fog != null) {
            writeRgbFloats(fog.getColor(), 1.0f, stateFloats, 58);
            stateFloats[62] = fog.getNearDistance();
            stateFloats[63] = fog.getFarDistance();
            stateFloats[64] = fog.getDensity();
        } else {
            for (int i = 58; i < 65; i++) stateFloats[i] = 0.0f;
        }

        // Texture units [0..MAX_TEX_UNITS]
        VertexArray[] uvArrs = scratchUvArrs;
        byte[] texture0 = null, texture1 = null;
        for (int u = 0; u < MAX_TEX_UNITS; u++) {
            int iBase = 15 + u * 13;
            int fBase = 65 + u * 24;
            Texture2D tex = appearance.getTexture(u);
            VertexArray uv = vertices.texCoords[u];
            if (tex != null && tex.getImage() != null && uv != null) {
                Image2D img = tex.getImage();
                if (u == 0) texture0 = img.pixels;
                else texture1 = img.pixels;
                uvArrs[u] = uv;
                stateInts[iBase] = 1;
                stateInts[iBase + 1] = img.width;
                stateInts[iBase + 2] = tex.getWrappingS();
                stateInts[iBase + 3] = tex.getWrappingT();
                stateInts[iBase + 4] = tex.getLevelFilter();
                stateInts[iBase + 5] = tex.getImageFilter();
                stateInts[iBase + 6] = tex.getBlending();
                stateInts[iBase + 7] = uv.componentSize;
                stateInts[iBase + 8] = uv.componentCount;
                stateInts[iBase + 9] = (int) img.version;
                stateInts[iBase + 10] = (int) (img.version >>> 32);
                stateInts[iBase + 11] = img.height;
                stateInts[iBase + 12] = img.format;

                tex.getCompositeTransform(scratchTexTransform);
                scratchTexTransform.writeColumnMajor(stateFloats, fBase);
                writeRgbFloats(tex.getBlendColor(), 1.0f, stateFloats, fBase + 16);
                stateFloats[fBase + 20] = vertices.texScale[u];
                stateFloats[fBase + 21] = vertices.texBias[u][0];
                stateFloats[fBase + 22] = vertices.texBias[u][1];
                stateFloats[fBase + 23] = vertices.texBias[u][2];
            } else {
                uvArrs[u] = null;
                stateInts[iBase] = 0;
            }
        }

        // Lights (transformed into eye space via invCameraTransform * lightTransform)
        int activeLights = 0;
        if (lightingEnabled) {
            for (int i = 0; i < lightCount && activeLights < MAX_LIGHTS; i++) {
                Light light = lights[i];
                if (light == null || !light.isRenderingEnabled() || (light.getScope() & scope) == 0) {
                    continue;
                }
                Transform lt = lightTransforms[i];
                scratchModelView.set(invCameraTransform);
                scratchModelView.postMultiply(lt);

                int mode = light.getMode();
                stateInts[41 + activeLights] = mode;
                int fBase = 113 + activeLights * 20;

                if (mode == Light.DIRECTIONAL) {
                    // M3G directional light shines along local -Z; OpenGL direction points toward light (+Z).
                    scratchVec[0] = 0.0f;
                    scratchVec[1] = 0.0f;
                    scratchVec[2] = 1.0f;
                    scratchVec[3] = 0.0f;
                    scratchModelView.transform(scratchVec);
                    stateFloats[fBase] = scratchVec[0];
                    stateFloats[fBase + 1] = scratchVec[1];
                    stateFloats[fBase + 2] = scratchVec[2];
                    stateFloats[fBase + 3] = 0.0f;
                } else {
                    scratchVec[0] = 0.0f;
                    scratchVec[1] = 0.0f;
                    scratchVec[2] = 0.0f;
                    scratchVec[3] = 1.0f;
                    scratchModelView.transform(scratchVec);
                    stateFloats[fBase] = scratchVec[0];
                    stateFloats[fBase + 1] = scratchVec[1];
                    stateFloats[fBase + 2] = scratchVec[2];
                    stateFloats[fBase + 3] = 1.0f;
                }

                // Spot direction = local -Z in eye space.
                scratchVec[0] = 0.0f;
                scratchVec[1] = 0.0f;
                scratchVec[2] = -1.0f;
                scratchVec[3] = 0.0f;
                scratchModelView.transform(scratchVec);
                stateFloats[fBase + 4] = scratchVec[0];
                stateFloats[fBase + 5] = scratchVec[1];
                stateFloats[fBase + 6] = scratchVec[2];
                stateFloats[fBase + 7] = light.getSpotExponent();
                stateFloats[fBase + 8] = light.getSpotAngle();

                int rgb = light.getColor();
                float intensity = light.getIntensity();
                stateFloats[fBase + 9] = (((rgb >>> 16) & 0xff) / 255.0f) * intensity;
                stateFloats[fBase + 10] = (((rgb >>> 8) & 0xff) / 255.0f) * intensity;
                stateFloats[fBase + 11] = ((rgb & 0xff) / 255.0f) * intensity;
                stateFloats[fBase + 12] = intensity;
                stateFloats[fBase + 13] = light.getConstantAttenuation();
                stateFloats[fBase + 14] = light.getLinearAttenuation();
                stateFloats[fBase + 15] = light.getQuadraticAttenuation();
                activeLights++;
            }
        }
        stateInts[14] = activeLights;

        nativeDrawBatch(
            stateInts, stateFloats,
            posArr.byteValues, posArr.shortValues,
            normArr != null ? normArr.byteValues : null, normArr != null ? normArr.shortValues : null,
            colBytes,
            uvArrs[0] != null ? uvArrs[0].byteValues : null, uvArrs[0] != null ? uvArrs[0].shortValues : null,
            uvArrs[1] != null ? uvArrs[1].byteValues : null, uvArrs[1] != null ? uvArrs[1].shortValues : null,
            scratchTriIndices, texture0, texture1
        );
    }

    private static void writeRgbFloats(int rgb, float alpha, float[] dst, int offset) {
        dst[offset] = ((rgb >>> 16) & 0xff) / 255.0f;
        dst[offset + 1] = ((rgb >>> 8) & 0xff) / 255.0f;
        dst[offset + 2] = (rgb & 0xff) / 255.0f;
        dst[offset + 3] = alpha;
    }

    private static native void nativeBindTarget(
        Graphics graphics, int imgWidth, int imgHeight, int imgFormat, byte[] imgPixels,
        boolean depthBuffer, int hints, int[] outDims
    );

    private static native void nativeReleaseTarget(Graphics graphics, int imgFormat, byte[] imgPixels);

    private static native void nativeClear(
        int vpX, int vpY, int vpW, int vpH, boolean clearColor, int argb, boolean clearDepth,
        int bgFormat, int bgW, int bgH, byte[] bgPixels,
        int cropX, int cropY, int cropW, int cropH, int modeX, int modeY
    );

    private static native void nativeDrawBatch(
        int[] stateInts, float[] stateFloats,
        byte[] posBytes, short[] posShorts, byte[] normBytes, short[] normShorts, byte[] colorBytes,
        byte[] uv0Bytes, short[] uv0Shorts, byte[] uv1Bytes, short[] uv1Shorts,
        int[] triIndices, byte[] texture0, byte[] texture1
    );
}
