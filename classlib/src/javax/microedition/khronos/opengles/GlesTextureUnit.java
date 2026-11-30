// SPDX-License-Identifier: GPL-3.0-only
package javax.microedition.khronos.opengles;

import static javax.microedition.khronos.opengles.GL10.*;

final class GlesTextureUnit {
    GlesTexture texture;
    int name;
    boolean enabled;
    int envMode = GL_MODULATE;
    final float[] envColor = new float[4];
    final float[] current = {0, 0, 0, 1};
    final GlesArray coordinates = new GlesArray();
    final float[] matrix = new float[16];
    final int[] description = new int[12];
    final Object[] transfer = {description, null, null, envColor};
    float[] transformed = new float[0];

    GlesTextureUnit(GlesTexture texture) { this.texture = texture; }

    Object[] prepare(GlesMatrix transform, int first, int count) {
        transform.copy(matrix, 0);
        int needed = (coordinates.enabled ? count : 1) * 3;
        if (transformed.length < needed) transformed = new float[needed];
        for (int i = 0; i < needed / 3; i++) {
            int vertex = first + i;
            float s = current[0], t = current[1], r = current[2], q = current[3];
            if (coordinates.enabled) {
                s = coordinates.component(vertex, 0, false);
                t = coordinates.component(vertex, 1, false);
                r = coordinates.size >= 3 ? coordinates.component(vertex, 2, false) : 0;
                q = coordinates.size == 4 ? coordinates.component(vertex, 3, false) : 1;
            }
            int at = i * 3;
            transformed[at] = matrix[0] * s + matrix[4] * t + matrix[8] * r + matrix[12] * q;
            transformed[at + 1] = matrix[1] * s + matrix[5] * t + matrix[9] * r + matrix[13] * q;
            transformed[at + 2] = matrix[3] * s + matrix[7] * t + matrix[11] * r + matrix[15] * q;
        }
        description[0] = texture.widths[0];
        description[1] = texture.heights[0];
        description[2] = texture.formats[0];
        description[3] = texture.wrapS;
        description[4] = texture.wrapT;
        description[5] = texture.min;
        description[6] = texture.mag;
        description[7] = envMode;
        description[8] = (int) texture.revision;
        description[9] = (int) (texture.revision >>> 32);
        description[10] = texture.completeLevels;
        description[11] = needed / 3;
        transfer[1] = texture.pixels;
        transfer[2] = transformed;
        return transfer;
    }
}
