// SPDX-License-Identifier: MPL-2.0
package javax.microedition.content;

/** Clean-room JSR-211 RequestListener interface. */
public interface RequestListener {
    void invocationRequestNotify(ContentHandlerServer handler);
}
