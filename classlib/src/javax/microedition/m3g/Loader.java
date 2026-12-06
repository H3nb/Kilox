// SPDX-License-Identifier: GPL-3.0-only
package javax.microedition.m3g;

import java.io.IOException;
import java.io.InputStream;
import java.util.Hashtable;
import javax.microedition.lcdui.Image;

/**
 * Clean-room JSR-184 M3G 1.1 binary Loader (.m3g sections, zlib, external refs, and image fallback).
 */
public class Loader {
    private Loader() {}

    public static Object3D[] load(String name) throws IOException {
        if (name == null) {
            throw new NullPointerException();
        }
        String resPath = name.startsWith("/") ? name : new StringBuffer().append('/').append(name).toString();
        InputStream in = Loader.class.getResourceAsStream(resPath);
        if (in == null && !name.equals(resPath)) {
            in = Loader.class.getResourceAsStream(name);
        }
        if (in == null) {
            throw new IOException("M3G resource not found");
        }
        byte[] data;
        try {
            data = readAllBytes(in);
        } finally {
            in.close();
        }
        return loadInternal(data, 0, baseDir(resPath));
    }

    public static Object3D[] load(byte[] data, int offset) throws IOException {
        if (data == null) {
            throw new NullPointerException();
        }
        if (offset < 0 || offset >= data.length) {
            throw new IndexOutOfBoundsException();
        }
        return loadInternal(data, offset, "/");
    }

    private static Object3D[] loadInternal(byte[] data, int offset, String baseDir) throws IOException {
        if (M3gFile.matches(data, offset)) {
            try {
                return parseM3g(data, new M3gFile(data, offset), baseDir);
            } catch (RuntimeException e) {
                throw new IOException("Invalid M3G object data");
            }
        }
        try {
            Image img = Image.createImage(data, offset, data.length - offset);
            return new Object3D[] { new Image2D(M3gPng.imageFormat(data, offset), img) };
        } catch (RuntimeException e) {
            throw new IOException("Invalid M3G or image stream");
        }
    }

    private static Object3D[] parseM3g(byte[] data, M3gFile file, String baseDir) throws IOException {
        // Slot 0 is null and slot 1 belongs to the file header.
        Object3D[] table = new Object3D[64];
        boolean[] referenced = new boolean[64];
        boolean[] isRealObject = new boolean[64];
        int tableLen = 2;

        while (file.next()) {
            if (file.uncompressedLength == 0) continue;
            byte[] secBytes = data;
            int secOffset = file.payloadStart;
            int secEnd = secOffset + file.payloadLength;
            if (file.compression == 1) {
                secBytes = nativeZlibInflate(data, secOffset, file.payloadLength, file.uncompressedLength);
                secOffset = 0;
                secEnd = secBytes.length;
            }
            int[] sc = new int[] { secOffset };
            while (sc[0] < secEnd) {
                if (secEnd - sc[0] < 5) {
                    throw new IOException("Truncated M3G object header");
                }
                int objectType = secBytes[sc[0]++] & 0xff;
                int objLen = readIntLE(secBytes, sc);
                if (objLen < 0 || objLen > secEnd - sc[0]) {
                    throw new IOException("Invalid M3G object length");
                }
                int objEnd = sc[0] + objLen;

                if (tableLen == table.length) {
                    int next = table.length * 2;
                    Object3D[] nt = new Object3D[next];
                    boolean[] nr = new boolean[next];
                    boolean[] ni = new boolean[next];
                    System.arraycopy(table, 0, nt, 0, tableLen);
                    System.arraycopy(referenced, 0, nr, 0, tableLen);
                    System.arraycopy(isRealObject, 0, ni, 0, tableLen);
                    table = nt;
                    referenced = nr;
                    isRealObject = ni;
                }

                if (objectType == 0) {
                    throw new IOException("Duplicate M3G header object");
                } else if (objectType == 255) {
                    // ExternalReference: UTF-8 null-terminated URI.
                    String uri = readUtf8NullTerminated(secBytes, sc, objEnd);
                    String resolved = resolveUri(baseDir, uri);
                    Object3D[] ext = load(resolved);
                    table[tableLen] = ext.length > 0 ? ext[0] : null;
                    isRealObject[tableLen] = false;
                    tableLen++;
                    sc[0] = objEnd;
                } else {
                    Object3D obj = parseObject(objectType, secBytes, sc, objEnd, table, referenced, tableLen);
                    if (sc[0] > objEnd) throw new IOException("M3G object exceeded its declared length");
                    sc[0] = objEnd;
                    table[tableLen] = obj;
                    isRealObject[tableLen] = (obj != null);
                    tableLen++;
                }
            }
        }

        int rootCount = 0;
        for (int i = 1; i < tableLen; i++) {
            if (isRealObject[i] && !referenced[i]) {
                rootCount++;
            }
        }
        Object3D[] roots = new Object3D[rootCount];
        int out = 0;
        for (int i = 1; i < tableLen; i++) {
            if (isRealObject[i] && !referenced[i]) {
                roots[out++] = table[i];
            }
        }
        return roots;
    }

    private static Object3D parseObject(
        int type, byte[] b, int[] c, int end,
        Object3D[] table, boolean[] referenced, int tableLen
    ) throws IOException {
        // Every Object3D starts with userID, animationTracks[], userParameterCount.
        int userID = readIntLE(b, c);
        int trackCount = readIntLE(b, c);
        AnimationTrack[] tracks = trackCount > 0 ? new AnimationTrack[trackCount] : null;
        for (int i = 0; i < trackCount; i++) {
            Object3D ref = readRef(b, c, table, referenced, tableLen);
            if (ref instanceof AnimationTrack) {
                tracks[i] = (AnimationTrack) ref;
            }
        }
        int userParamCount = readIntLE(b, c);
        Hashtable userParams = null;
        if (userParamCount > 0) {
            userParams = new Hashtable(userParamCount);
            for (int i = 0; i < userParamCount; i++) {
                int paramId = readIntLE(b, c);
                int vLen = readIntLE(b, c);
                if (vLen < 0 || c[0] + vLen > end) {
                    throw new IOException("Truncated user parameter");
                }
                byte[] value = new byte[vLen];
                System.arraycopy(b, c[0], value, 0, vLen);
                c[0] += vLen;
                userParams.put(new Integer(paramId), value);
            }
        }

        Object3D obj;
        switch (type) {
            case 1: obj = parseAnimationController(b, c); break;
            case 2: obj = parseAnimationTrack(b, c, table, referenced, tableLen); break;
            case 3: obj = parseAppearance(b, c, table, referenced, tableLen); break;
            case 4: obj = parseBackground(b, c, table, referenced, tableLen); break;
            case 5: obj = parseCamera(b, c, table, referenced, tableLen); break;
            case 6: obj = parseCompositingMode(b, c); break;
            case 7: obj = parseFog(b, c); break;
            case 8: obj = parsePolygonMode(b, c); break;
            case 9: obj = parseGroup(b, c, table, referenced, tableLen); break;
            case 10: obj = parseImage2D(b, c); break;
            case 11: obj = parseTriangleStripArray(b, c); break;
            case 12: obj = parseLight(b, c, table, referenced, tableLen); break;
            case 13: obj = parseMaterial(b, c); break;
            case 14: obj = parseMesh(b, c, table, referenced, tableLen); break;
            case 15: obj = parseMorphingMesh(b, c, table, referenced, tableLen); break;
            case 16: obj = parseSkinnedMesh(b, c, table, referenced, tableLen); break;
            case 17: obj = parseTexture2D(b, c, table, referenced, tableLen); break;
            case 18: obj = parseSprite3D(b, c, table, referenced, tableLen); break;
            case 19: obj = parseKeyframeSequence(b, c); break;
            case 20: obj = parseVertexArray(b, c); break;
            case 21: obj = parseVertexBuffer(b, c, table, referenced, tableLen); break;
            case 22: obj = parseWorld(b, c, table, referenced, tableLen); break;
            default:
                throw new IOException("Unsupported M3G object type");
        }

        obj.setUserID(userID);
        if (userParams != null) {
            obj.setUserObject(userParams);
        }
        if (tracks != null) {
            for (int i = 0; i < tracks.length; i++) {
                if (tracks[i] != null) {
                    obj.addAnimationTrack(tracks[i]);
                }
            }
        }
        return obj;
    }

    private static void readTransformableFields(Transformable t, byte[] b, int[] c) {
        boolean hasComp = readBool(b, c);
        if (hasComp) {
            float tx = readFloatLE(b, c);
            float ty = readFloatLE(b, c);
            float tz = readFloatLE(b, c);
            float sx = readFloatLE(b, c);
            float sy = readFloatLE(b, c);
            float sz = readFloatLE(b, c);
            float angle = readFloatLE(b, c);
            float ax = readFloatLE(b, c);
            float ay = readFloatLE(b, c);
            float az = readFloatLE(b, c);
            t.setTranslation(tx, ty, tz);
            t.setScale(sx, sy, sz);
            if (angle != 0.0f && (ax != 0.0f || ay != 0.0f || az != 0.0f)) {
                t.setOrientation(angle, ax, ay, az);
            }
        }
        boolean hasGen = readBool(b, c);
        if (hasGen) {
            float[] m = new float[16];
            for (int i = 0; i < 16; i++) m[i] = readFloatLE(b, c);
            Transform tr = new Transform();
            tr.set(m);
            t.setTransform(tr);
        }
    }

    private static void readNodeFields(
        Node n, byte[] b, int[] c, Object3D[] table, boolean[] referenced, int tableLen
    ) throws IOException {
        readTransformableFields(n, b, c);
        n.setRenderingEnable(readBool(b, c));
        n.setPickingEnable(readBool(b, c));
        int alphaByte = b[c[0]++] & 0xff;
        n.setAlphaFactor((float) alphaByte / 255.0f);
        n.setScope(readIntLE(b, c));
        boolean hasAlignment = readBool(b, c);
        if (hasAlignment) {
            int zTarget = b[c[0]++] & 0xff;
            int yTarget = b[c[0]++] & 0xff;
            Node zRef = (Node) readRef(b, c, table, referenced, tableLen);
            Node yRef = (Node) readRef(b, c, table, referenced, tableLen);
            n.setAlignment(zRef, zTarget, yRef, yTarget);
        }
    }

    private static AnimationController parseAnimationController(byte[] b, int[] c) {
        AnimationController ac = new AnimationController();
        float speed = readFloatLE(b, c);
        float weight = readFloatLE(b, c);
        int activeStart = readIntLE(b, c);
        int activeEnd = readIntLE(b, c);
        float refSeq = readFloatLE(b, c);
        int refWorld = readIntLE(b, c);
        ac.setWeight(weight);
        ac.setActiveInterval(activeStart, activeEnd);
        ac.setPosition(refSeq, refWorld);
        ac.setSpeed(speed, refWorld);
        return ac;
    }

    private static AnimationTrack parseAnimationTrack(
        byte[] b, int[] c, Object3D[] table, boolean[] referenced, int tableLen
    ) throws IOException {
        KeyframeSequence seq = (KeyframeSequence) readRef(b, c, table, referenced, tableLen);
        AnimationController ctrl = (AnimationController) readRef(b, c, table, referenced, tableLen);
        int prop = readIntLE(b, c);
        AnimationTrack track = new AnimationTrack(seq, prop);
        track.setController(ctrl);
        return track;
    }

    private static Appearance parseAppearance(
        byte[] b, int[] c, Object3D[] table, boolean[] referenced, int tableLen
    ) throws IOException {
        Appearance app = new Appearance();
        app.setLayer(b[c[0]++]);
        app.setCompositingMode((CompositingMode) readRef(b, c, table, referenced, tableLen));
        app.setFog((Fog) readRef(b, c, table, referenced, tableLen));
        app.setPolygonMode((PolygonMode) readRef(b, c, table, referenced, tableLen));
        app.setMaterial((Material) readRef(b, c, table, referenced, tableLen));
        int texCount = readIntLE(b, c);
        for (int i = 0; i < texCount; i++) {
            Texture2D tex = (Texture2D) readRef(b, c, table, referenced, tableLen);
            if (i < Appearance.MAX_TEX_UNITS) {
                app.setTexture(i, tex);
            }
        }
        return app;
    }

    private static Background parseBackground(
        byte[] b, int[] c, Object3D[] table, boolean[] referenced, int tableLen
    ) throws IOException {
        Background bg = new Background();
        bg.setColor(readRgbaAsArgb(b, c));
        bg.setImage((Image2D) readRef(b, c, table, referenced, tableLen));
        int modeX = b[c[0]++] & 0xff;
        int modeY = b[c[0]++] & 0xff;
        if (modeX != Background.BORDER && modeX != Background.REPEAT) modeX = Background.BORDER;
        if (modeY != Background.BORDER && modeY != Background.REPEAT) modeY = Background.BORDER;
        bg.setImageMode(modeX, modeY);
        int cx = readIntLE(b, c);
        int cy = readIntLE(b, c);
        int cw = readIntLE(b, c);
        int ch = readIntLE(b, c);
        if (cw < 0) cw = 0;
        if (ch < 0) ch = 0;
        bg.setCrop(cx, cy, cw, ch);
        bg.setDepthClearEnable(readBool(b, c));
        bg.setColorClearEnable(readBool(b, c));
        return bg;
    }

    private static Camera parseCamera(
        byte[] b, int[] c, Object3D[] table, boolean[] referenced, int tableLen
    ) throws IOException {
        Camera cam = new Camera();
        readNodeFields(cam, b, c, table, referenced, tableLen);
        int projType = b[c[0]++] & 0xff;
        if (projType == Camera.GENERIC) {
            float[] m = new float[16];
            for (int i = 0; i < 16; i++) m[i] = readFloatLE(b, c);
            Transform tr = new Transform();
            tr.set(m);
            cam.setGeneric(tr);
        } else {
            float fovy = readFloatLE(b, c);
            float aspect = readFloatLE(b, c);
            float near = readFloatLE(b, c);
            float far = readFloatLE(b, c);
            if (projType == Camera.PERSPECTIVE) {
                cam.setPerspective(fovy, aspect, near, far);
            } else {
                cam.setParallel(fovy, aspect, near, far);
            }
        }
        return cam;
    }

    private static CompositingMode parseCompositingMode(byte[] b, int[] c) {
        CompositingMode cm = new CompositingMode();
        cm.setDepthTestEnable(readBool(b, c));
        cm.setDepthWriteEnable(readBool(b, c));
        cm.setColorWriteEnable(readBool(b, c));
        cm.setAlphaWriteEnable(readBool(b, c));
        cm.setBlending(b[c[0]++] & 0xff);
        cm.setAlphaThreshold((float) (b[c[0]++] & 0xff) / 255.0f);
        float factor = readFloatLE(b, c);
        float units = readFloatLE(b, c);
        cm.setDepthOffset(factor, units);
        return cm;
    }

    private static Fog parseFog(byte[] b, int[] c) {
        Fog fog = new Fog();
        fog.setColor(readRgbAsInt(b, c));
        int mode = b[c[0]++] & 0xff;
        fog.setMode(mode);
        if (mode == Fog.EXPONENTIAL) {
            fog.setDensity(readFloatLE(b, c));
        } else {
            float near = readFloatLE(b, c);
            float far = readFloatLE(b, c);
            fog.setLinear(near, far);
        }
        return fog;
    }

    private static PolygonMode parsePolygonMode(byte[] b, int[] c) {
        PolygonMode pm = new PolygonMode();
        pm.setCulling(b[c[0]++] & 0xff);
        pm.setShading(b[c[0]++] & 0xff);
        pm.setWinding(b[c[0]++] & 0xff);
        pm.setTwoSidedLightingEnable(readBool(b, c));
        pm.setLocalCameraLightingEnable(readBool(b, c));
        pm.setPerspectiveCorrectionEnable(readBool(b, c));
        return pm;
    }

    private static Group parseGroup(
        byte[] b, int[] c, Object3D[] table, boolean[] referenced, int tableLen
    ) throws IOException {
        Group g = new Group();
        readGroupChildren(g, b, c, table, referenced, tableLen);
        return g;
    }

    private static void readGroupChildren(
        Group g, byte[] b, int[] c, Object3D[] table, boolean[] referenced, int tableLen
    ) throws IOException {
        readNodeFields(g, b, c, table, referenced, tableLen);
        int childCount = readIntLE(b, c);
        for (int i = 0; i < childCount; i++) {
            Node child = (Node) readRef(b, c, table, referenced, tableLen);
            if (child != null) {
                g.addChild(child);
            }
        }
    }

    private static Image2D parseImage2D(byte[] b, int[] c) throws IOException {
        int format = b[c[0]++] & 0xff;
        boolean isMutable = readBool(b, c);
        int width = readIntLE(b, c);
        int height = readIntLE(b, c);
        if (isMutable) {
            return new Image2D(format, width, height);
        }
        int palLen = readIntLE(b, c);
        byte[] palette = palLen > 0 ? readByteSlice(b, c, palLen) : null;
        int pxLen = readIntLE(b, c);
        byte[] pixels = readByteSlice(b, c, pxLen);
        if (palette != null) {
            return new Image2D(format, width, height, pixels, palette);
        }
        return new Image2D(format, width, height, pixels);
    }

    private static TriangleStripArray parseTriangleStripArray(byte[] b, int[] c) throws IOException {
        int encoding = b[c[0]++] & 0xff;
        int firstIndex = 0;
        int[] explicit = null;
        if (encoding == 0) {
            firstIndex = readIntLE(b, c);
        } else if (encoding == 1) {
            firstIndex = b[c[0]++] & 0xff;
        } else if (encoding == 2) {
            firstIndex = readUShortLE(b, c);
        } else if (encoding == 128 || encoding == 129 || encoding == 130) {
            int count = readIntLE(b, c);
            explicit = new int[count];
            int o = c[0];
            if (encoding == 128) {
                for (int i = 0; i < count; i++) {
                    explicit[i] = (b[o] & 0xff)
                        | ((b[o + 1] & 0xff) << 8)
                        | ((b[o + 2] & 0xff) << 16)
                        | ((b[o + 3] & 0xff) << 24);
                    o += 4;
                }
            } else if (encoding == 129) {
                for (int i = 0; i < count; i++) {
                    explicit[i] = b[o++] & 0xff;
                }
            } else {
                for (int i = 0; i < count; i++) {
                    explicit[i] = (b[o] & 0xff) | ((b[o + 1] & 0xff) << 8);
                    o += 2;
                }
            }
            c[0] = o;
        } else {
            throw new IOException("Unsupported TriangleStripArray encoding");
        }
        int stripCount = readIntLE(b, c);
        int[] stripLens = new int[stripCount];
        for (int i = 0; i < stripCount; i++) {
            stripLens[i] = readIntLE(b, c);
        }
        return explicit != null
            ? new TriangleStripArray(explicit, stripLens)
            : new TriangleStripArray(firstIndex, stripLens);
    }

    private static Light parseLight(
        byte[] b, int[] c, Object3D[] table, boolean[] referenced, int tableLen
    ) throws IOException {
        Light light = new Light();
        readNodeFields(light, b, c, table, referenced, tableLen);
        float attC = readFloatLE(b, c);
        float attL = readFloatLE(b, c);
        float attQ = readFloatLE(b, c);
        if (attC < 0.0f) attC = 0.0f;
        if (attL < 0.0f) attL = 0.0f;
        if (attQ < 0.0f) attQ = 0.0f;
        if (attC == 0.0f && attL == 0.0f && attQ == 0.0f) attC = 1.0f;
        light.setAttenuation(attC, attL, attQ);
        light.setColor(readRgbAsInt(b, c));
        light.setMode(b[c[0]++] & 0xff);
        light.setIntensity(readFloatLE(b, c));
        float spotAngle = readFloatLE(b, c);
        if (spotAngle < 0.0f) spotAngle = 0.0f;
        if (spotAngle > 90.0f) spotAngle = 90.0f;
        light.setSpotAngle(spotAngle);
        float spotExp = readFloatLE(b, c);
        if (spotExp < 0.0f) spotExp = 0.0f;
        if (spotExp > 128.0f) spotExp = 128.0f;
        light.setSpotExponent(spotExp);
        return light;
    }

    private static Material parseMaterial(byte[] b, int[] c) {
        Material mat = new Material();
        mat.setColor(Material.AMBIENT, readRgbAsInt(b, c));
        mat.setColor(Material.DIFFUSE, readRgbaAsArgb(b, c));
        mat.setColor(Material.EMISSIVE, readRgbAsInt(b, c));
        mat.setColor(Material.SPECULAR, readRgbAsInt(b, c));
        float shininess = readFloatLE(b, c);
        if (shininess < 0.0f) shininess = 0.0f;
        if (shininess > 128.0f) shininess = 128.0f;
        mat.setShininess(shininess);
        mat.setVertexColorTrackingEnable(readBool(b, c));
        return mat;
    }

    private static Mesh parseMesh(
        byte[] b, int[] c, Object3D[] table, boolean[] referenced, int tableLen
    ) throws IOException {
        Node temp = new Group();
        readNodeFields(temp, b, c, table, referenced, tableLen);
        VertexBuffer vb = (VertexBuffer) readRef(b, c, table, referenced, tableLen);
        int subCount = readIntLE(b, c);
        IndexBuffer[] subs = new IndexBuffer[subCount];
        Appearance[] apps = new Appearance[subCount];
        for (int i = 0; i < subCount; i++) {
            subs[i] = (IndexBuffer) readRef(b, c, table, referenced, tableLen);
            apps[i] = (Appearance) readRef(b, c, table, referenced, tableLen);
        }
        Mesh mesh = new Mesh(vb, subs, apps);
        temp.copyNodeTo(mesh);
        return mesh;
    }

    private static MorphingMesh parseMorphingMesh(
        byte[] b, int[] c, Object3D[] table, boolean[] referenced, int tableLen
    ) throws IOException {
        Node temp = new Group();
        readNodeFields(temp, b, c, table, referenced, tableLen);
        VertexBuffer vb = (VertexBuffer) readRef(b, c, table, referenced, tableLen);
        int subCount = readIntLE(b, c);
        IndexBuffer[] subs = new IndexBuffer[subCount];
        Appearance[] apps = new Appearance[subCount];
        for (int i = 0; i < subCount; i++) {
            subs[i] = (IndexBuffer) readRef(b, c, table, referenced, tableLen);
            apps[i] = (Appearance) readRef(b, c, table, referenced, tableLen);
        }
        int targetCount = readIntLE(b, c);
        VertexBuffer[] targets = new VertexBuffer[targetCount];
        float[] weights = new float[targetCount];
        for (int i = 0; i < targetCount; i++) {
            targets[i] = (VertexBuffer) readRef(b, c, table, referenced, tableLen);
            weights[i] = readFloatLE(b, c);
        }
        MorphingMesh mm = new MorphingMesh(vb, targets, subs, apps);
        temp.copyNodeTo(mm);
        mm.setWeights(weights);
        return mm;
    }

    private static SkinnedMesh parseSkinnedMesh(
        byte[] b, int[] c, Object3D[] table, boolean[] referenced, int tableLen
    ) throws IOException {
        Node temp = new Group();
        readNodeFields(temp, b, c, table, referenced, tableLen);
        VertexBuffer vb = (VertexBuffer) readRef(b, c, table, referenced, tableLen);
        int subCount = readIntLE(b, c);
        IndexBuffer[] subs = new IndexBuffer[subCount];
        Appearance[] apps = new Appearance[subCount];
        for (int i = 0; i < subCount; i++) {
            subs[i] = (IndexBuffer) readRef(b, c, table, referenced, tableLen);
            apps[i] = (Appearance) readRef(b, c, table, referenced, tableLen);
        }
        Group skeleton = (Group) readRef(b, c, table, referenced, tableLen);
        SkinnedMesh sm = new SkinnedMesh(vb, subs, apps, skeleton);
        temp.copyNodeTo(sm);
        int boneCount = readIntLE(b, c);
        for (int i = 0; i < boneCount; i++) {
            Node bone = (Node) readRef(b, c, table, referenced, tableLen);
            int first = readIntLE(b, c);
            int count = readIntLE(b, c);
            int weight = readIntLE(b, c);
            if (bone != null) {
                sm.addTransform(bone, weight, first, count);
            }
        }
        return sm;
    }

    private static Texture2D parseTexture2D(
        byte[] b, int[] c, Object3D[] table, boolean[] referenced, int tableLen
    ) throws IOException {
        Transformable temp = new Group();
        readTransformableFields(temp, b, c);
        Image2D img = (Image2D) readRef(b, c, table, referenced, tableLen);
        Texture2D tex = new Texture2D(img);
        temp.copyTransformableTo(tex);
        tex.setBlendColor(readRgbAsInt(b, c));
        tex.setBlending(b[c[0]++] & 0xff);
        int wrapS = b[c[0]++] & 0xff;
        int wrapT = b[c[0]++] & 0xff;
        tex.setWrapping(wrapS, wrapT);
        int levelFilter = b[c[0]++] & 0xff;
        int imageFilter = b[c[0]++] & 0xff;
        tex.setFiltering(levelFilter, imageFilter);
        return tex;
    }

    private static Sprite3D parseSprite3D(
        byte[] b, int[] c, Object3D[] table, boolean[] referenced, int tableLen
    ) throws IOException {
        Node temp = new Group();
        readNodeFields(temp, b, c, table, referenced, tableLen);
        Image2D img = (Image2D) readRef(b, c, table, referenced, tableLen);
        Appearance app = (Appearance) readRef(b, c, table, referenced, tableLen);
        boolean scaled = readBool(b, c);
        int cx = readIntLE(b, c);
        int cy = readIntLE(b, c);
        int cw = readIntLE(b, c);
        int ch = readIntLE(b, c);
        Sprite3D sp = new Sprite3D(scaled, img, app);
        temp.copyNodeTo(sp);
        sp.setCrop(cx, cy, cw, ch);
        return sp;
    }

    private static KeyframeSequence parseKeyframeSequence(byte[] b, int[] c) throws IOException {
        int interpolation = b[c[0]++] & 0xff;
        int repeatMode = b[c[0]++] & 0xff;
        int encoding = b[c[0]++] & 0xff;
        int duration = readIntLE(b, c);
        int validFirst = readIntLE(b, c);
        int validLast = readIntLE(b, c);
        int compCount = readIntLE(b, c);
        int kfCount = readIntLE(b, c);

        KeyframeSequence seq = new KeyframeSequence(kfCount, compCount, interpolation);
        seq.setRepeatMode(repeatMode);
        if (duration > 0) {
            seq.setDuration(duration);
        }
        seq.setValidRange(validFirst, validLast);

        float[] vals = new float[compCount];
        if (encoding == 0) {
            for (int k = 0; k < kfCount; k++) {
                int time = readIntLE(b, c);
                for (int i = 0; i < compCount; i++) vals[i] = readFloatLE(b, c);
                seq.setKeyframe(k, time, vals);
            }
        } else if (encoding == 1 || encoding == 2) {
            float[] bias = new float[compCount];
            float[] scale = new float[compCount];
            for (int i = 0; i < compCount; i++) bias[i] = readFloatLE(b, c);
            for (int i = 0; i < compCount; i++) scale[i] = readFloatLE(b, c);
            float inv = encoding == 1 ? (1.0f / 255.0f) : (1.0f / 65535.0f);
            for (int k = 0; k < kfCount; k++) {
                int time = readIntLE(b, c);
                for (int i = 0; i < compCount; i++) {
                    int raw = encoding == 1 ? (b[c[0]++] & 0xff) : readUShortLE(b, c);
                    vals[i] = bias[i] + (float) raw * inv * scale[i];
                }
                seq.setKeyframe(k, time, vals);
            }
        } else {
            throw new IOException("Unsupported KeyframeSequence encoding");
        }
        return seq;
    }

    private static VertexArray parseVertexArray(byte[] b, int[] c) throws IOException {
        int compSize = b[c[0]++] & 0xff;
        int compCount = b[c[0]++] & 0xff;
        int encoding = b[c[0]++] & 0xff;
        int vCount = readUShortLE(b, c);
        VertexArray va = new VertexArray(vCount, compCount, compSize);
        int total = vCount * compCount;
        if (compSize == 1) {
            byte[] vals = new byte[total];
            int o = c[0];
            if (encoding == 0) {
                System.arraycopy(b, o, vals, 0, total);
                o += total;
            } else {
                int[] acc = new int[compCount];
                int dst = 0;
                for (int v = 0; v < vCount; v++) {
                    for (int k = 0; k < compCount; k++) {
                        int next = acc[k] + b[o++];
                        acc[k] = next;
                        vals[dst++] = (byte) next;
                    }
                }
            }
            c[0] = o;
            va.set(0, vCount, vals);
        } else {
            short[] vals = new short[total];
            int o = c[0];
            if (encoding == 0) {
                for (int i = 0; i < total; i++) {
                    vals[i] = (short) ((b[o] & 0xff) | ((b[o + 1] & 0xff) << 8));
                    o += 2;
                }
            } else {
                int[] acc = new int[compCount];
                int dst = 0;
                for (int v = 0; v < vCount; v++) {
                    for (int k = 0; k < compCount; k++) {
                        int delta = (short) ((b[o] & 0xff) | ((b[o + 1] & 0xff) << 8));
                        o += 2;
                        int next = acc[k] + delta;
                        acc[k] = next;
                        vals[dst++] = (short) next;
                    }
                }
            }
            c[0] = o;
            va.set(0, vCount, vals);
        }
        return va;
    }

    private static VertexBuffer parseVertexBuffer(
        byte[] b, int[] c, Object3D[] table, boolean[] referenced, int tableLen
    ) throws IOException {
        VertexBuffer vb = new VertexBuffer();
        vb.setDefaultColor(readRgbaAsArgb(b, c));
        VertexArray pos = (VertexArray) readRef(b, c, table, referenced, tableLen);
        float[] posBias = new float[] { readFloatLE(b, c), readFloatLE(b, c), readFloatLE(b, c) };
        float posScale = readFloatLE(b, c);
        if (pos != null) {
            vb.setPositions(pos, posScale, posBias);
        }
        vb.setNormals((VertexArray) readRef(b, c, table, referenced, tableLen));
        vb.setColors((VertexArray) readRef(b, c, table, referenced, tableLen));
        int tcCount = readIntLE(b, c);
        for (int i = 0; i < tcCount; i++) {
            VertexArray tc = (VertexArray) readRef(b, c, table, referenced, tableLen);
            float[] tcBias = new float[] { readFloatLE(b, c), readFloatLE(b, c), readFloatLE(b, c) };
            float tcScale = readFloatLE(b, c);
            if (i < VertexBuffer.MAX_TEX_UNITS && tc != null) {
                vb.setTexCoords(i, tc, tcScale, tcBias);
            }
        }
        return vb;
    }

    private static World parseWorld(
        byte[] b, int[] c, Object3D[] table, boolean[] referenced, int tableLen
    ) throws IOException {
        World w = new World();
        readGroupChildren(w, b, c, table, referenced, tableLen);
        w.setActiveCamera((Camera) readRef(b, c, table, referenced, tableLen));
        w.setBackground((Background) readRef(b, c, table, referenced, tableLen));
        return w;
    }

    private static Object3D readRef(
        byte[] b, int[] c, Object3D[] table, boolean[] referenced, int tableLen
    ) throws IOException {
        int idx = readIntLE(b, c);
        if (idx == 0) {
            return null;
        }
        if (idx < 0 || idx >= tableLen) {
            throw new IOException("Invalid M3G object reference");
        }
        referenced[idx] = true;
        return table[idx];
    }

    private static boolean readBool(byte[] b, int[] c) {
        return b[c[0]++] != 0;
    }

    private static int readUShortLE(byte[] b, int[] c) {
        int o = c[0];
        c[0] = o + 2;
        return (b[o] & 0xff) | ((b[o + 1] & 0xff) << 8);
    }

    private static int readIntLE(byte[] b, int[] c) {
        int o = c[0];
        c[0] = o + 4;
        return (b[o] & 0xff)
            | ((b[o + 1] & 0xff) << 8)
            | ((b[o + 2] & 0xff) << 16)
            | ((b[o + 3] & 0xff) << 24);
    }

    private static float readFloatLE(byte[] b, int[] c) {
        return Float.intBitsToFloat(readIntLE(b, c));
    }

    private static int readRgbAsInt(byte[] b, int[] c) {
        int r = b[c[0]++] & 0xff;
        int g = b[c[0]++] & 0xff;
        int bl = b[c[0]++] & 0xff;
        return (r << 16) | (g << 8) | bl;
    }

    private static int readRgbaAsArgb(byte[] b, int[] c) {
        int r = b[c[0]++] & 0xff;
        int g = b[c[0]++] & 0xff;
        int bl = b[c[0]++] & 0xff;
        int a = b[c[0]++] & 0xff;
        return (a << 24) | (r << 16) | (g << 8) | bl;
    }

    private static byte[] readByteSlice(byte[] b, int[] c, int len) throws IOException {
        if (len < 0 || c[0] + len > b.length) {
            throw new IOException("Truncated byte slice");
        }
        byte[] out = new byte[len];
        System.arraycopy(b, c[0], out, 0, len);
        c[0] += len;
        return out;
    }

    private static String readUtf8NullTerminated(byte[] b, int[] c, int end) {
        int start = c[0];
        int p = start;
        while (p < end && b[p] != 0) {
            p++;
        }
        StringBuffer sb = new StringBuffer(p - start);
        for (int i = start; i < p; i++) {
            sb.append((char) (b[i] & 0xff));
        }
        c[0] = p < end ? p + 1 : end;
        return sb.toString();
    }

    private static String baseDir(String path) {
        for (int i = path.length() - 1; i >= 0; i--) {
            if (path.charAt(i) == '/') {
                return path.substring(0, i + 1);
            }
        }
        return "/";
    }

    private static String resolveUri(String baseDir, String uri) {
        int uLen = uri.length();
        StringBuffer normBuf = new StringBuffer(uLen);
        for (int i = 0; i < uLen; i++) {
            char ch = uri.charAt(i);
            normBuf.append(ch == '\\' ? '/' : ch);
        }
        String normalized = normBuf.toString();
        String combined = normalized.startsWith("/")
            ? normalized
            : new StringBuffer().append(baseDir).append(normalized).toString();
        String[] parts = new String[32];
        int depth = 0;
        int start = 0;
        int len = combined.length();
        while (start <= len) {
            int end = start;
            while (end < len && combined.charAt(end) != '/') {
                end++;
            }
            if (end > start) {
                String seg = combined.substring(start, end);
                if ("..".equals(seg)) {
                    if (depth > 0) {
                        depth--;
                    }
                } else if (!".".equals(seg)) {
                    if (depth == parts.length) {
                        String[] next = new String[parts.length * 2];
                        System.arraycopy(parts, 0, next, 0, depth);
                        parts = next;
                    }
                    parts[depth++] = seg;
                }
            }
            if (end >= len) {
                break;
            }
            start = end + 1;
        }
        StringBuffer out = new StringBuffer();
        for (int i = 0; i < depth; i++) {
            out.append('/').append(parts[i]);
        }
        return out.length() == 0 ? "/" : out.toString();
    }

    private static byte[] readAllBytes(InputStream in) throws IOException {
        byte[] buf = new byte[4096];
        int len = 0;
        for (;;) {
            if (len == buf.length) {
                byte[] next = new byte[buf.length * 2];
                System.arraycopy(buf, 0, next, 0, len);
                buf = next;
            }
            int read = in.read(buf, len, buf.length - len);
            if (read < 0) {
                break;
            }
            len += read;
        }
        byte[] out = new byte[len];
        System.arraycopy(buf, 0, out, 0, len);
        return out;
    }

    private static native byte[] nativeZlibInflate(byte[] src, int offset, int length, int uncompressedLen)
        throws IOException;
}
