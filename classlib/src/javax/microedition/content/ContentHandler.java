// SPDX-License-Identifier: MPL-2.0
package javax.microedition.content;

/** Clean-room JSR-211 ContentHandler interface. */
public interface ContentHandler {
    String ACTION_EDIT = "edit";
    String ACTION_EXECUTE = "execute";
    String ACTION_INSTALL = "install";
    String ACTION_NEW = "new";
    String ACTION_OPEN = "open";
    String ACTION_PRINT = "print";
    String ACTION_SAVE = "save";
    String ACTION_SELECT = "select";
    String ACTION_SEND = "send";
    String ACTION_STOP = "stop";
    String UNIVERSAL_TYPE = "*";

    String getID();
    String getAppName();
    String getAuthority();
    String getVersion();
}
