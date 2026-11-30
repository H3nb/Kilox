// SPDX-License-Identifier: GPL-3.0-only
package javax.microedition.pim;

/** Default host-neutral JSR-75 PIM implementation (no host contacts/events exposed). */
final class DefaultPIM extends PIM {
    public String[] listPIMLists(int pimListType) {
        if (pimListType != CONTACT_LIST && pimListType != EVENT_LIST && pimListType != TODO_LIST) {
            throw new IllegalArgumentException();
        }
        return new String[0];
    }

    public PIMList openPIMList(int pimListType, int mode) throws PIMException {
        throw new PIMException("PIM lists not available", PIMException.FEATURE_NOT_SUPPORTED);
    }

    public PIMList openPIMList(int pimListType, int mode, String name) throws PIMException {
        throw new PIMException("PIM lists not available", PIMException.FEATURE_NOT_SUPPORTED);
    }
}
