// SPDX-License-Identifier: GPL-3.0-only
package javax.microedition.content;

import java.io.IOException;

/** Clean-room JSR-211 Registry. */
public class Registry {
    private static final Registry INSTANCE = new Registry();

    Registry() {}

    public static Registry getRegistry(String classname) {
        return INSTANCE;
    }

    public static ContentHandlerServer getServer(String classname) {
        return null;
    }

    public boolean invoke(Invocation invocation) throws IOException {
        if (invocation == null) {
            throw new NullPointerException();
        }
        return false;
    }

    public boolean invoke(Invocation invocation, Invocation previous) throws IOException {
        return invoke(invocation);
    }

    public Invocation getResponse(boolean wait) {
        return null;
    }

    public void setListener(ResponseListener listener) {}

    public ContentHandlerServer register(
        String classname,
        String[] types,
        String[] suffixes,
        String[] actions,
        ActionNameMap[] actionnames,
        String ID,
        String[] accessAllowed
    ) throws SecurityException, IllegalArgumentException, ClassNotFoundException, ContentHandlerException {
        throw new ContentHandlerException("Content handler registration not supported",
            ContentHandlerException.NO_REGISTERED_HANDLER);
    }

    public boolean unregister(String classname) {
        return false;
    }

    public ContentHandler[] findHandler(Invocation invocation) throws IOException {
        if (invocation == null) {
            throw new NullPointerException();
        }
        return new ContentHandler[0];
    }

    public ContentHandler[] forAction(String action) {
        return new ContentHandler[0];
    }

    public ContentHandler[] forContent(String content) {
        return new ContentHandler[0];
    }

    public ContentHandler forID(String ID, boolean exact) {
        return null;
    }

    public ContentHandler[] forSuffix(String suffix) {
        return new ContentHandler[0];
    }

    public ContentHandler[] forType(String type) {
        return new ContentHandler[0];
    }

    public String[] getActions() {
        return new String[0];
    }

    public String[] getIDs() {
        return new String[0];
    }

    public String[] getSuffixes() {
        return new String[0];
    }

    public String[] getTypes() {
        return new String[0];
    }
}
