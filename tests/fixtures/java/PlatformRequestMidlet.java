// SPDX-License-Identifier: GPL-3.0-only
import javax.microedition.io.ConnectionNotFoundException;
import javax.microedition.midlet.MIDlet;

public final class PlatformRequestMidlet extends MIDlet {
    public int stage;
    public int concurrentResult;
    public int exitResult;
    public int unsupportedCaught;
    public int nullCaught;
    public int cancelResult;
    public int pairFirstResult;
    public int pairSecondResult;

    private boolean request(String url) {
        try {
            return platformRequest(url);
        } catch (ConnectionNotFoundException unsupported) {
            return false;
        }
    }

    protected void startApp() {
        concurrentResult = request("http://fixture.invalid/immediate") ? 1 : 0;
        stage = 1;
        exitResult = request("tel:5550100") ? 1 : 0;
        stage = 2;
        try {
            platformRequest("unsupported:action");
        } catch (ConnectionNotFoundException expected) {
            unsupportedCaught = 1;
        }
        stage = 3;
        try {
            platformRequest(null);
        } catch (NullPointerException expected) {
            nullCaught = 1;
        } catch (ConnectionNotFoundException unexpected) {
            nullCaught = -1;
        }
        stage = 4;
        cancelResult = request("") ? 1 : 0;
        stage = 5;
        exitResult = request("https://fixture.invalid/latest") ? 1 : 0;
        stage = 6;
        pairFirstResult = request("http://fixture.invalid/pair-first") ? 1 : 0;
        stage = 7;
        pairSecondResult = request("http://fixture.invalid/pair-second") ? 1 : 0;
        stage = 8;
    }

    protected void pauseApp() {
    }

    protected void destroyApp(boolean unconditional) {
    }
}
