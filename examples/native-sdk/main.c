// SPDX-License-Identifier: MIT
// Compile as C11 or C++17. Run from the extracted SDK root.
#include "kilox.h"
#include <stdio.h>
#include <stdlib.h>
#include <string.h>

#define CHECK(x) do { if (!(x)) { fprintf(stderr, "failed: %s\n", #x); exit(1); } } while (0)
#define INIT(x) do { memset(&(x), 0, sizeof(x)); (x).struct_size = sizeof(x); } while (0)

int main(void) {
    CHECK((kilox_abi_version() >> 16) == (KILOX_ABI_VERSION >> 16) && kilox_abi_version() >= KILOX_ABI_VERSION);
    FILE *file = fopen("tests/fixtures/android-embedding.jar", "rb");
    CHECK(file && fseek(file, 0, SEEK_END) == 0);
    long size = ftell(file);
    CHECK(size > 0);
    rewind(file);
    uint8_t *jar = (uint8_t *)malloc((size_t)size);
    CHECK(jar && fread(jar, 1, (size_t)size, file) == (size_t)size);
    CHECK(fclose(file) == 0);

    KiloxConfig config;
    INIT(config);
    config.width = 240;
    config.height = 320;
    config.midlet_number = 1;
    KiloxEngine *engine = NULL;
    CHECK(kilox_engine_create(KILOX_ABI_VERSION, &config, jar, (size_t)size,
                              NULL, 0, &engine, NULL) == KILOX_OK);
    free(jar);
    uint8_t digest[32];
    uint32_t rate, features;
    CHECK(kilox_engine_info(engine, &rate, &features, digest, sizeof digest) == KILOX_OK);
    CHECK(features == EXPECTED_FEATURES && rate == 44100);
    KiloxStep step;
    INIT(step);
    CHECK(kilox_engine_advance(engine, 0, &step, NULL) == KILOX_OK);
    CHECK(step.state == KILOX_STATE_ACTIVE && !(step.flags & KILOX_STEP_BOOTING));
    KiloxFrame frame;
    INIT(frame);
    CHECK(kilox_engine_frame(engine, &frame) == KILOX_OK);
    CHECK(frame.pixel_count == 240 * 320 && frame.pixels[20 * 240 + 20] == 0xff41baf2u);
    KiloxAudioPuller *audio = NULL;
    int16_t samples[2048] = {0};
    CHECK(kilox_engine_take_audio(engine, &audio) == KILOX_OK);
    CHECK(kilox_audio_pull(audio, samples, 1024) == KILOX_OK);
    int peak = 0;
    for (size_t i = 0; i < 2048; ++i) {
        int v = abs(samples[i]);
        if (v > peak) peak = v;
    }
    CHECK(peak > 0);
    CHECK(kilox_audio_destroy(&audio) == KILOX_OK);
    CHECK(kilox_engine_destroy(&engine) == KILOX_OK);
    printf("PASS features=%u rate=%u peak=%d\n", features, rate, peak);
    return 0;
}
