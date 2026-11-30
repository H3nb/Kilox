// SPDX-License-Identifier: GPL-3.0-only
package javax.microedition.content;

/** Clean-room JSR-211 ContentHandlerServer interface. */
public interface ContentHandlerServer {
    boolean finish(Invocation invocation, int status);
    String getAccessAllowed(int index);
    Invocation getRequest(boolean wait);
    void setListener(RequestListener listener);
}
