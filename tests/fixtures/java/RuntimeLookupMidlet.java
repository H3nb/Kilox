// SPDX-License-Identifier: GPL-3.0-only
import java.io.InputStream;
import javax.microedition.midlet.MIDlet;

public final class RuntimeLookupMidlet extends MIDlet {
    static int results;
    static int initialized;
    static int failures;

    protected void startApp() {
        try {
            InputStream names = getClass().getResourceAsStream("/lookup.txt");
            String bootstrap = readName(names);
            String guest = readName(names);
            String array = readName(names);
            String failed = readName(names);
            String missing = readName(names);
            names.close();

            Class builtIn = Class.forName(bootstrap);
            if (builtIn == Class.forName(bootstrap) && bootstrap.equals(builtIn.getName())) results |= 1;
            if (Class.forName(array).isArray() && initialized == 0) results |= 2;
            Class type = Class.forName(guest);
            if (initialized == 1 && guest.equals(type.getName())) results |= 4;
            if (type == Class.forName(guest) && initialized == 1) results |= 8;

            try {
                Class.forName(missing);
            } catch (ClassNotFoundException expected) {
                results |= 16;
            }
            try {
                Class.forName(failed);
            } catch (Error expected) {
                if (failures == 1) results |= 32;
            }
            try {
                Class.forName(failed);
            } catch (NoClassDefFoundError expected) {
                if (failures == 1) results |= 64;
            }
        } catch (Exception failure) {
            results = -1;
        }
    }

    private static String readName(InputStream input) throws java.io.IOException {
        StringBuffer name = new StringBuffer();
        int next;
        while ((next = input.read()) != -1 && next != '\n') name.append((char) next);
        return name.toString();
    }

    protected void pauseApp() {}
    protected void destroyApp(boolean unconditional) {}
}

final class LookupTarget {
    static { RuntimeLookupMidlet.initialized++; }
}

final class LookupBroken {
    static {
        RuntimeLookupMidlet.failures++;
        if (RuntimeLookupMidlet.failures == 1) throw new IllegalStateException();
    }
}
