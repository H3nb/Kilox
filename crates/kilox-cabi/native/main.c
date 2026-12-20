// SPDX-License-Identifier: MPL-2.0
#include "consumer.h"
int main(void) {
    KiloxEngine *e=prepare();
    exercise(e);
    finish(&e);
    return 0;
}
