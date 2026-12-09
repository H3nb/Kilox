// SPDX-License-Identifier: GPL-3.0-only
package javax.microedition.content;

import java.io.IOException;
import javax.microedition.io.Connection;
import javax.microedition.io.Connector;

/** Clean-room JSR-211 Invocation container. */
public final class Invocation {
    public static final int ACTIVE = 2;
    public static final int CANCELLED = 6;
    public static final int ERROR = 7;
    public static final int HOLD = 4;
    public static final int INIT = 1;
    public static final int INITIATED = 8;
    public static final int OK = 5;
    public static final int WAITING = 3;

    private String url;
    private String type;
    private String id;
    private String action;
    private String[] args;
    private byte[] data;
    private boolean responseRequired = true;
    private int status = INIT;

    public Invocation() {}

    public Invocation(String url) {
        this.url = url;
    }

    public Invocation(String url, String type) {
        this.url = url;
        this.type = type;
    }

    public Invocation(String url, String type, String ID) {
        this.url = url;
        this.type = type;
        this.id = ID;
    }

    public Invocation(String url, String type, String ID, boolean responseRequired, String action) {
        this.url = url;
        this.type = type;
        this.id = ID;
        this.responseRequired = responseRequired;
        this.action = action;
    }

    public String getURL() { return url; }
    public void setURL(String url) { this.url = url; }
    public String getType() { return type; }
    public void setType(String type) { this.type = type; }
    public String getID() { return id; }
    public void setID(String ID) { this.id = ID; }
    public String getAction() { return action; }
    public void setAction(String action) { this.action = action; }
    public String[] getArgs() { return args != null ? args : new String[0]; }
    public void setArgs(String[] args) { this.args = args; }
    public byte[] getData() { return data != null ? data : new byte[0]; }
    public void setData(byte[] data) { this.data = data; }
    public boolean getResponseRequired() { return responseRequired; }
    public void setResponseRequired(boolean responseRequired) { this.responseRequired = responseRequired; }
    public int getStatus() { return status; }
    public Invocation getPrevious() { return null; }

    public Connection open(boolean timeouts) throws IOException, SecurityException {
        if (url == null) {
            throw new NullPointerException();
        }
        return Connector.open(url, Connector.READ, timeouts);
    }

    public String findType() throws IOException, ContentHandlerException, SecurityException {
        if (type != null) {
            return type;
        }
        throw new ContentHandlerException("Content type unknown", ContentHandlerException.TYPE_UNKNOWN);
    }

    public void setCredentials(String username, char[] password) {
    }
}
