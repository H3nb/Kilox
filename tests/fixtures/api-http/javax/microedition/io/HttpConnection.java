// SPDX-License-Identifier: GPL-3.0-only
// Original compile-only MIDP 2.0 API declaration; excluded from fixture JARs.
package javax.microedition.io;

import java.io.IOException;

public interface HttpConnection extends ContentConnection {
    String GET = "GET";
    String HEAD = "HEAD";
    String POST = "POST";
    int HTTP_OK = 200;
    String getURL();
    String getProtocol();
    String getHost();
    String getFile();
    String getRef();
    String getQuery();
    int getPort();
    String getRequestMethod();
    void setRequestMethod(String method) throws IOException;
    String getRequestProperty(String key);
    void setRequestProperty(String key, String value) throws IOException;
    int getResponseCode() throws IOException;
    String getResponseMessage() throws IOException;
    String getHeaderField(String name) throws IOException;
    String getHeaderField(int index) throws IOException;
    int getHeaderFieldInt(String name, int def) throws IOException;
    long getHeaderFieldDate(String name, long def) throws IOException;
    String getHeaderFieldKey(int index) throws IOException;
    long getExpiration() throws IOException;
    long getDate() throws IOException;
    long getLastModified() throws IOException;
}
