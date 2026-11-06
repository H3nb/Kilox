// SPDX-License-Identifier: GPL-3.0-only
import org.j2mevm.probe.SessionServices;

public class SessionServiceProof {
    private static SessionServiceProof saved;

    public static int boot() {
        saved = new SessionServiceProof();
        saved.key(7);
        return SessionServices.getRecordInt(1);
    }

    public static int peer() {
        return 99;
    }

    public static int badPixel() {
        return SessionServices.setPixel(-1, 0, 255);
    }

    public void key(int code) {
        SessionServices.putRecordInt(1, code);
        SessionServices.setPixel(1, 0, SessionServices.getRecordInt(1));
    }
}
