// SPDX-License-Identifier: GPL-3.0-only
public final class ProtectedConstructorPeer extends ProtectedConstructorBase {
    public ProtectedConstructorPeer() {
        super();
        new ProtectedConstructorBase();
    }
}
