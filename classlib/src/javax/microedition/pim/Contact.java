// SPDX-License-Identifier: GPL-3.0-only
package javax.microedition.pim;

/** Clean-room JSR-75 Contact interface. */
public interface Contact extends PIMItem {
    int ADDR = 100;
    int BIRTHDAY = 101;
    int CLASS = 102;
    int EMAIL = 103;
    int FORMATTED_ADDR = 104;
    int FORMATTED_NAME = 105;
    int NAME = 106;
    int NICKNAME = 107;
    int NOTE = 108;
    int ORG = 109;
    int PHOTO = 110;
    int PHOTO_URL = 111;
    int PUBLIC_KEY = 112;
    int PUBLIC_KEY_STRING = 113;
    int REVISION = 114;
    int TEL = 115;
    int TITLE = 116;
    int UID = 117;
    int URL = 118;

    int NAME_FAMILY = 0;
    int NAME_GIVEN = 1;
    int NAME_OTHER = 2;
    int NAME_PREFIX = 3;
    int NAME_SUFFIX = 4;

    int getPreferredIndex(int field);
}
