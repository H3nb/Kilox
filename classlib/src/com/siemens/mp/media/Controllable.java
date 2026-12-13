// SPDX-License-Identifier: GPL-3.0-only
package com.siemens.mp.media;

public interface Controllable {
    Control getControl(String controlType);
    Control[] getControls();
}
