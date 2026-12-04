// SPDX-License-Identifier: GPL-3.0-only
package java.lang;

/** Compile-time stub matching Kilox VM's built-in java.lang.Object. */
public class Object {
    public Object() {}
    public boolean equals(Object obj) { return this == obj; }
    public int hashCode() { return 0; }
    public String toString() { return ""; }
    public final Class getClass() { return null; }
    public final void wait(long millis) throws InterruptedException {}
    public final void notifyAll() {}
}
