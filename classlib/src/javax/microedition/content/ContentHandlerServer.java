// SPDX-License-Identifier: MPL-2.0
package javax.microedition.content;

/** Clean-room JSR-211 ContentHandlerServer interface. */
public interface ContentHandlerServer {
    boolean finish(Invocation invocation, int status);
    String getAccessAllowed(int index);
    Invocation getRequest(boolean wait);
    void setListener(RequestListener listener);
}
