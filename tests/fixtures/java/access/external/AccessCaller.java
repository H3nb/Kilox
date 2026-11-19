// SPDX-License-Identifier: GPL-3.0-only
package access.external;

import access.internal.VisibleChild;

public final class AccessCaller {
    public static int answer() {
        return VisibleChild.value() + 2;
    }
}
