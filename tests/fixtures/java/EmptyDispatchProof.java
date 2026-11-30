// SPDX-License-Identifier: GPL-3.0-only

public final class EmptyDispatchProof {
    private static EmptyVirtual virtualReceiver;
    private static EmptyInterface interfaceReceiver;
    private static NullPointerException virtualFault;
    private static NullPointerException interfaceFault;
    private static Error linkageFault;

    public static int answer() {
        int result = 40;
        try {
            result += (int) virtualCall(virtualReceiver);
        } catch (NullPointerException fault) {
            virtualFault = fault;
            result++;
        }
        try {
            result += (int) interfaceCall(interfaceReceiver);
        } catch (NullPointerException fault) {
            interfaceFault = fault;
            result++;
        }
        return finish(result);
    }

    private static long virtualCall(EmptyVirtual receiver) {
        return 11L + receiver.forward(19L);
    }

    private static long interfaceCall(EmptyInterface receiver) {
        return 13L + receiver.forward(23L);
    }

    public static int concreteInterfaceCall() {
        try {
            return (int) interfaceCall(new ConcreteInterface());
        } catch (Error fault) {
            linkageFault = fault;
            return 42;
        }
    }

    private static int finish(int result) {
        return virtualFault != null && interfaceFault != null
                && virtualFault != interfaceFault ? result : -1;
    }
}

abstract class EmptyVirtual {
    public long forward(long value) {
        return value + 1L;
    }
}

interface EmptyInterface {
    long forward(long value);
}

final class ConcreteInterface implements EmptyInterface {
    public long forward(long value) {
        return value;
    }
}
