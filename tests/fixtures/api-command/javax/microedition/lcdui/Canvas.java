// SPDX-License-Identifier: GPL-3.0-only
// Original compile-only MIDP API declaration; excluded from the fixture JAR.
package javax.microedition.lcdui;

public abstract class Canvas extends Displayable {
    protected Canvas() {
    }

    protected abstract void paint(Graphics graphics);
}
