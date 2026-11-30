// SPDX-License-Identifier: GPL-3.0-only
package javax.microedition.pim;

/** Clean-room JSR-75 PIMItem interface. */
public interface PIMItem {
    int BINARY = 0;
    int BOOLEAN = 1;
    int DATE = 2;
    int INT = 3;
    int STRING = 4;
    int STRING_ARRAY = 5;
    int ATTR_NONE = 0;
    int EXTENDED_FIELD_MIN_VALUE = 16777216;
    int EXTENDED_ATTRIBUTE_MIN_VALUE = 16777216;

    int[] getFields();
    int countValues(int field);
    String getString(int field, int index);
    String[] getStringArray(int field, int index);
    PIMList getPIMList();
}
