// SPDX-License-Identifier: MPL-2.0
#ifndef KILOX_H
#define KILOX_H
#if defined(_WIN32)
# define KILOX_CALL __cdecl
# if defined(KILOX_STATIC)
#  define KILOX_API
# elif defined(KILOX_BUILD)
#  define KILOX_API __declspec(dllexport)
# else
#  define KILOX_API __declspec(dllimport)
# endif
#else
# define KILOX_CALL
# define KILOX_API
#endif
#ifdef __cplusplus
extern "C" {
#endif

#define KILOX_ABI_VERSION 0x00010000u
#define KILOX_OK 0u
#define KILOX_BAD_ARGUMENT 1u
#define KILOX_ABI_MISMATCH 2u
#define KILOX_STRUCT_TOO_SMALL 3u
#define KILOX_BUFFER_TOO_SMALL 4u
#define KILOX_UNSUPPORTED 5u
#define KILOX_NO_FRAME 6u
#define KILOX_AUDIO_IN_USE 7u
#define KILOX_INVALID_INPUT 16u
#define KILOX_INVALID_STATE 17u
#define KILOX_STARTUP_PENDING 18u
#define KILOX_GUEST_FAULT 19u
#define KILOX_HOST 20u
#define KILOX_LIMIT 21u
#define KILOX_STORAGE 22u
#define KILOX_SNAPSHOT 23u
#define KILOX_AUDIO 24u
#define KILOX_POISONED 254u
#define KILOX_INTERNAL 255u
#define KILOX_CONFIG_EPOCH 1u
#define KILOX_CONFIG_BUILTIN_BANK 2u
#define KILOX_FEATURE_AAC 1u
#define KILOX_FEATURE_BUNDLED_BANK 2u
#define KILOX_FEATURE_BANK_SELECTED 4u
#define KILOX_STATE_BOOTING 1u
#define KILOX_STATE_ACTIVE 2u
#define KILOX_STATE_PAUSED 3u
#define KILOX_STATE_DESTROYED 4u
#define KILOX_RUN_COMPLETE 1u
#define KILOX_RUN_QUIESCENT 2u
#define KILOX_RUN_BUDGET_EXHAUSTED 3u
#define KILOX_RUN_PAUSED 4u
#define KILOX_STEP_BOOTING 1u
#define KILOX_STEP_FINISHED 2u
#define KILOX_STEP_ACTIVE_AUDIO 4u
#define KILOX_CONTROL_PAUSE 1u
#define KILOX_CONTROL_RESUME 2u
#define KILOX_CONTROL_MIDLET_PAUSE 3u
#define KILOX_CONTROL_MIDLET_START 4u
#define KILOX_CONTROL_DESTROY 5u
#define KILOX_CONTROL_FORCE_DESTROY 6u
#define KILOX_CONTROL_INVALIDATE 7u
#define KILOX_KEY_PRESS 1u
#define KILOX_KEY_RELEASE 2u
#define KILOX_KEY_REPEAT 3u
#define KILOX_POINTER_PRESS 1u
#define KILOX_POINTER_DRAG 2u
#define KILOX_POINTER_RELEASE 3u
#define KILOX_WARNING_RESTORE_AUDIO 1u

#include <stdint.h>
#include <stddef.h>

typedef uint32_t KiloxStatus;
typedef struct KiloxEngine KiloxEngine;
typedef struct KiloxAudioPuller KiloxAudioPuller;
typedef struct KiloxBlob KiloxBlob;

typedef struct {
    uint32_t struct_size, code, message_len;
    char message[256];
} KiloxError;

typedef struct {
    uint32_t struct_size, width, height, midlet_number;
    uint32_t audio_rate_hz, flags;
    int64_t initial_epoch_ms;
    const uint8_t *locale;
    size_t locale_len;
} KiloxConfig;

typedef struct {
    uint32_t struct_size, state, execution, flags;
    uint32_t width, height;
    uint64_t generation;
} KiloxStep;

typedef struct {
    uint32_t struct_size, width, height, stride_pixels;
    uint64_t generation;
    const uint32_t *pixels;
    size_t pixel_count;
} KiloxFrame;

/* Zero all structs and set struct_size = sizeof(object), including outputs.
 * Use natural alignment. All ranges must be live, disjoint and correctly sized.
 * Lengths are bytes unless named otherwise. Optional inputs use NULL with zero.
 * Error pointers are optional. Messages are UTF-8, terminated, length excludes NUL.
 * Use one owner thread per engine. No reentry. Only audio_pull may run concurrently
 * on a separate consumer. Initialize handle slots to NULL. Never copy or free
 * handles. Destroy via the same library before unloading it.
 * Prepare only, then optionally import RMS before advancing. MIDlet is 1-based.
 * Inputs borrowed for this call only. Locale is UTF-8 without embedded NUL.
 * Example: KiloxConfig c = {0}; c.struct_size = sizeof(c);
 * c.width = 240; c.height = 320; c.midlet_number = 1;
 */
KILOX_API uint32_t KILOX_CALL kilox_abi_version(void);
KILOX_API KiloxStatus KILOX_CALL kilox_engine_create(uint32_t required_abi, const KiloxConfig *config,
    const uint8_t *jar, size_t jar_len, const uint8_t *jad, size_t jad_len,
    KiloxEngine **out_engine, KiloxError *out_error);
/* Provide 32 writable digest bytes. Rate is the actual stereo sample rate in Hz. */
KILOX_API KiloxStatus KILOX_CALL kilox_engine_info(KiloxEngine *, uint32_t *out_rate_hz,
    uint32_t *out_features, uint8_t *digest, size_t digest_capacity);
/* Advance once per host tick. Check STEP_BOOTING and STEP_FINISHED separately.
 * CONTROL_PAUSE freezes execution independently of MIDlet state.
 * Do not retry failed ticks blindly. Input uses logical coordinates and MIDP
 * key codes. Only pointer id 0 is supported. Frame pixels are read-only packed
 * 0xAARRGGBB words borrowed until the next engine call. Compare generation
 * for inequality, never cache the pointer. Copy before asynchronous use. */
KILOX_API KiloxStatus KILOX_CALL kilox_engine_advance(KiloxEngine *, uint64_t dt_ns, KiloxStep *, KiloxError *);
KILOX_API KiloxStatus KILOX_CALL kilox_engine_control(KiloxEngine *, uint32_t action, KiloxError *);
KILOX_API KiloxStatus KILOX_CALL kilox_engine_key(KiloxEngine *, int32_t code, uint32_t action);
KILOX_API KiloxStatus KILOX_CALL kilox_engine_pointer(KiloxEngine *, int32_t id, int32_t x, int32_t y,
    uint32_t action);
KILOX_API KiloxStatus KILOX_CALL kilox_engine_frame(KiloxEngine *, KiloxFrame *);
/* One exclusive consumer. Supply initialized writable interleaved stereo i16,
 * two samples per frame. OK fills every frame, including silence on contention.
 * NULL with zero frames is valid. On failure silence the device. Stop and join
 * callbacks before destroying the puller, then destroy the engine. */
KILOX_API KiloxStatus KILOX_CALL kilox_engine_take_audio(KiloxEngine *, KiloxAudioPuller **out_audio);
KILOX_API KiloxStatus KILOX_CALL kilox_audio_pull(KiloxAudioPuller *, int16_t *pcm, size_t capacity_frames);
KILOX_API KiloxStatus KILOX_CALL kilox_audio_destroy(KiloxAudioPuller **);
/* Blob views survive engine teardown until blob_destroy. Single owner, no
 * concurrent destruction. Persist bytes only. Load warnings accompany success
 * after commit. Flush device queues and reacquire pixels after restore. */
KILOX_API KiloxStatus KILOX_CALL kilox_engine_save_state(KiloxEngine *, KiloxBlob **, KiloxError *);
KILOX_API KiloxStatus KILOX_CALL kilox_engine_export_rms(KiloxEngine *, KiloxBlob **, KiloxError *);
KILOX_API KiloxStatus KILOX_CALL kilox_blob_view(const KiloxBlob *, const uint8_t **data, size_t *len);
KILOX_API KiloxStatus KILOX_CALL kilox_blob_destroy(KiloxBlob **);
KILOX_API KiloxStatus KILOX_CALL kilox_engine_load_state(KiloxEngine *, const uint8_t *, size_t len,
    uint32_t *out_warnings, KiloxError *);
KILOX_API KiloxStatus KILOX_CALL kilox_engine_import_rms(KiloxEngine *, const uint8_t *, size_t len,
    KiloxError *);
KILOX_API KiloxStatus KILOX_CALL kilox_engine_destroy(KiloxEngine **);
#ifdef __cplusplus
}
#endif
#endif
