// SPDX-License-Identifier: GPL-3.0-only
// Original compile-only MIDP declaration. Excluded from fixture JARs.
package javax.microedition.media;
public interface Controllable {
    Control getControl(String type);
    Control[] getControls();
}
