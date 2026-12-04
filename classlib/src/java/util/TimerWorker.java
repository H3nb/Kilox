// SPDX-License-Identifier: GPL-3.0-only
package java.util;

final class TimerWorker implements Runnable {
    private final Timer timer;

    TimerWorker(Timer timer) { this.timer = timer; }

    public void run() { timer.runTasks(); }
}
