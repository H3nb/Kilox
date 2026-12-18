// SPDX-License-Identifier: GPL-3.0-only
package javax.microedition.m3g;

/** Clean-room JSR-184 M3G 1.1 KeyframeSequence with STEP/LINEAR/SLERP/SPLINE/SQUAD. */
public class KeyframeSequence extends Object3D {
    public static final int LINEAR = 176;
    public static final int SLERP = 177;
    public static final int SPLINE = 178;
    public static final int SQUAD = 179;
    public static final int STEP = 180;
    public static final int CONSTANT = 192;
    public static final int LOOP = 193;

    private final int keyframeCount;
    private final int componentCount;
    private final int interpolation;
    private int repeatMode = CONSTANT;
    private int duration;
    private int validFirst;
    private int validLast;
    private final int[] times;
    private final float[] values;
    private final float[] controlA;
    private final float[] controlB;

    public KeyframeSequence(int numKeyframes, int numComponents, int interpolation) {
        if (numKeyframes < 1 || numComponents < 1) {
            throw new IllegalArgumentException();
        }
        if (interpolation < LINEAR || interpolation > STEP) {
            throw new IllegalArgumentException();
        }
        if ((interpolation == SLERP || interpolation == SQUAD) && numComponents != 4) {
            throw new IllegalArgumentException();
        }
        this.keyframeCount = numKeyframes;
        this.componentCount = numComponents;
        this.interpolation = interpolation;
        this.validFirst = 0;
        this.validLast = numKeyframes - 1;
        controlA = interpolation == SQUAD ? new float[4] : null;
        controlB = interpolation == SQUAD ? new float[4] : null;
        this.times = new int[numKeyframes];
        this.values = new float[numKeyframes * numComponents];
    }

    Object3D duplicateImpl() {
        KeyframeSequence copy = new KeyframeSequence(keyframeCount, componentCount, interpolation);
        copy.repeatMode = this.repeatMode;
        copy.duration = this.duration;
        copy.validFirst = this.validFirst;
        copy.validLast = this.validLast;
        System.arraycopy(this.times, 0, copy.times, 0, keyframeCount);
        System.arraycopy(this.values, 0, copy.values, 0, values.length);
        return copy;
    }

    public void setKeyframe(int index, int time, float[] value) {
        if (value == null) {
            throw new NullPointerException();
        }
        if (index < 0 || index >= keyframeCount) {
            throw new IndexOutOfBoundsException();
        }
        if (time < 0 || value.length < componentCount) {
            throw new IllegalArgumentException();
        }
        times[index] = time;
        int offset = index * componentCount;
        System.arraycopy(value, 0, values, offset, componentCount);
        if (interpolation == SLERP || interpolation == SQUAD) {
            double norm = 0;
            for (int i = 0; i < 4; i++) norm += (double) value[i] * value[i];
            if (norm > 0) {
                double inv = 1 / Math.sqrt(norm);
                for (int i = 0; i < 4; i++) values[offset + i] = (float) (value[i] * inv);
            } else {
                values[offset + 3] = 1;
            }
        }
    }

    public int getKeyframe(int index, float[] value) {
        if (index < 0 || index >= keyframeCount) {
            throw new IndexOutOfBoundsException();
        }
        if (value != null) {
            if (value.length < componentCount) {
                throw new IllegalArgumentException();
            }
            System.arraycopy(values, index * componentCount, value, 0, componentCount);
        }
        return times[index];
    }

    public void setValidRange(int first, int last) {
        if (first < 0 || first >= keyframeCount || last < 0 || last >= keyframeCount) {
            throw new IndexOutOfBoundsException();
        }
        this.validFirst = first;
        this.validLast = last;
    }

    public int getValidRangeFirst() {
        return validFirst;
    }

    public int getValidRangeLast() {
        return validLast;
    }

    public void setDuration(int duration) {
        if (duration <= 0) {
            throw new IllegalArgumentException();
        }
        this.duration = duration;
    }

    public int getDuration() {
        return duration;
    }

    public void setRepeatMode(int mode) {
        if (mode != CONSTANT && mode != LOOP) {
            throw new IllegalArgumentException();
        }
        this.repeatMode = mode;
    }

    public int getRepeatMode() {
        return repeatMode;
    }

    public int getComponentCount() {
        return componentCount;
    }

    public int getInterpolationType() {
        return interpolation;
    }

    public int getKeyframeCount() {
        return keyframeCount;
    }

    void sample(float seqTime, float[] out) {
        int validCount = validFirst <= validLast
            ? (validLast - validFirst + 1)
            : (keyframeCount - validFirst + validLast + 1);
        if (validCount <= 1) {
            System.arraycopy(values, validFirst * componentCount, out, 0, componentCount);
            return;
        }
        float t = seqTime;
        if (repeatMode == LOOP && duration > 0) {
            t = t % (float) duration;
            if (t < 0.0f) {
                t += (float) duration;
            }
        }

        int firstIdx = validFirst;
        int lastIdx = validLast;
        if (t <= (float) times[firstIdx]) {
            if (repeatMode == CONSTANT || duration <= 0) {
                System.arraycopy(values, firstIdx * componentCount, out, 0, componentCount);
                return;
            }
            // Loop wrap between lastIdx and firstIdx + duration.
            float dt = (float) (duration - times[lastIdx] + times[firstIdx]);
            float alpha = dt > 0.0f ? (t + (float) (duration - times[lastIdx])) / dt : 0.0f;
            interpolatePair(lastIdx, firstIdx, alpha, out);
            return;
        }
        if (t >= (float) times[lastIdx]) {
            if (repeatMode == CONSTANT || duration <= 0) {
                System.arraycopy(values, lastIdx * componentCount, out, 0, componentCount);
                return;
            }
            float dt = (float) (duration - times[lastIdx] + times[firstIdx]);
            float alpha = dt > 0.0f ? (t - (float) times[lastIdx]) / dt : 0.0f;
            interpolatePair(lastIdx, firstIdx, alpha, out);
            return;
        }

        int prev = firstIdx;
        for (int step = 1; step < validCount; step++) {
            int curr = (validFirst + step) % keyframeCount;
            if (t <= (float) times[curr]) {
                float dt = (float) (times[curr] - times[prev]);
                float alpha = dt > 0.0f ? (t - (float) times[prev]) / dt : 0.0f;
                interpolatePair(prev, curr, alpha, out);
                return;
            }
            prev = curr;
        }
        System.arraycopy(values, lastIdx * componentCount, out, 0, componentCount);
    }

    private int previousKey(int key) {
        return key == validFirst ? validLast : (key + keyframeCount - 1) % keyframeCount;
    }

    private int nextKey(int key) {
        return key == validLast ? validFirst : (key + 1) % keyframeCount;
    }

    // Half the JSR-184 tangent scale, including the centered difference factor.
    private float tangentScale(int key, boolean outgoing) {
        if (repeatMode == CONSTANT && (key == validFirst || key == validLast)) return 0;
        long before = (long) times[key] - times[previousKey(key)] + (key == validFirst ? duration : 0);
        long after = (long) times[nextKey(key)] - times[key] + (key == validLast ? duration : 0);
        if (before + after <= 0) return 0;
        return (float) (outgoing ? after : before) / (before + after);
    }

    private void interpolatePair(int k0, int k1, float s, float[] out) {
        int o0 = k0 * componentCount;
        int o1 = k1 * componentCount;
        if (interpolation == STEP || s <= 0.0f) {
            System.arraycopy(values, o0, out, 0, componentCount);
            return;
        }
        if (s >= 1.0f) {
            System.arraycopy(values, o1, out, 0, componentCount);
            return;
        }
        if (interpolation == SLERP || interpolation == SQUAD) {
            slerp(
                values[o0], values[o0 + 1], values[o0 + 2], values[o0 + 3],
                values[o1], values[o1 + 1], values[o1 + 2], values[o1 + 3],
                s, out
            );
            if (interpolation == SQUAD) {
                control(k0, true, controlA);
                control(k1, false, controlB);
                slerp(controlA[0], controlA[1], controlA[2], controlA[3],
                      controlB[0], controlB[1], controlB[2], controlB[3], s, controlA);
                slerp(out[0], out[1], out[2], out[3],
                      controlA[0], controlA[1], controlA[2], controlA[3], 2 * s * (1 - s), out);
            }
            return;
        }
        if (interpolation == SPLINE) {
            int km = previousKey(k0);
            int kp = nextKey(k1);
            float startScale = tangentScale(k0, true);
            float endScale = tangentScale(k1, false);
            int om = km * componentCount;
            int op = kp * componentCount;
            float s2 = s * s;
            float s3 = s2 * s;
            float h00 = 2.0f * s3 - 3.0f * s2 + 1.0f;
            float h10 = s3 - 2.0f * s2 + s;
            float h01 = -2.0f * s3 + 3.0f * s2;
            float h11 = s3 - s2;
            for (int c = 0; c < componentCount; c++) {
                float p0 = values[o0 + c];
                float p1 = values[o1 + c];
                float t0 = startScale * (p1 - values[om + c]);
                float t1 = endScale * (values[op + c] - p0);
                out[c] = h00 * p0 + h10 * t0 + h01 * p1 + h11 * t1;
            }
            return;
        }
        // LINEAR
        float inv = 1.0f - s;
        for (int c = 0; c < componentCount; c++) {
            out[c] = values[o0 + c] * inv + values[o1 + c] * s;
        }
    }

    // Accumulate weight * log(inverse(q) * neighbor) on the shorter arc.
    private void addLog(int q, int neighbor, double weight, float[] out) {
        if (weight == 0) return;
        double x = values[q], y = values[q + 1], z = values[q + 2], w = values[q + 3];
        double a = values[neighbor], b = values[neighbor + 1];
        double c = values[neighbor + 2], d = values[neighbor + 3];
        double dot = x*a + y*b + z*c + w*d;
        double angle = acosApprox(Math.abs(dot));
        if (angle > 1e-8) weight *= angle / Math.sin(angle);
        if (dot < 0) weight = -weight;
        out[0] += (float) (weight * (w*a - x*d - y*c + z*b));
        out[1] += (float) (weight * (w*b - y*d - z*a + x*c));
        out[2] += (float) (weight * (w*c - z*d - x*b + y*a));
    }

    private void control(int key, boolean outgoing, float[] out) {
        int q = key * 4;
        double scale = tangentScale(key, outgoing);
        out[0] = out[1] = out[2] = 0;
        // JSR-184 SQUAD uses opposite directions for the two neighboring logs.
        addLog(q, previousKey(key) * 4, 0.5 * (outgoing ? -scale : scale - 1), out);
        addLog(q, nextKey(key) * 4, 0.5 * (outgoing ? scale - 1 : -scale), out);

        // Multiply q by the quaternion exponential of the resulting vector.
        double a = out[0], b = out[1], c = out[2];
        double len = Math.sqrt(a*a + b*b + c*c);
        double factor = len > 0 ? Math.sin(len) / len : 1;
        a *= factor;
        b *= factor;
        c *= factor;
        double d = Math.cos(len);
        double x = values[q], y = values[q + 1], z = values[q + 2], w = values[q + 3];
        out[0] = (float) (w*a + x*d + y*c - z*b);
        out[1] = (float) (w*b + y*d + z*a - x*c);
        out[2] = (float) (w*c + z*d + x*b - y*a);
        out[3] = (float) (w*d - x*a - y*b - z*c);
    }

    private static void slerp(
        float x0, float y0, float z0, float w0,
        float x1, float y1, float z1, float w1,
        float s, float[] out
    ) {
        float dot = x0 * x1 + y0 * y1 + z0 * z1 + w0 * w1;
        if (dot < 0.0f) {
            dot = -dot;
            x1 = -x1;
            y1 = -y1;
            z1 = -z1;
            w1 = -w1;
        }
        float k0, k1;
        if (dot > 0.9995f) {
            k0 = 1.0f - s;
            k1 = s;
        } else {
            double theta = acosApprox(dot);
            double sinTheta = Math.sin(theta);
            k0 = (float) (Math.sin((1.0 - s) * theta) / sinTheta);
            k1 = (float) (Math.sin(s * theta) / sinTheta);
        }
        float rx = k0 * x0 + k1 * x1;
        float ry = k0 * y0 + k1 * y1;
        float rz = k0 * z0 + k1 * z1;
        float rw = k0 * w0 + k1 * w1;
        double len = Math.sqrt((double) rx * rx + (double) ry * ry + (double) rz * rz + (double) rw * rw);
        if (len > 1e-12) {
            float inv = (float) (1.0 / len);
            out[0] = rx * inv;
            out[1] = ry * inv;
            out[2] = rz * inv;
            out[3] = rw * inv;
        } else {
            out[0] = 0.0f;
            out[1] = 0.0f;
            out[2] = 0.0f;
            out[3] = 1.0f;
        }
    }

    private static double acosApprox(double x) {
        double clamped = Math.max(-1.0, Math.min(1.0, x));
        double t = Math.sqrt(2.0 * (1.0 - clamped));
        for (int i = 0; i < 6; i++) {
            double s = Math.sin(t);
            if (Math.abs(s) < 1e-12) {
                break;
            }
            t += (Math.cos(t) - clamped) / s;
        }
        return t;
    }
}
