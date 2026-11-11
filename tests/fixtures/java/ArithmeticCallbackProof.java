// SPDX-License-Identifier: GPL-3.0-only
public final class ArithmeticCallbackProof {
    private int tickCount;
    private int quotient;
    private int arithmeticFaults;
    private int unexpectedFaults;
    private ArithmeticException savedFault;

    public ArithmeticCallbackProof() {
    }

    public void tick(int divisor) {
        tickCount = tickCount + 1;
        try {
            quotient = 84 / divisor;
        } catch (ArithmeticException fault) {
            arithmeticFaults = arithmeticFaults + 1;
            savedFault = fault;
        } catch (RuntimeException fault) {
            unexpectedFaults = unexpectedFaults + 1;
        } catch (Exception fault) {
            unexpectedFaults = unexpectedFaults + 1;
        }
    }
}
