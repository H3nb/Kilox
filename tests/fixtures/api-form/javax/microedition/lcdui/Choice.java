// SPDX-License-Identifier: GPL-3.0-only
// Original compile-only MIDP API declaration; excluded from fixture JARs.
package javax.microedition.lcdui;

public interface Choice {
    int EXCLUSIVE = 1;
    int MULTIPLE = 2;
    int IMPLICIT = 3;
    int POPUP = 4;

    int append(String stringPart, Image imagePart);

    void insert(int elementNum, String stringPart, Image imagePart);

    void set(int elementNum, String stringPart, Image imagePart);

    void delete(int elementNum);

    String getString(int elementNum);

    Image getImage(int elementNum);

    boolean isSelected(int elementNum);

    int getSelectedIndex();

    int getSelectedFlags(boolean[] selectedArray);

    void setSelectedIndex(int elementNum, boolean selected);

    void setSelectedFlags(boolean[] selectedArray);

    int size();
}
