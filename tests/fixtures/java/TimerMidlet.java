// SPDX-License-Identifier: GPL-3.0-only
package timers;

import java.util.Date;
import java.util.Timer;
import java.util.TimerTask;
import javax.microedition.midlet.MIDlet;

public final class TimerMidlet extends MIDlet {
    static Timer timer;
    static int delayRuns;
    static int rateRuns;
    static int onceRuns;
    static int otherRuns;
    static int badRuns;
    static int invalidCalls;
    static long delayTime;
    static long rateTimes;
    static long datedFirst;
    static long datedLast;

    protected void startApp() {
        timer = new Timer();
        long now = System.currentTimeMillis();
        if (now == 1000) {
            timer.scheduleAtFixedRate(new TimerProbe(6), new Date(996), 2);
            TimerProbe removed = new TimerProbe(4);
            timer.schedule(removed, 1);
            timer.schedule(new TimerProbe(3), new Date(1004));
            if (!removed.cancel()) badRuns++;
            return;
        }
        if (now == 2000) {
            timer.schedule(new TimerProbe(4), new Date(9223372036854775807L));
            return;
        }
        timer.schedule(new TimerProbe(3), 20);
        TimerProbe delayed = new TimerProbe(1);
        timer.schedule(delayed, 2, 3);
        timer.scheduleAtFixedRate(new TimerProbe(2), 3, 2);
        timer.schedule(new TimerProbe(4), 25);
        Timer other;
        try {
            other = new Timer();
            other.schedule(new TimerProbe(5), 4);
        } catch (IllegalStateException unexpected) {
            badRuns++;
            return;
        }
        other.schedule(new TimerProbe(4), 6);

        TimerProbe cancelled = new TimerProbe(4);
        if (!cancelled.cancel() && !cancelled.cancel()) invalidCalls += 1;
        try { timer.schedule(cancelled, 0); }
        catch (IllegalStateException expected) { invalidCalls += 2; }
        try { timer.schedule(delayed, 0); }
        catch (IllegalStateException expected) { invalidCalls += 4; }
        TimerProbe invalid = new TimerProbe(4);
        try { timer.schedule(invalid, -1); }
        catch (IllegalArgumentException expected) { invalidCalls += 8; }
        try { timer.schedule(invalid, 1, 0); }
        catch (IllegalArgumentException expected) { invalidCalls += 16; }
        try { timer.schedule((TimerTask) null, 0); }
        catch (NullPointerException expected) { invalidCalls += 32; }
    }

    protected void pauseApp() {}
    protected void destroyApp(boolean unconditional) { timer.cancel(); }
}

final class TimerProbe extends TimerTask {
    private int kind;

    public TimerProbe(int kind) { this.kind = kind; }

    public void run() {
        if (kind == 1) {
            TimerMidlet.delayRuns++;
            TimerMidlet.delayTime = scheduledExecutionTime();
            if (TimerMidlet.delayRuns == 1) {
                try { Thread.sleep(3); }
                catch (InterruptedException error) { TimerMidlet.badRuns++; }
            } else if (!cancel()) {
                TimerMidlet.badRuns++;
            }
        } else if (kind == 2) {
            TimerMidlet.rateRuns++;
            TimerMidlet.rateTimes = 10 * TimerMidlet.rateTimes + scheduledExecutionTime();
            if (TimerMidlet.rateRuns == 3 && !cancel()) TimerMidlet.badRuns++;
        } else if (kind == 3) {
            TimerMidlet.onceRuns++;
            if (cancel()) TimerMidlet.badRuns++;
            TimerMidlet.timer.cancel();
            TimerProbe rejected = new TimerProbe(4);
            try { TimerMidlet.timer.schedule(rejected, 0); }
            catch (IllegalStateException expected) { TimerMidlet.invalidCalls += 64; }
        } else if (kind == 5) {
            TimerMidlet.otherRuns++;
            throw null;
        } else if (kind == 6) {
            TimerMidlet.rateRuns++;
            long scheduled = scheduledExecutionTime();
            if (TimerMidlet.rateRuns == 1) TimerMidlet.datedFirst = scheduled;
            TimerMidlet.datedLast = scheduled;
            if (TimerMidlet.rateRuns == 3 && !cancel()) TimerMidlet.badRuns++;
        } else {
            TimerMidlet.badRuns++;
        }
    }
}
