// SPDX-License-Identifier: GPL-3.0-only
package com.mascotcapsule.micro3d.v3;

import java.io.IOException;

public class ActionTable {
    int[] table;

    public ActionTable(byte[] data) {
        if (data == null) throw new NullPointerException();
        table = load(data);
        if (table == null) throw new IllegalArgumentException("Unsupported or invalid MTRA action table");
    }

    public ActionTable(String name) throws IOException {
        this(MascotResource.read(name));
    }

    public final void dispose() {
        table = null;
    }

    public final int getNumAction() {
        return getNumActions();
    }

    public final int getNumActions() {
        return table == null ? 0 : table[0];
    }

    public final int getNumFrame(int idx) {
        return getNumFrames(idx);
    }

    public final int getNumFrames(int idx) {
        if (table == null) return 0;
        if (idx < 0 || idx >= table[0]) throw new IllegalArgumentException();
        return table[2 + idx] << 16;
    }

    private static native int[] load(byte[] data);
}
