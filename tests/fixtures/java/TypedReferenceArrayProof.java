// SPDX-License-Identifier: GPL-3.0-only
// Original fixture for one-dimensional typed reference-array execution.
public final class TypedReferenceArrayProof {
    public static String[] staticStrings;
    public String[] instanceStrings;
    public TypedReferenceArrayProof[] peerValues;

    public TypedReferenceArrayProof() {
    }

    public static String[] echoStrings(String[] values) {
        return values;
    }

    public static TypedReferenceArrayProof[] echoPeers(TypedReferenceArrayProof[] values) {
        return values;
    }

    public static int checkpoint(Object[] widened, String[] strings,
            TypedReferenceArrayProof[] peers, int index) {
        return index;
    }

    public static int answer() {
        staticStrings = new String[3];
        staticStrings[0] = "first";
        staticStrings[1] = "middle";
        staticStrings[2] = "last";

        TypedReferenceArrayProof receiver = new TypedReferenceArrayProof();
        receiver.instanceStrings = echoStrings(staticStrings);
        Object[] widened = receiver.instanceStrings;
        String[] strings = echoStrings((String[]) widened);

        receiver.peerValues = new TypedReferenceArrayProof[2];
        receiver.peerValues[0] = receiver;
        receiver.peerValues[1] = null;
        TypedReferenceArrayProof[] peers = echoPeers(receiver.peerValues);

        int seam = checkpoint(widened, strings, peers, 1);
        int result = 0;
        String first = strings[0];
        String originalTail = strings[2];
        widened[1] = "changed";
        if (seam == 1 && staticStrings == receiver.instanceStrings
                && strings == staticStrings && strings[1] == widened[1]
                && first == staticStrings[0] && originalTail == staticStrings[2]) {
            result += 6;
        }

        Object stringObject = widened;
        Object peerObject = peers;
        boolean isStringArray = stringObject instanceof String[];
        boolean isPeerArray = peerObject instanceof TypedReferenceArrayProof[];
        boolean isNotPeerArray = stringObject instanceof TypedReferenceArrayProof[];
        String[] castStrings = (String[]) stringObject;
        TypedReferenceArrayProof[] castPeers = (TypedReferenceArrayProof[]) peerObject;
        boolean incompatibleCast = false;
        try {
            TypedReferenceArrayProof[] invalid = (TypedReferenceArrayProof[]) stringObject;
            if (invalid == null) return -2;
        } catch (ClassCastException expected) {
            incompatibleCast = true;
        }
        if (isStringArray && isPeerArray && !isNotPeerArray
                && castStrings == strings && castPeers == peers
                && castPeers[0] == receiver && incompatibleCast) {
            result += 8;
        }

        boolean rejectedStore = false;
        try {
            widened[2] = receiver;
        } catch (ArrayStoreException expected) {
            rejectedStore = true;
        }
        if (rejectedStore && strings[2] == originalTail) {
            result += 12;
        }

        Object[] copySource = new Object[3];
        copySource[0] = first;
        copySource[1] = receiver;
        copySource[2] = originalTail;
        String[] copyTarget = new String[3];
        String keptSecond = strings[1];
        String keptThird = strings[0];
        copyTarget[0] = strings[2];
        copyTarget[1] = keptSecond;
        copyTarget[2] = keptThird;
        boolean partialCopy = false;
        try {
            System.arraycopy(copySource, 0, copyTarget, 0, 3);
        } catch (ArrayStoreException expected) {
            partialCopy = true;
        }
        if (partialCopy && copyTarget[0] == copySource[0]
                && copyTarget[1] == keptSecond && copyTarget[2] == keptThird) {
            result += 16;
        }
        return result;
    }
}
