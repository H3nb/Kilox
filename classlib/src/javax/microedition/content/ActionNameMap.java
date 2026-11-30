// SPDX-License-Identifier: GPL-3.0-only
package javax.microedition.content;

/** Clean-room JSR-211 ActionNameMap. */
public final class ActionNameMap {
    private final String[] actions;
    private final String[] actionNames;
    private final String locale;

    public ActionNameMap(String[] actions, String[] actionNames, String locale) {
        if (actions == null || actionNames == null || locale == null) {
            throw new NullPointerException();
        }
        this.actions = actions;
        this.actionNames = actionNames;
        this.locale = locale;
    }

    public String getLocale() { return locale; }
    public int size() { return actions.length; }
    public String getActionName(String action) {
        for (int i = 0; i < actions.length && i < actionNames.length; i++) {
            if (action != null && action.equals(actions[i])) return actionNames[i];
        }
        return null;
    }
    public String getAction(String actionName) {
        for (int i = 0; i < actions.length && i < actionNames.length; i++) {
            if (actionName != null && actionName.equals(actionNames[i])) return actions[i];
        }
        return null;
    }
}
