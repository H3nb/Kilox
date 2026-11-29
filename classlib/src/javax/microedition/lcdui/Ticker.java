// SPDX-License-Identifier: GPL-3.0-only
package javax.microedition.lcdui;

/** Clean-room MIDP 2.0 Ticker implementation. */
public class Ticker {
    private String text;

    public Ticker(String str) {
        if (str == null) {
            throw new NullPointerException();
        }
        this.text = str;
    }

    public void setString(String str) {
        if (str == null) {
            throw new NullPointerException();
        }
        this.text = str;
    }

    public String getString() {
        return this.text;
    }
}
