// SPDX-License-Identifier: GPL-3.0-only
package javax.microedition.m3g;

/** Clean-room JSR-184 M3G 1.1 Group scene-graph container node. */
public class Group extends Node {
    private Node[] children = new Node[4];
    private int childCount;

    public Group() {}

    void copyGroupTo(Group dst) {
        copyNodeTo(dst);
        for (int i = 0; i < childCount; i++) {
            Node childCopy = (Node) children[i].duplicate();
            dst.addChild(childCopy);
        }
    }

    Object3D duplicateImpl() {
        Group copy = new Group();
        copyGroupTo(copy);
        return copy;
    }

    public int getReferences(Object3D[] references) {
        if (references != null) {
            for (int i = 0; i < childCount; i++) {
                references[i] = children[i];
            }
        }
        return childCount;
    }

    public void addChild(Node child) {
        if (child == null) {
            throw new NullPointerException();
        }
        if (child == this || child instanceof World || child.parent != null) {
            throw new IllegalArgumentException();
        }
        // Prevent cycles: child must not be an ancestor of this group.
        Node ancestor = this.parent;
        while (ancestor != null) {
            if (ancestor == child) {
                throw new IllegalArgumentException();
            }
            ancestor = ancestor.parent;
        }
        if (childCount == children.length) {
            Node[] next = new Node[children.length * 2];
            System.arraycopy(children, 0, next, 0, childCount);
            children = next;
        }
        children[childCount++] = child;
        child.parent = this;
    }

    public void removeChild(Node child) {
        if (child == null || child.parent != this) {
            return;
        }
        for (int i = 0; i < childCount; i++) {
            if (children[i] == child) {
                int remaining = childCount - i - 1;
                if (remaining > 0) {
                    System.arraycopy(children, i + 1, children, i, remaining);
                }
                children[--childCount] = null;
                child.parent = null;
                return;
            }
        }
    }

    public int getChildCount() {
        return childCount;
    }

    public Node getChild(int index) {
        if (index < 0 || index >= childCount) {
            throw new IndexOutOfBoundsException();
        }
        return children[index];
    }
}
