// SPDX-License-Identifier: MIT
/* SDK5D. Compile this same translation unit as C11 and C++17. */
#include "kilox.h"
#include <stdio.h>
#include <stdlib.h>
#include <string.h>

#define REQUIRE(x) do { if (!(x)) { fprintf(stderr, "%d: %s\n", __LINE__, #x); exit(1); } } while (0)
#define OK(x) REQUIRE((x) == KILOX_OK)
#define INIT(v) do { memset(&(v), 0, sizeof(v)); (v).struct_size = sizeof(v); } while (0)

static FILE *trace;

static uint8_t *read_jar(const char *path, size_t *length) {
    FILE *file = fopen(path, "rb");
    REQUIRE(file && !fseek(file, 0, SEEK_END));
    long size = ftell(file);
    REQUIRE(size > 0);
    rewind(file);
    *length = (size_t)size;
    uint8_t *data = (uint8_t *)malloc(*length);
    REQUIRE(data && fread(data, 1, *length, file) == *length && !fclose(file));
    return data;
}

static void inspect(const char *path, int full) {
    size_t length;
    uint8_t *data = read_jar(path, &length);
    KiloxPackage *pkg = NULL;
    KiloxPackageInfo info;
    INIT(info);
    KiloxStatus status = kilox_package_inspect(data, length, NULL, 0, &pkg, &info, NULL);
    free(data);
    if (status == KILOX_OK) {
        REQUIRE(pkg && info.count == 1 && info.name && info.digest);
        REQUIRE(fwrite(info.name, 1, info.name_len, trace) == info.name_len);
        if (full) {
            KiloxEntry entry;
            INIT(entry);
            OK(kilox_package_entry(pkg, 1, &entry));
            fprintf(trace, " %u ", (unsigned)entry.number);
            REQUIRE(entry.class_name && fwrite(entry.class_name, 1, entry.class_name_len, trace) == entry.class_name_len);
            fputc(' ', trace);
            for (int i = 0; i < 32; ++i) fprintf(trace, "%02x", (unsigned)info.digest[i]);
        }
        OK(kilox_package_destroy(&pkg));
    } else {
        REQUIRE(!pkg && (status == KILOX_INVALID_INPUT || status == KILOX_LIMIT));
        fputs(status == KILOX_LIMIT ? "Limit" : "InvalidInput", trace);
    }
    fputc('\n', trace);
}

static void frame(KiloxEngine *engine) {
    KiloxFrame f;
    INIT(f);
    OK(kilox_engine_frame(engine, &f));
    REQUIRE(f.width == 16 && f.height == 24 && f.stride_pixels == 16 && f.pixel_count == 384);
    for (size_t i = 1; i < f.pixel_count; ++i) REQUIRE(f.pixels[i] == f.pixels[0]);
    fprintf(trace, "%08x\n", (unsigned)f.pixels[0]);
}

static void keys(KiloxEngine *engine, int32_t first, int32_t second) {
    OK(kilox_engine_key(engine, first, KILOX_KEY_PRESS));
    OK(kilox_engine_key(engine, first, KILOX_KEY_RELEASE));
    OK(kilox_engine_key(engine, second, KILOX_KEY_PRESS));
    OK(kilox_engine_key(engine, second, KILOX_KEY_RELEASE));
    KiloxStep step;
    INIT(step);
    OK(kilox_engine_advance(engine, 16666667, &step, NULL));
    frame(engine);
}

static void exercise(KiloxEngine *engine) {
    uint32_t rate, features;
    uint8_t digest[32];
    OK(kilox_engine_info(engine, &rate, &features, digest, sizeof digest));
    REQUIRE(features == EXPECTED_FEATURES);
    fputs(features ? "standard\npending\n" : "minimal\npending\n", trace);
    frame(engine);
    KiloxAudioPuller *audio = NULL;
    OK(kilox_engine_take_audio(engine, &audio));
    int16_t samples[2048] = {0};
    OK(kilox_audio_pull(audio, samples, 1024));
    int audible = 0;
    for (int i = 0; i < 2048; ++i) audible |= samples[i] != 0;
    REQUIRE(audible);
    OK(kilox_audio_destroy(&audio));
    fputs("pcm\n", trace);
    KiloxBlob *state = NULL;
    const uint8_t *bytes = NULL;
    size_t length;
    OK(kilox_engine_save_state(engine, &state, NULL));
    OK(kilox_blob_view(state, &bytes, &length));
    REQUIRE(length > 1);
    keys(engine, 49, 50);
    OK(kilox_engine_pointer(engine, 0, 3, 5, KILOX_POINTER_PRESS));
    OK(kilox_engine_pointer(engine, 0, 9, 7, KILOX_POINTER_RELEASE));
    KiloxStep step;
    INIT(step);
    OK(kilox_engine_advance(engine, 16666667, &step, NULL));
    frame(engine);
    uint32_t warnings = 99;
    REQUIRE(kilox_engine_load_state(engine, bytes, length-1, &warnings, NULL) == KILOX_SNAPSHOT);
    fputs("Snapshot\n", trace);
    frame(engine);
    OK(kilox_engine_load_state(engine, bytes, length, &warnings, NULL));
    REQUIRE(!warnings);
    OK(kilox_blob_destroy(&state));
    frame(engine);
    keys(engine, 50, 49);
    if (getenv("KILOX_EXCHANGE")) {
        FILE *out = fopen("native.bin", "wb");
        OK(kilox_engine_save_state(engine, &state, NULL));
        OK(kilox_blob_view(state, &bytes, &length));
        REQUIRE(out && fwrite(bytes, 1, length, out) == length && !fclose(out));
        OK(kilox_blob_destroy(&state));
        uint8_t *incoming = read_jar("rust.bin", &length);
        OK(kilox_engine_load_state(engine, incoming, length, &warnings, NULL));
        free(incoming);
        KiloxFrame f;
        INIT(f);
        OK(kilox_engine_frame(engine, &f));
        REQUIRE(!warnings && f.pixel_count == 384 && f.pixels[0] == 0xffa11234u);
    }
}

int main(void) {
    trace = fopen("trace.txt", "wb");
    REQUIRE(trace);
    inspect("guest.jar", 1);
    inspect("broken.jar", 0);
    inspect("boundary.jar", 0);
    inspect("overflow.jar", 0);
    size_t n;
    uint8_t *data = read_jar("guest.jar", &n);
    for (int cycle = 0; cycle < 2; ++cycle) {
        KiloxEngine *engine = NULL;
        KiloxConfig config;
        INIT(config);
        config.width = 16;
        config.height = 24;
        config.midlet_number = 1;
        OK(kilox_engine_create(KILOX_ABI_VERSION, &config, data, n, NULL, 0, &engine, NULL));
        KiloxStep step;
        INIT(step);
        OK(kilox_engine_advance(engine, 0, &step, NULL));
        REQUIRE((step.flags & KILOX_STEP_BOOTING) && step.execution == KILOX_RUN_BUDGET_EXHAUSTED);
        for (int i = 0; i < 16 && (step.flags & KILOX_STEP_BOOTING); ++i)
            OK(kilox_engine_advance(engine, 16666667, &step, NULL));
        REQUIRE(!(step.flags & KILOX_STEP_BOOTING) && step.state == KILOX_STATE_ACTIVE);
        if (!cycle) exercise(engine);
        OK(kilox_engine_control(engine, KILOX_CONTROL_FORCE_DESTROY, NULL));
        OK(kilox_engine_advance(engine, 0, &step, NULL));
        REQUIRE(step.flags & KILOX_STEP_FINISHED);
        OK(kilox_engine_destroy(&engine));
        REQUIRE(!engine);
        OK(kilox_engine_destroy(&engine));
        fputs("closed\n", trace);
    }
    free(data);
    REQUIRE(!fclose(trace));
    return 0;
}
