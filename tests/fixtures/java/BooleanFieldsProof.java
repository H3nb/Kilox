// SPDX-License-Identifier: GPL-3.0-only
public final class BooleanFieldsProof {
    static boolean shared;
    boolean enabled;

    public static int answer() {
        BooleanFieldsProof proof = new BooleanFieldsProof();
        if (shared || proof.enabled) {
            return -1;
        }
        shared = true;
        proof.enabled = true;
        return (shared ? 20 : 0) + (proof.enabled ? 22 : 0);
    }
}
