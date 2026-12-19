// SPDX-License-Identifier: MPL-2.0
package java.util;

final class TimerWorker implements Runnable {
    private final Timer timer;

    TimerWorker(Timer timer) { this.timer = timer; }

    public void run() { timer.runTasks(); }
}
