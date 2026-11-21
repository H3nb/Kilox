// SPDX-License-Identifier: GPL-3.0-only
import java.util.EmptyStackException;
import java.util.Stack;

public final class StackProof {
    public static int answer() {
        CountingStack child = new CountingStack();
        Stack stack = child;
        if (!stack.empty()) {
            return -1;
        }
        try {
            stack.peek();
            return -2;
        } catch (EmptyStackException expected) {
            if (expected.getMessage() != null) {
                return -3;
            }
        }

        Object first = new String(new char[] {'a'});
        Object last = new String(new char[] {'a'});
        if (stack.push(first) != first || stack.push(null) != null
                || stack.push(last) != last || child.pushes() != 3
                || stack.peek() != last || stack.size() != 3) {
            return -4;
        }
        if (stack.search("a") != 1 || stack.search(null) != 2 || stack.search("b") != -1) {
            return -5;
        }
        if (stack.pop() != last || stack.pop() != null || stack.pop() != first
                || !stack.empty()) {
            return -6;
        }
        try {
            stack.pop();
            return -7;
        } catch (EmptyStackException expected) {
            EmptyStackException explicit = new EmptyStackException();
            return explicit.getMessage() == null ? 42 : -8;
        }
    }

    public static int idle() {
        return 17;
    }
}

class CountingStack extends Stack {
    private int additions;

    public void addElement(Object value) {
        ++additions;
        super.addElement(value);
    }

    int pushes() {
        return additions;
    }
}
