// SPDX-License-Identifier: GPL-3.0-only
package javax.microedition.pim;

import java.util.Enumeration;

/** Clean-room JSR-75 PIMList interface. */
public interface PIMList {
    String UNCATEGORIZED = null;

    void addCategory(String category) throws PIMException;
    void close() throws PIMException;
    void deleteCategory(String category, boolean deleteUnassignedItems) throws PIMException;
    String getArrayElementLabel(int stringArrayField, int arrayElement);
    String getAttributeLabel(int attribute);
    String[] getCategories() throws PIMException;
    int getFieldDataType(int field);
    String getFieldLabel(int field);
    String getName();
    int[] getSupportedArrayElements(int stringArrayField);
    int[] getSupportedAttributes(int field);
    int[] getSupportedFields();
    boolean isCategory(String category) throws PIMException;
    boolean isSupportedArrayElement(int stringArrayField, int arrayElement);
    boolean isSupportedAttribute(int field, int attribute);
    boolean isSupportedField(int field);
    Enumeration items() throws PIMException;
    Enumeration items(PIMItem matching) throws PIMException;
    Enumeration items(String matching) throws PIMException;
    Enumeration itemsByCategory(String category) throws PIMException;
    int maxCategories();
    int maxValues(int field);
    void renameCategory(String currentCategory, String newCategory) throws PIMException;
    int stringArraySize(int stringArrayField);
}
