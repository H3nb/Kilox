// SPDX-License-Identifier: GPL-3.0-only
package javax.microedition.pim;

import java.util.Enumeration;

/** Clean-room JSR-75 PIMList interface. */
public interface PIMList {
    String UNCATEGORIZED = null;

    void close() throws PIMException;
    String getName();
    Enumeration items() throws PIMException;
    boolean isSupportedField(int field);
}
