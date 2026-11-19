// SPDX-License-Identifier: GPL-3.0-only
package assets;

import java.io.IOException;
import java.io.InputStream;
import javax.microedition.midlet.MIDlet;

public final class ResourceMidlet extends MIDlet implements Runnable {
    static int phase;
    static int result;
    static Class retainedType;
    static InputStream retained;
    static InputStream independent;

    protected void startApp() {
        try {
            retainedType = this.getClass();
            Class object = Class.forName("java.lang.Object");
            Class runnable = Class.forName("java.lang.Runnable");
            Class bytes = new byte[0].getClass();
            if (retainedType != Class.forName("assets.ResourceMidlet") ||
                retainedType != super.getClass() ||
                !"assets.ResourceMidlet".equals(retainedType.getName()) ||
                !"interface java.lang.Runnable".equals(runnable.toString()) ||
                !runnable.isInterface() || retainedType.isInterface() ||
                !bytes.isArray() || !"[B".equals(bytes.getName()) ||
                !"[Lassets.ResourceMidlet;".equals(new ResourceMidlet[0].getClass().getName()) ||
                !object.isAssignableFrom(retainedType) || !runnable.isInstance(this) ||
                runnable.isInstance(null) || bytes.isInstance(this)) {
                result = -1;
                return;
            }
            try {
                Class.forName("assets.Missing");
                result = -2;
                return;
            } catch (ClassNotFoundException expected) {}
            try {
                retainedType.getResourceAsStream(null);
                result = -3;
                return;
            } catch (NullPointerException expected) {}

            if (retainedType.getResourceAsStream("/assets/ResourceMidlet.class") != null ||
                retainedType.getResourceAsStream("../../root.bin") != null ||
                retainedType.getResourceAsStream("Data.bin") != null ||
                retainedType.getResourceAsStream("absent.bin") != null ||
                retainedType.getResourceAsStream("../root.bin").read() != 41 ||
                retainedType.getResourceAsStream("/META-INF/MANIFEST.MF").read() != 'M' ||
                new ResourceMidlet[0].getClass().getResourceAsStream("data.bin").read() != 2) {
                result = -4;
                return;
            }
            retained = retainedType.getResourceAsStream("nested/.././data.bin");
            independent = retainedType.getResourceAsStream("/assets/data.bin");
            if (retained == independent || retained.read() != 2) {
                result = -5;
                return;
            }
            retained.mark(3);
            phase = 1;
            if (retainedType != this.getClass() || retained.read() != 5 ||
                independent.read() != 2 || retained.skip(1L) != 1L ||
                retained.read() != -1) {
                result = -6;
                return;
            }
            retained.reset();
            result = retained.read() + retained.read() + independent.read();
            retained.close();
            independent.close();
            phase = 2;
        } catch (IOException error) {
            result = -7;
        } catch (ClassNotFoundException error) {
            result = -8;
        }
    }

    protected void pauseApp() {}
    protected void destroyApp(boolean unconditional) {}
    public void run() {}
}
