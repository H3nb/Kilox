// SPDX-License-Identifier: MPL-2.0
package javax.microedition.pim;

/** Clean-room JSR-75 ContactList interface. */
public interface ContactList extends PIMList {
    Contact createContact();
    Contact importContact(Contact contact);
    void removeContact(Contact contact) throws PIMException;
}
