// SPDX-License-Identifier: GPL-3.0-only
// Original compile-only MIDP API declaration; excluded from fixture JARs.
package javax.microedition.lcdui;

public class List extends Screen implements Choice {
    public static final Command SELECT_COMMAND = null;

    public List(String title, int listType) { super(title); }
    public List(String title, int listType, String[] strings, Image[] images) { super(title); }

    public native int size();
    public native int append(String text, Image image);
    public native void insert(int index, String text, Image image);
    public native void set(int index, String text, Image image);
    public native void delete(int index);
    public native void deleteAll();
    public native String getString(int index);
    public native Image getImage(int index);
    public native boolean isSelected(int index);
    public native int getSelectedIndex();
    public native int getSelectedFlags(boolean[] selected);
    public native void setSelectedIndex(int index, boolean selected);
    public native void setSelectedFlags(boolean[] selected);
    public native int getFitPolicy();
    public native void setFitPolicy(int fit);
    public native void setSelectCommand(Command command);
    public native void setTitle(String title);
}
