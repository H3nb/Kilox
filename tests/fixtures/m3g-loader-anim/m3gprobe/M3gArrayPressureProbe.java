// SPDX-License-Identifier: GPL-3.0-only
package m3gprobe;

import java.io.IOException;
import java.io.InputStream;
import javax.microedition.m3g.Loader;
import javax.microedition.m3g.Object3D;
import javax.microedition.m3g.World;
import javax.microedition.midlet.MIDlet;

public final class M3gArrayPressureProbe extends MIDlet {
    public static int loaded;
    private static int allocationSize;

    protected void startApp() {
        try {
            InputStream input = getClass().getResourceAsStream("/scene.m3g");
            byte[] scene = new byte[input.available()];
            int copied = 0;
            while (copied < scene.length) {
                int count = input.read(scene, copied, scene.length - copied);
                if (count <= 0) throw new IOException();
                copied += count;
            }
            input.close();
            discardScratch();
            Object3D[] roots = Loader.load(scene, 0);
            if (allocationSize == 900 && roots.length == 1 && roots[0] instanceof World) {
                loaded = 42;
            }
        } catch (IOException ignored) {
            loaded = -1;
        }
    }

    private static void discardScratch() {
        byte[] scratch = new byte[900];
        allocationSize = scratch.length;
    }

    protected void pauseApp() {}
    protected void destroyApp(boolean unconditional) {}
}
