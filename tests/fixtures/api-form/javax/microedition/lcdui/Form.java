// SPDX-License-Identifier: GPL-3.0-only
// Original compile-only MIDP API declaration; excluded from the fixture JAR.
package javax.microedition.lcdui;

public class Form extends Screen {
    public Form(String title) {
        super(title);
    }

    public Form(String title, Item[] items) {
        super(title);
    }

    public native int append(Item item);

    public native int append(String text);

    public native void insert(int itemNum, Item item);

    public native void set(int itemNum, Item item);

    public native Item get(int itemNum);

    public native int size();

    public native void setItemStateListener(ItemStateListener listener);

    public native void delete(int itemNum);

    public native void deleteAll();
}
