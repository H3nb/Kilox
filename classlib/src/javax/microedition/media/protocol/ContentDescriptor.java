// SPDX-License-Identifier: MPL-2.0
package javax.microedition.media.protocol;

/** Clean-room JSR-135 ContentDescriptor. */
public class ContentDescriptor {
    private final String encoding;

    public ContentDescriptor(String contentType) {
        this.encoding = contentType;
    }

    public String getContentType() {
        return encoding;
    }
}
