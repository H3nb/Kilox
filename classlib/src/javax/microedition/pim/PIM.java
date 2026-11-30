// SPDX-License-Identifier: GPL-3.0-only
package javax.microedition.pim;

/** Clean-room JSR-75 PIM entry point. */
public abstract class PIM {
    public static final int CONTACT_LIST = 1;
    public static final int EVENT_LIST = 2;
    public static final int TODO_LIST = 3;
    public static final int READ_ONLY = 1;
    public static final int WRITE_ONLY = 2;
    public static final int READ_WRITE = 3;

    private static PIM instance;

    protected PIM() {}

    public static PIM getInstance() {
        if (instance == null) {
            instance = new DefaultPIM();
        }
        return instance;
    }

    public abstract String[] listPIMLists(int pimListType);

    public abstract PIMList openPIMList(int pimListType, int mode) throws PIMException;

    public abstract PIMList openPIMList(int pimListType, int mode, String name) throws PIMException;
}
