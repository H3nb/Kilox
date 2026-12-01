// SPDX-License-Identifier: GPL-3.0-only
package java.util;

/**
 * Clean-room CLDC 1.1 {@code java.util.Hashtable} implementation using
 * open addressing with parallel arrays (zero per-entry object allocation).
 */
public class Hashtable {
    private static final Object TOMBSTONE = new Object();

    private Object[] keys;
    private Object[] values;
    private int[] hashes;
    private int count;
    private int used;
    private int threshold;
    private int modCount;

    public Hashtable() {
        this(11);
    }

    public Hashtable(int initialCapacity) {
        if (initialCapacity < 0) {
            throw new IllegalArgumentException();
        }
        int capacity = initialCapacity == 0 ? 1 : initialCapacity;
        this.keys = new Object[capacity];
        this.values = new Object[capacity];
        this.hashes = new int[capacity];
        int t = (capacity * 3) / 4;
        this.threshold = t > 0 ? t : 1;
    }

    public synchronized int size() {
        return count;
    }

    public synchronized boolean isEmpty() {
        return count == 0;
    }

    public synchronized Enumeration keys() {
        Object[] snapshot = new Object[count];
        int pos = 0;
        Object[] ks = keys;
        for (int i = 0; i < ks.length; i++) {
            Object k = ks[i];
            if (k != null && k != TOMBSTONE && pos < snapshot.length) {
                snapshot[pos++] = k;
            }
        }
        return new HashtableEnumeration(snapshot);
    }

    public synchronized Enumeration elements() {
        Object[] snapshot = new Object[count];
        int pos = 0;
        Object[] ks = keys;
        Object[] vs = values;
        for (int i = 0; i < ks.length; i++) {
            Object k = ks[i];
            if (k != null && k != TOMBSTONE && pos < snapshot.length) {
                snapshot[pos++] = vs[i];
            }
        }
        return new HashtableEnumeration(snapshot);
    }

    public synchronized boolean contains(Object value) {
        if (value == null) {
            throw new NullPointerException();
        }
        for (;;) {
            int gen = modCount;
            Object[] ks = keys;
            Object[] vs = values;
            boolean restart = false;
            for (int i = ks.length - 1; i >= 0; i--) {
                Object k = ks[i];
                if (k != null && k != TOMBSTONE) {
                    boolean eq = vs[i].equals(value);
                    if (modCount != gen) {
                        restart = true;
                        break;
                    }
                    if (eq) {
                        return true;
                    }
                }
            }
            if (!restart) {
                return false;
            }
        }
    }

    public synchronized boolean containsKey(Object key) {
        if (key == null) {
            throw new NullPointerException();
        }
        int hash = key.hashCode();
        for (;;) {
            int gen = modCount;
            Object[] ks = keys;
            int[] hs = hashes;
            int len = ks.length;
            int start = (hash & 0x7FFFFFFF) % len;
            boolean restart = false;
            for (int step = 0; step < len; step++) {
                int idx = start + step;
                if (idx >= len) {
                    idx -= len;
                }
                Object k = ks[idx];
                if (k == null) {
                    break;
                }
                if (k != TOMBSTONE && hs[idx] == hash) {
                    boolean eq = k.equals(key);
                    if (modCount != gen) {
                        restart = true;
                        break;
                    }
                    if (eq) {
                        return true;
                    }
                }
            }
            if (!restart) {
                return false;
            }
        }
    }

    public synchronized Object get(Object key) {
        if (key == null) {
            throw new NullPointerException();
        }
        int hash = key.hashCode();
        for (;;) {
            int gen = modCount;
            Object[] ks = keys;
            Object[] vs = values;
            int[] hs = hashes;
            int len = ks.length;
            int start = (hash & 0x7FFFFFFF) % len;
            boolean restart = false;
            for (int step = 0; step < len; step++) {
                int idx = start + step;
                if (idx >= len) {
                    idx -= len;
                }
                Object k = ks[idx];
                if (k == null) {
                    break;
                }
                if (k != TOMBSTONE && hs[idx] == hash) {
                    boolean eq = k.equals(key);
                    if (modCount != gen) {
                        restart = true;
                        break;
                    }
                    if (eq) {
                        return vs[idx];
                    }
                }
            }
            if (!restart) {
                return null;
            }
        }
    }

    protected void rehash() {
        Object[] oldKeys = keys;
        Object[] oldValues = values;
        int[] oldHashes = hashes;
        int oldCapacity = oldKeys.length;
        int newCapacity = oldCapacity * 2 + 1;
        if (newCapacity < oldCapacity) {
            newCapacity = oldCapacity;
        }
        Object[] newKeys = new Object[newCapacity];
        Object[] newValues = new Object[newCapacity];
        int[] newHashes = new int[newCapacity];
        modCount++;
        int t = (newCapacity * 3) / 4;
        threshold = t > 0 ? t : 1;
        int newCount = 0;
        for (int i = 0; i < oldCapacity; i++) {
            Object k = oldKeys[i];
            if (k != null && k != TOMBSTONE) {
                int h = oldHashes[i];
                int idx = (h & 0x7FFFFFFF) % newCapacity;
                while (newKeys[idx] != null) {
                    idx++;
                    if (idx == newCapacity) {
                        idx = 0;
                    }
                }
                newKeys[idx] = k;
                newValues[idx] = oldValues[i];
                newHashes[idx] = h;
                newCount++;
            }
        }
        keys = newKeys;
        values = newValues;
        hashes = newHashes;
        count = newCount;
        used = newCount;
    }

    public synchronized Object put(Object key, Object value) {
        if (key == null || value == null) {
            throw new NullPointerException();
        }
        int hash = key.hashCode();
        for (;;) {
            int gen = modCount;
            Object[] ks = keys;
            Object[] vs = values;
            int[] hs = hashes;
            int len = ks.length;
            int start = (hash & 0x7FFFFFFF) % len;
            int firstTombstone = -1;
            int insertIdx = -1;
            boolean restart = false;
            for (int step = 0; step < len; step++) {
                int idx = start + step;
                if (idx >= len) {
                    idx -= len;
                }
                Object k = ks[idx];
                if (k == null) {
                    insertIdx = firstTombstone != -1 ? firstTombstone : idx;
                    break;
                }
                if (k == TOMBSTONE) {
                    if (firstTombstone == -1) {
                        firstTombstone = idx;
                    }
                    continue;
                }
                if (hs[idx] == hash) {
                    boolean eq = k.equals(key);
                    if (modCount != gen) {
                        restart = true;
                        break;
                    }
                    if (eq) {
                        Object old = vs[idx];
                        vs[idx] = value;
                        return old;
                    }
                }
            }
            if (restart) {
                continue;
            }
            if (used >= threshold || insertIdx == -1) {
                rehash();
                ks = keys;
                vs = values;
                hs = hashes;
                len = ks.length;
                int idx = (hash & 0x7FFFFFFF) % len;
                while (ks[idx] != null) {
                    idx++;
                    if (idx == len) {
                        idx = 0;
                    }
                }
                insertIdx = idx;
            }
            modCount++;
            if (ks[insertIdx] == null) {
                used++;
            }
            ks[insertIdx] = key;
            vs[insertIdx] = value;
            hs[insertIdx] = hash;
            count++;
            return null;
        }
    }

    public synchronized Object remove(Object key) {
        if (key == null) {
            throw new NullPointerException();
        }
        int hash = key.hashCode();
        for (;;) {
            int gen = modCount;
            Object[] ks = keys;
            Object[] vs = values;
            int[] hs = hashes;
            int len = ks.length;
            int start = (hash & 0x7FFFFFFF) % len;
            boolean restart = false;
            for (int step = 0; step < len; step++) {
                int idx = start + step;
                if (idx >= len) {
                    idx -= len;
                }
                Object k = ks[idx];
                if (k == null) {
                    break;
                }
                if (k != TOMBSTONE && hs[idx] == hash) {
                    boolean eq = k.equals(key);
                    if (modCount != gen) {
                        restart = true;
                        break;
                    }
                    if (eq) {
                        modCount++;
                        Object old = vs[idx];
                        ks[idx] = TOMBSTONE;
                        vs[idx] = null;
                        count--;
                        return old;
                    }
                }
            }
            if (!restart) {
                return null;
            }
        }
    }

    public synchronized void clear() {
        Object[] ks = keys;
        Object[] vs = values;
        modCount++;
        for (int i = ks.length - 1; i >= 0; i--) {
            ks[i] = null;
            vs[i] = null;
        }
        count = 0;
        used = 0;
    }

    public synchronized String toString() {
        if (count == 0) {
            return "{}";
        }
        StringBuffer sb = new StringBuffer();
        sb.append('{');
        int seen = 0;
        Object[] ks = keys;
        Object[] vs = values;
        for (int i = 0; i < ks.length; i++) {
            Object k = ks[i];
            if (k != null && k != TOMBSTONE) {
                if (seen > 0) {
                    sb.append(", ");
                }
                sb.append(k == this ? "(this Map)" : k.toString());
                sb.append('=');
                Object v = vs[i];
                sb.append(v == this ? "(this Map)" : v.toString());
                seen++;
            }
        }
        sb.append('}');
        return sb.toString();
    }
}
