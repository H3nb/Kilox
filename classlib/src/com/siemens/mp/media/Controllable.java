// SPDX-License-Identifier: MPL-2.0
package com.siemens.mp.media;

public interface Controllable {
    Control getControl(String controlType);
    Control[] getControls();
}
