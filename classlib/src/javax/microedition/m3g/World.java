// SPDX-License-Identifier: GPL-3.0-only
package javax.microedition.m3g;

/** Clean-room JSR-184 M3G 1.1 World root scene-graph node. */
public class World extends Group {
    private Camera activeCamera;
    private Background background;

    public World() {}

    Object3D duplicateImpl() {
        World copy = new World();
        copyGroupTo(copy);
        copy.background = this.background;
        if (this.activeCamera != null) {
            Node mapped = findCorrespondingNode(this, copy, this.activeCamera);
            copy.activeCamera = mapped instanceof Camera ? (Camera) mapped : this.activeCamera;
        }
        return copy;
    }

    private static Node findCorrespondingNode(Group orig, Group copy, Node target) {
        int count = orig.getChildCount();
        for (int i = 0; i < count; i++) {
            Node oc = orig.getChild(i);
            Node cc = copy.getChild(i);
            if (oc == target) {
                return cc;
            }
            if (oc instanceof Group && cc instanceof Group) {
                Node found = findCorrespondingNode((Group) oc, (Group) cc, target);
                if (found != null) {
                    return found;
                }
            }
        }
        return null;
    }

    public int getReferences(Object3D[] references) {
        int count = super.getReferences(references);
        if (background != null) {
            if (references != null) references[count] = background;
            count++;
        }
        if (activeCamera != null) {
            if (references != null) references[count] = activeCamera;
            count++;
        }
        return count;
    }

    public void setBackground(Background background) {
        this.background = background;
    }

    public Background getBackground() {
        return background;
    }

    public void setActiveCamera(Camera camera) {
        this.activeCamera = camera;
    }

    public Camera getActiveCamera() {
        return activeCamera;
    }
}
