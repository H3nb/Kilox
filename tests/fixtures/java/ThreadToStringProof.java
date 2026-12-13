// SPDX-License-Identifier: GPL-3.0-only
public class ThreadToStringProof {
    public static int verify() {
        int mask = 0;
        Thread def = new Thread();
        if ("Thread[Thread,5]".equals(def.toString())) {
            mask |= 1;
        }
        Thread named = new Thread("worker");
        named.setPriority(Thread.MAX_PRIORITY);
        if ("Thread[worker,10]".equals(named.toString())) {
            mask |= 2;
        }
        Object poly = named;
        if ("Thread[worker,10]".equals(poly.toString())) {
            mask |= 4;
        }
        Thread cur = Thread.currentThread();
        if (cur != null && cur.toString().startsWith("Thread[") && cur.toString().endsWith("]")) {
            mask |= 8;
        }
        return mask;
    }

    public static int idle() {
        return 0;
    }
}
