// SPDX-License-Identifier: GPL-3.0-only
// Original, nonbinding WP03 guest-state proposal fixture.
public final class GuestStateGraph {
    private static GuestStateGraph root;
    private static int constructorCalls;

    private GuestStateGraph next;
    private int payload;

    public GuestStateGraph() {
        if (next == null && payload == 0) {
            payload = 10;
        } else {
            payload = -10;
        }
        constructorCalls = constructorCalls + 1;
    }

    public static int evaluate() {
        if (root != null) return 1;
        if (constructorCalls != 0) return 2;

        GuestStateGraph first = create();
        GuestStateGraph second = create();
        if (first == second) return 3;
        if (first.next != null || second.next != null) return 4;
        if (first.payload != 10 || second.payload != 10) return 5;
        if (constructorCalls != 2) return 6;

        root = first;
        return link(first, second);
    }

    private static GuestStateGraph create() {
        return new GuestStateGraph();
    }

    private static int link(GuestStateGraph parent, GuestStateGraph child) {
        if (root != parent) return 7;
        parent.next = child;
        return inspect(parent, child);
    }

    private static int inspect(GuestStateGraph parent, GuestStateGraph child) {
        GuestStateGraph alias = root.next;
        if (alias != child) return 8;
        if (alias == root) return 9;
        if (alias.next != null) return 10;
        if (alias.payload != 10 || parent.payload != 10) return 11;

        alias.payload = alias.payload + 5;
        return finish(parent, child, alias);
    }

    private static int finish(GuestStateGraph parent, GuestStateGraph child,
            GuestStateGraph alias) {
        if (parent != root) return 12;
        if (parent.next != child) return 13;
        if (child != alias) return 14;
        if (parent.payload != 10 || child.payload != 15) return 15;
        if (constructorCalls != 2) return 16;
        return 0;
    }
}
