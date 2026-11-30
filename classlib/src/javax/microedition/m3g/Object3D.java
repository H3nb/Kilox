// SPDX-License-Identifier: GPL-3.0-only
package javax.microedition.m3g;

/** Clean-room JSR-184 M3G 1.1 Object3D base class. */
public abstract class Object3D {
    private int userID;
    private Object userObject;

    Object3D() {}

    public final Object3D duplicate() {
        Object3D copy = duplicateImpl();
        copy.userID = this.userID;
        copy.userObject = this.userObject;
        return copy;
    }

    abstract Object3D duplicateImpl();

    public int getReferences(Object3D[] references) {
        return 0;
    }

    public Object3D find(int userID) {
        if (this.userID == userID) {
            return this;
        }
        int count = getReferences(null);
        if (count <= 0) {
            return null;
        }
        Object3D[] refs = new Object3D[count];
        int filled = getReferences(refs);
        for (int i = 0; i < filled; i++) {
            Object3D child = refs[i];
            if (child != null) {
                Object3D found = child.find(userID);
                if (found != null) {
                    return found;
                }
            }
        }
        return null;
    }

    public final int animate(int time) {
        return 0x7fffffff;
    }

    public void setUserID(int userID) {
        this.userID = userID;
    }

    public int getUserID() {
        return userID;
    }

    public void setUserObject(Object userObject) {
        this.userObject = userObject;
    }

    public Object getUserObject() {
        return userObject;
    }
}
