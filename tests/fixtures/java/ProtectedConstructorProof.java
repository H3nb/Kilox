// SPDX-License-Identifier: GPL-3.0-only
public final class ProtectedConstructorProof extends ProtectedConstructorBase {
    private int childValue;

    public ProtectedConstructorProof() {
        super();
        childValue = value() + 2;
    }

    protected void tick() {
        childValue += value();
    }
}
