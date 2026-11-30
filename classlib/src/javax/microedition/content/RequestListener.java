// SPDX-License-Identifier: GPL-3.0-only
package javax.microedition.content;

/** Clean-room JSR-211 RequestListener interface. */
public interface RequestListener {
    void invocationRequestNotify(ContentHandlerServer handler);
}
