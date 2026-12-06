// SPDX-License-Identifier: GPL-3.0-only
package javax.microedition.rms;

final class RecordEnumerationImpl implements RecordEnumeration, RecordListener {
    private final RecordStore store;
    private final RecordFilter filter;
    private final RecordComparator comparator;
    private int[] ids;
    // -1 means reset. Both traversal directions can start from this position.
    private int cursor = -1;
    private boolean updated;
    private boolean refreshing;
    private boolean destroyed;

    private RecordEnumerationImpl(RecordStore store, RecordFilter filter, RecordComparator comparator) {
        this.store = store;
        this.filter = filter;
        this.comparator = comparator;
    }

    static RecordEnumeration create(RecordStore store, RecordFilter filter,
            RecordComparator comparator, boolean keepUpdated) {
        if (store == null) throw new NullPointerException();
        RecordEnumerationImpl enumeration = new RecordEnumerationImpl(store, filter, comparator);
        enumeration.setUpdated(keepUpdated);
        boolean built = false;
        try {
            enumeration.refresh(false, false);
            built = true;
            return enumeration;
        } finally {
            if (!built) enumeration.setUpdated(false);
        }
    }

    private static native int[] recordIds(RecordStore store);
    private static native long storeVersion(RecordStore store, boolean requireOpen);

    private byte[] payload(int id) throws RecordStoreException {
        byte[] bytes = store.getRecord(id);
        return bytes == null ? new byte[0] : bytes;
    }

    private static byte[] copy(byte[] bytes) {
        byte[] copy = new byte[bytes.length];
        System.arraycopy(bytes, 0, copy, 0, bytes.length);
        return copy;
    }

    private int[] select(int[] candidates, byte[][] payloads) {
        if (filter == null && comparator == null) return candidates;
        int selected = 0;
        for (int i = 0; i < candidates.length; i++) {
            byte[] data = payloads[i];
            if (filter != null && !filter.matches(copy(data))) continue;
            int id = candidates[i];
            int at = selected++;
            // Stable ordering: equivalent records retain their original order.
            if (comparator != null) {
                while (at > 0 && comparator.compare(copy(payloads[at - 1]), copy(data))
                        == RecordComparator.FOLLOWS) {
                    candidates[at] = candidates[at - 1];
                    payloads[at] = payloads[at - 1];
                    at--;
                }
            }
            candidates[at] = id;
            payloads[at] = data;
        }
        if (selected == candidates.length) return candidates;
        int[] result = new int[selected];
        System.arraycopy(candidates, 0, result, 0, selected);
        return result;
    }

    private synchronized boolean claimRefresh(boolean automatic) {
        if (automatic && (destroyed || !updated)) return false;
        checkLive();
        if (refreshing) return false;
        refreshing = true;
        return true;
    }

    private void refresh(boolean preserve, boolean automatic) {
        if (!claimRefresh(automatic)) return;
        boolean released = false;
        try {
            for (;;) {
                long version = storeVersion(store, true);
                int[] candidates = recordIds(store);
                byte[][] payloads = null;
                if (filter != null || comparator != null) {
                    payloads = new byte[candidates.length][];
                    try {
                        for (int i = 0; i < candidates.length; i++) {
                            payloads[i] = payload(candidates[i]);
                        }
                    } catch (InvalidRecordIDException removed) {
                        continue;
                    } catch (RecordStoreException closed) {
                        storeVersion(store, true);
                        throw new IllegalStateException();
                    }
                }
                if (storeVersion(store, true) != version) continue;
                int[] next = select(candidates, payloads);
                synchronized (this) {
                    if (destroyed || (automatic && !updated)) return;
                    long current = storeVersion(store, !automatic);
                    if (current < 0) return;
                    if (updated && current != version) continue;
                    cursor = preserve && ids != null ? relocateCursor(next) : -1;
                    ids = next;
                    refreshing = false;
                    released = true;
                    return;
                }
            }
        } catch (RuntimeException | Error failure) {
            if (automatic) setUpdated(false);
            throw failure;
        } finally {
            if (!released) finishRefresh();
        }
    }

    private synchronized void finishRefresh() { refreshing = false; }

    private int relocateCursor(int[] next) {
        if (cursor < 0) return -1;
        for (int i = cursor; i < ids.length; i++) {
            int position = indexOf(next, ids[i]);
            if (position >= 0) return position;
        }
        for (int i = cursor - 1; i >= 0; i--) {
            int position = indexOf(next, ids[i]);
            if (position >= 0) return position + 1;
        }
        return next.length;
    }

    private static int indexOf(int[] entries, int id) {
        for (int i = 0; i < entries.length; i++) {
            if (entries[i] == id) return i;
        }
        return -1;
    }

    public void recordAdded(RecordStore store, int id) { refresh(true, true); }
    public void recordChanged(RecordStore store, int id) { refresh(true, true); }
    public void recordDeleted(RecordStore store, int id) { refresh(true, true); }

    private synchronized void setUpdated(boolean enabled) {
        if (enabled == updated) return;
        if (enabled) store.addRecordListener(this);
        else store.removeRecordListener(this);
        updated = enabled;
    }

    public void keepUpdated(boolean enabled) {
        checkLive();
        storeVersion(store, true);
        setUpdated(enabled);
        if (enabled) refresh(true, false);
    }

    public synchronized boolean isKeptUpdated() {
        checkLive();
        return updated && storeVersion(store, false) >= 0;
    }

    public void rebuild() { refresh(false, false); }

    public synchronized void destroy() {
        checkLive();
        setUpdated(false);
        destroyed = true;
        ids = null;
    }

    private void checkLive() {
        if (destroyed) throw new IllegalStateException();
    }

    public synchronized int numRecords() {
        checkLive();
        storeVersion(store, true);
        return ids.length;
    }

    public synchronized void reset() {
        checkLive();
        storeVersion(store, true);
        cursor = -1;
    }

    public synchronized boolean hasNextElement() {
        checkLive();
        return storeVersion(store, false) >= 0 && ids.length != 0 && cursor < ids.length;
    }

    public synchronized boolean hasPreviousElement() {
        checkLive();
        return storeVersion(store, false) >= 0 && ids.length != 0 && cursor != 0;
    }

    public synchronized int nextRecordId() throws InvalidRecordIDException {
        checkLive();
        storeVersion(store, true);
        int position = cursor < 0 ? 0 : cursor;
        if (position == ids.length) throw new InvalidRecordIDException();
        cursor = position + 1;
        return ids[position];
    }

    public synchronized int previousRecordId() throws InvalidRecordIDException {
        checkLive();
        storeVersion(store, true);
        int position = cursor < 0 ? ids.length : cursor;
        if (position == 0) throw new InvalidRecordIDException();
        cursor = position - 1;
        return ids[cursor];
    }

    public byte[] nextRecord() throws RecordStoreException { return payload(nextRecordId()); }
    public byte[] previousRecord() throws RecordStoreException { return payload(previousRecordId()); }
}
