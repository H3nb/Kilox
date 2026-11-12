// SPDX-License-Identifier: GPL-3.0-only
public class ConstructorFailure extends RuntimeException {
    private int marker;

    public ConstructorFailure() {
        this(73);
    }

    public ConstructorFailure(int marker) {
        super();
        this.marker = marker;
    }

    public int marker() {
        return marker;
    }
}
