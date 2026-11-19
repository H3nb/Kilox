// SPDX-License-Identifier: GPL-3.0-only
// Original compile-only MIDP API declaration; excluded from fixture JARs.
package javax.microedition.lcdui;

public class Command {
    public static final int OK = 4;

    public Command(String label, int commandType, int priority) {
    }

    public native String getLabel();

    public native int getCommandType();

    public native int getPriority();
}
