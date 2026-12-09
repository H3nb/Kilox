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

    void addBinary(int field, int attributes, byte[] value, int offset, int length);
    void addBoolean(int field, int attributes, boolean value);
    void addDate(int field, int attributes, long value);
    void addInt(int field, int attributes, int value);
    void addString(int field, int attributes, String value);
    void addStringArray(int field, int attributes, String[] value);
    void addToCategory(String category) throws PIMException;
    void commit() throws PIMException;
    int countValues(int field);
    int getAttributes(int field, int index);
    byte[] getBinary(int field, int index);
    boolean getBoolean(int field, int index);
    String[] getCategories();
    long getDate(int field, int index);
    int[] getFields();
    int getInt(int field, int index);
    PIMList getPIMList();
    String getString(int field, int index);
    String[] getStringArray(int field, int index);
    boolean isModified();
    int maxCategories();
    void removeFromCategory(String category);
    void removeValue(int field, int index);
    void setBinary(int field, int index, int attributes, byte[] value, int offset, int length);
    void setBoolean(int field, int index, int attributes, boolean value);
    void setDate(int field, int index, int attributes, long value);
    void setInt(int field, int index, int attributes, int value);
    void setString(int field, int index, int attributes, String value);
    void setStringArray(int field, int index, int attributes, String[] value);
}
