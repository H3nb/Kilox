// SPDX-License-Identifier: GPL-3.0-only
import com.mascotcapsule.micro3d.v3.Figure;
import com.nokia.mid.ui.DirectGraphics;
import com.nokia.mid.ui.DirectUtils;
import javax.microedition.lcdui.Graphics;
import javax.microedition.lcdui.Image;
import javax.microedition.midlet.MIDlet;

public final class NativeGcPreflightProbe extends MIDlet {
    public static int nokiaOk;
    public static int mascotOk;
    public static int drawSplitOk;
    public static int drawSelfOk;

    private static void bits(byte[] data, int offset, int start, int width, int value) {
        for (int i = 0; i < width; i++) {
            int bit = start + i;
            data[offset + bit / 8] |= (byte) (((value >>> i) & 1) << (bit & 7));
        }
    }

    private static byte[] minimalMbac() {
        byte[] data = new byte[109];
        data[0] = 'M'; data[1] = 'B'; data[2] = 5;
        data[4] = 2; data[6] = 3; data[7] = 1;
        data[8] = 4; data[12] = 1; data[14] = 1;
        data[20] = 1; data[22] = 1; data[32] = 1;
        data[34] = 3;
        byte[] positions = {0, 0, 0, 4, 0, 0, 0, 4, 0, 4, 4, 0};
        System.arraycopy(positions, 0, data, 35, positions.length);
        data[47] = 7; data[48] = 2; data[49] = 8;
        bits(data, 51, 0, 7, 32);
        int[] coordinates = {0, 0, 2, 0, 0, 2, 2, 2};
        for (int i = 0; i < 4; i++) bits(data, 51, 7 + i * 2, 2, i);
        for (int i = 0; i < coordinates.length; i++) bits(data, 51, 15 + i * 8, 8, coordinates[i]);
        data[61] = 4; data[63] = -1; data[64] = -1;
        data[66] = 16; data[76] = 16; data[86] = 16;
        return data;
    }

    private static void churnDeadImages() {
        for (int i = 0; i < 6; i++) {
            Image dead = DirectUtils.createImage(8, 8, 0xff112233);
            if (dead == null) return;
            dead = null;
        }
    }

    private static void churnDeadArrays() {
        int[] filler = new int[260];
        filler[0] = 1;
    }

    protected void startApp() {
        // 1. Fill image heap with unreachable images, then allocate via DirectUtils.createImage.
        churnDeadImages();
        Image src = DirectUtils.createImage(2, 2, 0xff102030);
        Image dst = DirectUtils.createImage(2, 2, 0xff000000);
        nokiaOk = 42;

        // 2. Verify DirectGraphics.drawImage on distinct target vs source and self-blit.
        Graphics sg = src.getGraphics();
        sg.setColor(0x00ff0000);
        sg.fillRect(0, 0, 1, 1);
        DirectGraphics dg = DirectUtils.getDirectGraphics(dst.getGraphics());
        dg.drawImage(src, 0, 0, Graphics.TOP | Graphics.LEFT, DirectGraphics.FLIP_HORIZONTAL);
        int[] out = new int[4];
        dst.getRGB(out, 0, 2, 0, 0, 2, 2);
        if (out[1] == 0xffff0000 && out[0] == 0xff102030) {
            drawSplitOk = 42;
        }
        DirectGraphics selfDg = DirectUtils.getDirectGraphics(src.getGraphics());
        selfDg.drawImage(src, 0, 0, Graphics.TOP | Graphics.LEFT, DirectGraphics.FLIP_HORIZONTAL);
        src.getRGB(out, 0, 2, 0, 0, 2, 2);
        if (out[1] == 0xffff0000 && out[0] == 0xff102030) {
            drawSelfOk = 42;
        }

        // 3. Fill array heap with an unreachable int[260] (1040 bytes), then decode Figure (124 bytes).
        byte[] mbac = minimalMbac();
        churnDeadArrays();
        Figure figure = new Figure(mbac);
        if (figure.getNumPattern() == 1) {
            mascotOk = 42;
        }
    }

    protected void pauseApp() {}
    protected void destroyApp(boolean unconditional) {}
}
