// SPDX-License-Identifier: GPL-3.0-only
package javax.microedition.m3g;

/** Maps the visible portion of a Sprite3D to a screen-aligned quad. */
final class M3gSpriteQuad {
    final VertexBuffer vertices = new VertexBuffer();
    final IndexBuffer indices = new TriangleStripArray(0, new int[] { 4 });

    M3gSpriteQuad() {
        VertexArray positions = new VertexArray(4, 3, 1);
        positions.set(0, 4, new byte[] { 0, 0, 0,  1, 0, 0,  0, 1, 0,  1, 1, 0 });
        VertexArray texCoords = new VertexArray(4, 2, 1);
        texCoords.set(0, 4, new byte[] { 0, 1,  1, 1,  0, 0,  1, 0 });
        vertices.setPositions(positions, 1.0f, null);
        vertices.setTexCoords(0, texCoords, 1.0f, null);
    }

    static Appearance prepare(
        Sprite3D sprite, Transform modelView, Transform projection, int viewportWidth, int viewportHeight
    ) {
        Appearance spriteAppearance = sprite.getAppearance();
        Image2D image = sprite.getImage();
        if (spriteAppearance == null || image == null) {
            return null;
        }
        int cropX = sprite.getCropX();
        int cropY = sprite.getCropY();
        int width = Math.abs(sprite.getCropWidth());
        int height = Math.abs(sprite.getCropHeight());
        int left = Math.max(0, cropX);
        int top = Math.max(0, cropY);
        int right = (int) Math.min(image.getWidth(), (long) cropX + width);
        int bottom = (int) Math.min(image.getHeight(), (long) cropY + height);
        if (width == 0 || height == 0 || left >= right || top >= bottom
            || viewportWidth == 0 || viewportHeight == 0) {
            return null;
        }

        float[] eye = { 0, 0, 0, 1,  1, 0, 0, 1,  0, 1, 0, 1 };
        modelView.transform(eye);
        if (!normalizePoint(eye, 0)) {
            return null;
        }
        float eyeZ = eye[2];
        if (sprite.isScaled()) {
            if (!normalizePoint(eye, 4) || !normalizePoint(eye, 8)) {
                return null;
            }
            float dx = distance(eye, 4);
            float dy = distance(eye, 8);
            eye[4] = eye[0] + dx;
            eye[5] = eye[1];
            eye[6] = eyeZ;
            eye[8] = eye[0];
            eye[9] = eye[1] + dy;
            eye[10] = eyeZ;
        }
        projection.transform(eye);
        if (eye[3] <= 0.0f || !normalizePoint(eye, 0) || Math.abs(eye[2]) > 1.0f) {
            return null;
        }

        float displayWidth;
        float displayHeight;
        float displayLeft;
        float displayTop;
        if (sprite.isScaled()) {
            if (!normalizePoint(eye, 4) || !normalizePoint(eye, 8)) {
                return null;
            }
            displayWidth = distance(eye, 4);
            displayHeight = distance(eye, 8);
            displayLeft = eye[0] - displayWidth * 0.5f;
            displayTop = eye[1] + displayHeight * 0.5f;
        } else {
            float pixelLeft = (eye[0] + 1.0f) * 0.5f * viewportWidth - width * 0.5f;
            float pixelTop = (1.0f - eye[1]) * 0.5f * viewportHeight - height * 0.5f;
            displayWidth = 2.0f * width / viewportWidth;
            displayHeight = 2.0f * height / viewportHeight;
            displayLeft = (float) Math.floor(pixelLeft + 0.5f) * 2.0f / viewportWidth - 1.0f;
            displayTop = 1.0f - (float) Math.floor(pixelTop + 0.5f) * 2.0f / viewportHeight;
        }

        boolean flipX = sprite.getCropWidth() < 0;
        boolean flipY = sprite.getCropHeight() < 0;
        float visibleLeft = (float) (flipX ? width - (right - cropX) : left - cropX) / width;
        float visibleBottom = (float) (flipY ? height - (top - cropY) : bottom - cropY) / height;
        float visibleWidth = (float) (right - left) / width;
        float visibleHeight = (float) (bottom - top) / height;
        // Keep eye Z for fog and use the projected origin for a constant depth across the quad.
        modelView.set(new float[] {
            displayWidth * visibleWidth, 0, 0, displayLeft + displayWidth * visibleLeft,
            0, displayHeight * visibleHeight, 0, displayTop - displayHeight * visibleBottom,
            0, 0, 1, eyeZ,
            0, 0, 0, 1
        });
        projection.set(new float[] {
            1, 0, 0, 0,
            0, 1, 0, 0,
            0, 0, 0, eye[2],
            0, 0, 0, 1
        });

        Transform uv = new Transform();
        uv.postTranslate((float) (flipX ? right : left) / image.getWidth(),
                         (float) (flipY ? bottom : top) / image.getHeight(), 0.0f);
        uv.postScale((float) (flipX ? left - right : right - left) / image.getWidth(),
                     (float) (flipY ? top - bottom : bottom - top) / image.getHeight(), 1.0f);
        Texture2D texture = Texture2D.forSprite(image);
        texture.setWrapping(Texture2D.WRAP_CLAMP, Texture2D.WRAP_CLAMP);
        texture.setTransform(uv);

        Appearance appearance = new Appearance();
        appearance.setTexture(0, texture);
        appearance.setCompositingMode(sprite.getAppearance().getCompositingMode());
        appearance.setFog(sprite.getAppearance().getFog());
        return appearance;
    }

    private static boolean normalizePoint(float[] points, int offset) {
        float w = points[offset + 3];
        if (w == 0.0f) {
            return false;
        }
        points[offset] /= w;
        points[offset + 1] /= w;
        points[offset + 2] /= w;
        points[offset + 3] = 1.0f;
        return true;
    }

    private static float distance(float[] points, int offset) {
        float dx = points[offset] - points[0];
        float dy = points[offset + 1] - points[1];
        float dz = points[offset + 2] - points[2];
        return (float) Math.sqrt((double) dx * dx + (double) dy * dy + (double) dz * dz);
    }
}
