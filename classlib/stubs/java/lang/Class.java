// SPDX-License-Identifier: MPL-2.0
package java.lang;

import java.io.InputStream;

/** Compile-time stub matching Kilox VM's built-in java.lang.Class. */
public final class Class {
    private Class() {}
    public String getName() { return ""; }
    public InputStream getResourceAsStream(String name) { return null; }
}
