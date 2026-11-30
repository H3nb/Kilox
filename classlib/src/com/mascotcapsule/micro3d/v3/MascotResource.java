// SPDX-License-Identifier: GPL-3.0-only
package com.mascotcapsule.micro3d.v3;

import java.io.IOException;
import java.io.InputStream;

final class MascotResource {
    static byte[] read(String name) throws IOException {
        String path = name.startsWith("/") ? name : new StringBuffer().append('/').append(name).toString();
        InputStream stream = MascotResource.class.getResourceAsStream(path);
        if (stream == null) throw new IOException("Micro3D resource not found");
        try {
            byte[] buffer = new byte[1024];
            int size = 0;
            for (;;) {
                if (size == buffer.length) {
                    byte[] larger = new byte[buffer.length * 2];
                    System.arraycopy(buffer, 0, larger, 0, size);
                    buffer = larger;
                }
                int count = stream.read(buffer, size, buffer.length - size);
                if (count < 0) break;
                size += count;
            }
            byte[] result = new byte[size];
            System.arraycopy(buffer, 0, result, 0, size);
            return result;
        } finally {
            stream.close();
        }
    }
}
