// SPDX-License-Identifier: GPL-3.0-only
package javax.microedition.media.control;

import javax.microedition.media.Control;

/** Clean-room JSR-135 MMAPI MetaDataControl interface. */
public interface MetaDataControl extends Control {
    String AUTHOR_KEY = "author";
    String COPYRIGHT_KEY = "copyright";
    String DATE_KEY = "date";
    String TITLE_KEY = "title";

    String[] getKeys();

    String getKeyValue(String key);
}
