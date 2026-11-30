// SPDX-License-Identifier: GPL-3.0-only
package javax.microedition.pim;

/** Clean-room JSR-75 ContactList interface. */
public interface ContactList extends PIMList {
    Contact createContact();
    Contact importContact(Contact contact);
    void removeContact(Contact contact) throws PIMException;
}
