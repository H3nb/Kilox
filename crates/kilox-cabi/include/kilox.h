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

#define KILOX_ABI_VERSION 0x00010001u
#define KILOX_ABI_V1_0 0x00010000u
/* Select exactly one profile in flags bits 8..10 with ABI >= 1.1. */
#define KILOX_PROFILE_GENERIC 0u
#define KILOX_PROFILE_K800I 0x100u
#define KILOX_PROFILE_NOKIA_S40 0x200u
#define KILOX_PROFILE_NOKIA_TOUCH 0x300u
#define KILOX_PROFILE_SIEMENS 0x400u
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
/* Since 1.1. Inspect without boot. Views borrow the package until destroy.
 * Strings are UTF-8 byte spans, not terminated. NULL denotes an absent field.
 * Entries are 1-based. icon returns OK and a NULL slot when absent. Limit the
 * encoded bytes and separately bound decoded dimensions. Use the original JAR. */
typedef struct KiloxPackage KiloxPackage;
typedef struct {
    uint32_t struct_size, count;
    const uint8_t *name; size_t name_len;
    const uint8_t *vendor; size_t vendor_len;
    const uint8_t *version; size_t version_len;
    const uint8_t *digest; /* 32 bytes */
} KiloxPackageInfo;
typedef struct {
    uint32_t struct_size, number;
    const uint8_t *name; size_t name_len;
    const uint8_t *class_name; size_t class_name_len;
    const uint8_t *icon; size_t icon_len;
} KiloxEntry;
KILOX_API KiloxStatus KILOX_CALL kilox_package_inspect(const uint8_t *jar, size_t jar_len,
    const uint8_t *jad, size_t jad_len, KiloxPackage **, KiloxPackageInfo *, KiloxError *);
KILOX_API KiloxStatus KILOX_CALL kilox_package_entry(KiloxPackage *, uint32_t number, KiloxEntry *);
KILOX_API KiloxStatus KILOX_CALL kilox_package_icon(KiloxPackage *, const uint8_t *jar, size_t jar_len,
    uint32_t number, size_t max_bytes, KiloxBlob **, KiloxError *);
KILOX_API KiloxStatus KILOX_CALL kilox_package_destroy(KiloxPackage **);
/* On owner thread before boot or during play. NULL with zero removes the bank.
 * Parsing failure preserves the current bank and the device lease. */
KILOX_API KiloxStatus KILOX_CALL kilox_engine_set_sound_bank(KiloxEngine *, const uint8_t *sf2,
    size_t len, KiloxError *);
/* 1.1 UI. Views borrow the snapshot until destroy. Slots start at zero.
 * Retain the snapshot for activation or opening an editor. INVALID_STATE on stale
 * screen, engine or field. Drop all outstanding prompts and views on restore. */
typedef struct KiloxUi KiloxUi;
#define KILOX_UI_NONE 0u
#define KILOX_UI_CANVAS 1u
#define KILOX_UI_FORM 2u
#define KILOX_UI_LIST 3u
#define KILOX_UI_ALERT 4u
#define KILOX_UI_TEXT_BOX 5u
#define KILOX_UI_OTHER 6u
typedef struct {
    uint32_t struct_size, kind;
    size_t commands, fields;
    const uint8_t *title; size_t title_len;
} KiloxScreen;
typedef struct {
    uint32_t struct_size;
    int32_t command_type, priority;
    const uint8_t *label; size_t label_len;
    const uint8_t *long_label; size_t long_label_len;
} KiloxCommand;
typedef struct {
    uint32_t struct_size;
    int32_t constraints;
    size_t max_utf16_units;
    const uint8_t *label; size_t label_len;
    const uint8_t *initial; size_t initial_len;
} KiloxField;
KILOX_API KiloxStatus KILOX_CALL kilox_engine_ui(KiloxEngine *, KiloxUi **, KiloxScreen *);
KILOX_API KiloxStatus KILOX_CALL kilox_ui_command(KiloxUi *, size_t slot, KiloxCommand *);
KILOX_API KiloxStatus KILOX_CALL kilox_ui_field(KiloxUi *, size_t slot, KiloxField *);
KILOX_API KiloxStatus KILOX_CALL kilox_ui_destroy(KiloxUi **);
KILOX_API KiloxStatus KILOX_CALL kilox_engine_activate(KiloxEngine *, KiloxUi *, size_t slot, KiloxError *);
KILOX_API KiloxStatus KILOX_CALL kilox_engine_open_text(KiloxEngine *, KiloxUi *, size_t slot, uint64_t *request_id);
/* NULL + 0 cancels, non-NULL + 0 submits an empty string. Never log private
 * values. No prefill for PASSWORD or SENSITIVE. Drain close before reopening. */
KILOX_API KiloxStatus KILOX_CALL kilox_engine_submit_text(KiloxEngine *, uint64_t request_id,
    const uint8_t *utf8, size_t len, KiloxError *);
/* 1.1 optional services in KiloxConfig.flags. Only enable supported sinks.
 * Choose at most one HTTPS disposition. These are requests for host permission,
 * never permission to launch a URL. Validate UTF-16, destination and consent.
 * Pass a NULL slot on first drain. Reuse the resulting batch. All views expire
 * on next drain or batch destroy. Keep a deferred ticket's batch until response
 * (use a second slot for later drains). Respond only to AFTER_EXIT events. */
#define KILOX_CONFIG_FEEDBACK 4u
#define KILOX_CONFIG_CLIPBOARD 8u
#define KILOX_CONFIG_HTTPS_CONCURRENT 16u
#define KILOX_CONFIG_HTTPS_AFTER_EXIT 32u
#define KILOX_EVENT_TEXT_OPEN 1u
#define KILOX_EVENT_TEXT_CLOSE 2u
#define KILOX_EVENT_LIGHTS 3u
#define KILOX_EVENT_FLASH 4u
#define KILOX_EVENT_VIBRATE 5u
#define KILOX_EVENT_STOP 6u
#define KILOX_EVENT_CLIPBOARD 7u
#define KILOX_EVENT_CONCURRENT 8u
#define KILOX_EVENT_AFTER_EXIT 9u
#define KILOX_EVENT_CANCEL_REQUESTS 10u
#define KILOX_EVENT_RESTORED 11u
#define KILOX_EVENT_OVERFLOW 12u
typedef struct KiloxEvents KiloxEvents;
typedef struct {
    uint32_t struct_size, kind, light, level, frequency;
    uint64_t duration_ms, request_id;
    size_t field_slot, dropped;
    const uint8_t *clipboard; size_t clipboard_len;
    const uint16_t *url; size_t url_units;
} KiloxEvent;
KILOX_API KiloxStatus KILOX_CALL kilox_engine_drain_events(KiloxEngine *, KiloxEvents **, size_t *count);
KILOX_API KiloxStatus KILOX_CALL kilox_events_get(KiloxEvents *, size_t index, KiloxEvent *);
KILOX_API KiloxStatus KILOX_CALL kilox_engine_respond(KiloxEngine *, KiloxEvents *, size_t index, uint32_t accepted);
KILOX_API KiloxStatus KILOX_CALL kilox_events_destroy(KiloxEvents **);
/* Provide 32 writable digest bytes. Rate is the actual stereo sample rate in Hz. */
KILOX_API KiloxStatus KILOX_CALL kilox_engine_info(KiloxEngine *, uint32_t *out_rate_hz,
    uint32_t *out_features, uint8_t *digest, size_t digest_capacity);
/* Advance once per host tick. Check STEP_BOOTING and STEP_FINISHED separately.
 * CONTROL_PAUSE freezes execution independently of MIDlet state.
 * Do not retry failed ticks blindly. Input uses logical coordinates and MIDP
 * key codes. Nokia Touch accepts nonnegative IDs, other profiles require 0. Frame pixels are read-only packed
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
