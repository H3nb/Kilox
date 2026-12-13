// SPDX-License-Identifier: GPL-3.0-only
import javax.microedition.midlet.MIDlet;
import javax.microedition.midlet.MIDletStateChangeException;

// Load each nested class alone. Even an unreachable System.out reference
// elsewhere in the bundle would mask missing stream registration.
public final class MidletTrace {
    public static final class Direct extends MIDlet {
        protected void startApp() {
            new MIDletStateChangeException().printStackTrace();
        }
        protected void pauseApp() {}
        protected void destroyApp(boolean unconditional) {}
    }

    public static final class Caught extends MIDlet {
        protected void startApp() {
            try {
                throw new MIDletStateChangeException();
            } catch (MIDletStateChangeException e) {
                e.printStackTrace();
            }
        }
        protected void pauseApp() {}
        protected void destroyApp(boolean unconditional) {}
    }

    public static final class Base extends MIDlet {
        protected void startApp() {
            Exception e = new MIDletStateChangeException();
            e.printStackTrace();
        }
        protected void pauseApp() {}
        protected void destroyApp(boolean unconditional) {}
    }

    public static final class Explicit extends MIDlet {
        protected void startApp() {
            System.out.println(42);
            new MIDletStateChangeException().printStackTrace();
        }
        protected void pauseApp() {}
        protected void destroyApp(boolean unconditional) {}
    }

    public static final class Unrelated extends MIDlet {
        public void printStackTrace() {}
        protected void startApp() { printStackTrace(); }
        protected void pauseApp() {}
        protected void destroyApp(boolean unconditional) {}
    }
}
