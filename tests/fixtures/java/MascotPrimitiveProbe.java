// SPDX-License-Identifier: GPL-3.0-only
import com.mascotcapsule.micro3d.v3.*;
import javax.microedition.lcdui.Graphics;
import javax.microedition.lcdui.Image;
import javax.microedition.midlet.MIDlet;

public final class MascotPrimitiveProbe extends MIDlet {
    static int stage;
    static int transparent, topRight, bottomLeft, bottomRight, clipped, nearest;
    static int commandPixel, outsideCommand, commandLayout;

    private static void put(byte[] data, int at, int number) {
        for (int i = 0; i < 4; i++) data[at + i] = (byte) (number >>> (i * 8));
    }

    private static byte[] bitmap() {
        byte[] data = new byte[78];
        data[0] = 'B'; data[1] = 'M';
        put(data, 2, data.length); put(data, 10, 70); put(data, 14, 40);
        put(data, 18, 2); put(data, 22, 2);
        data[26] = 1; data[28] = 8;
        put(data, 34, 8); put(data, 46, 4);
        put(data, 54, 0x00ff00ff); put(data, 58, 0x00ff0000);
        put(data, 62, 0x0000ff00); put(data, 66, 0x00ffffff);
        data[70] = 2; data[71] = 3;
        data[74] = 0; data[75] = 1;
        return data;
    }

    private static int pixel(Image image, int x, int y) {
        int[] p = new int[1];
        image.getRGB(p, 0, 1, x, y, 1, 1);
        return p[0];
    }

    protected void startApp() {
        if (Util3D.sin(1024) != 1024 || Util3D.cos(4096) != 1024 || Util3D.sqrt(-36) != 6) return;
        AffineTrans rotation = new AffineTrans();
        rotation.setRotationZ(1024);
        Vector3D turned = rotation.transform(new Vector3D(7, 0, 0));
        if (turned.x != 0 || turned.y != 7 || turned.z != 0) return;
        byte[] data = bitmap();
        data[75] = 4;
        try {
            new Texture(data, true);
            return;
        } catch (IllegalArgumentException expected) {}
        data[75] = 1;
        Texture texture = new Texture(data, true);
        data[75] = 0;
        Image target = Image.createImage(16, 16);
        Graphics g = target.getGraphics();
        g.setColor(0x0000ff);
        g.fillRect(0, 0, 16, 16);
        g.translate(2, 1);
        g.setClip(0, 0, 9, 9);
        Graphics3D renderer = new Graphics3D();
        renderer.bind(g);
        FigureLayout layout = new FigureLayout(null, 4096, 4096, 0, 0);
        Effect3D effect = new Effect3D();
        int[] vertices = {0, 0, 0, 8, 0, 0, 8, 8, 0, 0, 8, 0};
        int[] uv = {0, 0, 2, 0, 2, 2, 0, 2};
        renderer.renderPrimitives(texture, 2, 2, layout, effect,
                Graphics3D.PRIMITVE_QUADS | Graphics3D.PDATA_TEXURE_COORD | Graphics3D.PATTR_COLORKEY,
                1, vertices, null, uv, null);
        vertices[3] = 0;
        layout.setCenter(40, 40);
        texture.dispose();
        if (pixel(target, 9, 4) != 0xff0000ff) return;
        stage = 1;
        try { Thread.sleep(5); } catch (InterruptedException unexpected) { return; }
        renderer.flush();
        transparent = pixel(target, 5, 4);
        topRight = pixel(target, 9, 4);
        bottomLeft = pixel(target, 5, 8);
        bottomRight = pixel(target, 9, 8);
        clipped = pixel(target, 11, 8);

        layout.setCenter(0, 0);
        int format = Graphics3D.PRIMITVE_TRIANGLES | Graphics3D.PDATA_COLOR_PER_FACE;
        int[] triangle = {0, 0, 5, 6, 0, 5, 0, 6, 5};
        try {
            renderer.renderPrimitives(null, 0, 0, layout, effect, format | 0x100, 1, triangle,
                    null, null, new int[] {0xff00ff});
            return;
        } catch (IllegalArgumentException expected) {}
        renderer.renderPrimitives(null, 0, 0, layout, effect, format, 1, triangle, null, null, new int[] {0xff00ff});
        triangle[2] = triangle[5] = triangle[8] = 10;
        renderer.renderPrimitives(null, 0, 0, layout, effect, format, 1, triangle, null, null, new int[] {0xffffff});
        renderer.flush();
        nearest = pixel(target, 3, 2);
        int[] command = {
            Graphics3D.COMMAND_LIST_VERSION_1_0,
            Graphics3D.COMMAND_PARALLEL_SCALE, 4096, 4096,
            Graphics3D.COMMAND_CENTER, 2, 2,
            Graphics3D.COMMAND_CLIP, 2, 2, 4, 4,
            format | (1 << 16), 0, 0, 0, 6, 0, 0, 0, 6, 0, 0xffff00,
            Graphics3D.COMMAND_FLUSH, Graphics3D.COMMAND_END
        };
        int saved = pixel(target, 4, 3);
        int outside = pixel(target, 6, 3);
        command[command.length - 1] = Graphics3D.COMMAND_NOP;
        try {
            renderer.drawCommandList((Texture) null, 0, 0, layout, effect, command);
            return;
        } catch (IllegalArgumentException expected) {}
        if (pixel(target, 4, 3) != saved) return;
        command[command.length - 1] = Graphics3D.COMMAND_END;
        renderer.drawCommandList((Texture) null, 0, 0, layout, effect, command);
        commandPixel = pixel(target, 4, 3);
        outsideCommand = pixel(target, 6, 3) == outside ? 1 : 0;
        layout.setCenter(5, 5);
        renderer.drawCommandList((Texture) null, 0, 0, layout, effect, new int[] {
            Graphics3D.COMMAND_LIST_VERSION_1_0,
            format | (1 << 16), 0, 0, 0, 2, 0, 0, 0, 2, 0, 0xabcdef,
            Graphics3D.COMMAND_FLUSH, Graphics3D.COMMAND_END
        });
        commandLayout = pixel(target, 7, 6);
        renderer.release(g);
        renderer.dispose();
        stage = 2;
    }

    protected void pauseApp() {}
    protected void destroyApp(boolean unconditional) {}
}
