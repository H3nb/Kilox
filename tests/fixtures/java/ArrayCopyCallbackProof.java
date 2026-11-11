// SPDX-License-Identifier: GPL-3.0-only
public final class ArrayCopyCallbackProof {
    private int[] state;
    public ArrayCopyCallbackProof() {
        state = new int[] {1, 2, 3, 4};
    }
    public void shift() {
        System.arraycopy(state, 0, state, 1, 3);
    }
}
