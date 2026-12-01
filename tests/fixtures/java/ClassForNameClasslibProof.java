// SPDX-License-Identifier: GPL-3.0-only
import javax.microedition.midlet.MIDlet;

public final class ClassForNameClasslibProof extends MIDlet {
    public static int m3gOk;
    public static int arrayOk;
    public static int nokiaOk;
    public static int dynamicDateOk;
    public static int missingThrew;

    private static String concat(String a, String b) {
        return new StringBuffer(a).append(b).toString();
    }

    protected void startApp() {
        try {
            Class g3d = Class.forName("javax.microedition.m3g.Graphics3D");
            if ("javax.microedition.m3g.Graphics3D".equals(g3d.getName())) {
                m3gOk = 42;
            }
            Class nodeArr = Class.forName("[Ljavax.microedition.m3g.Node;");
            if (nodeArr.isArray()) {
                arrayOk = 42;
            }
            Class fullCanvas = Class.forName("com.nokia.mid.ui.FullCanvas");
            if ("com.nokia.mid.ui.FullCanvas".equals(fullCanvas.getName())) {
                nokiaOk = 42;
            }
            Class dateClass = Class.forName(concat("java.util.", "Date"));
            Object date = dateClass.newInstance();
            if (date != null && dateClass.isInstance(date)) {
                dynamicDateOk = 42;
            }
        } catch (Throwable unexpected) {
            return;
        }
        try {
            Class.forName("javax.microedition.m3g.NoSuchClass");
        } catch (ClassNotFoundException expected) {
            missingThrew = 42;
        }
    }

    protected void pauseApp() {}
    protected void destroyApp(boolean unconditional) {}
}
