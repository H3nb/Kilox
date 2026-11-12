// SPDX-License-Identifier: GPL-3.0-only
public final class GcNode {
    public GcNode next;
    public int value;

    public GcNode(GcNode next, int value) {
        this.next = next;
        this.value = value;
    }
}
