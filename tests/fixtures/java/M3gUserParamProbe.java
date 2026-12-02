// SPDX-License-Identifier: GPL-3.0-only
import java.util.Hashtable;
import javax.microedition.m3g.Loader;
import javax.microedition.m3g.Object3D;
import javax.microedition.midlet.MIDlet;

public final class M3gUserParamProbe extends MIDlet {
    public static int paramOk;

    protected void startApp() {
        try {
            Object3D[] roots = Loader.load("/userparam.m3g");
            if (roots.length == 1) {
                Object uo = roots[0].getUserObject();
                if (uo instanceof Hashtable) {
                    Hashtable ht = (Hashtable) uo;
                    Object raw = ht.get(new Integer(134217727));
                    if (raw instanceof byte[]) {
                        byte[] data = (byte[]) raw;
                        if (data.length == 2 && data[0] == 42 && data[1] == 127) {
                            paramOk = 42;
                        }
                    }
                }
            }
        } catch (Throwable t) {
            paramOk = -1;
        }
    }

    protected void pauseApp() {}

    protected void destroyApp(boolean unconditional) {}
}
