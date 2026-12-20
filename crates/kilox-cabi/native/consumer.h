// SPDX-License-Identifier: MPL-2.0
#include "kilox.h"
#include <stdio.h>
#include <stdlib.h>
#include <string.h>

#ifdef __cplusplus
#define STATIC_ASSERT static_assert
#define ALIGN alignof
#else
#define STATIC_ASSERT _Static_assert
#define ALIGN _Alignof
#endif
#define CHECK_LAYOUT(t,s,a) STATIC_ASSERT(sizeof(t)==s && ALIGN(t)==a, #t)
#define CHECK_OFFSET(t,f,n) STATIC_ASSERT(offsetof(t,f)==n, #t "." #f)
#include "layout.h"

#define CHECK(expr) do { if (!(expr)) { \
    fprintf(stderr, "%s:%d failed %s\n", __FILE__, __LINE__, #expr); exit(1); \
} } while (0)
#define OK(expr) CHECK((expr)==KILOX_OK)
#define INIT(x) do { memset(&(x), 0, sizeof(x)); (x).struct_size=sizeof(x); } while (0)

static uint8_t *read_bytes(const char *path, size_t *len) {
    FILE *f = fopen(path, "rb");
    CHECK(f && fseek(f, 0, SEEK_END)==0);
    long n = ftell(f);
    CHECK(n > 0);
    rewind(f);
    *len = (size_t)n;
    uint8_t *p = (uint8_t *)malloc(*len);
    CHECK(p && fread(p, 1, *len, f)==*len && fclose(f)==0);
    return p;
}

static void persist(const char *path, KiloxBlob **blob) {
    const uint8_t *data = NULL;
    size_t n = 0;
    OK(kilox_blob_view(*blob, &data, &n));
    FILE *f = fopen(path, "wb");
    CHECK(f && n && fwrite(data, 1, n, f)==n && fclose(f)==0);
    OK(kilox_blob_destroy(blob));
    CHECK(!*blob);
}

static void verify_frame(KiloxEngine *e, uint32_t color) {
    KiloxFrame f;
    INIT(f);
    OK(kilox_engine_frame(e, &f));
    CHECK(f.width==16 && f.height==24 && f.stride_pixels==16 && f.pixel_count==384);
    for (size_t i=0; i<f.pixel_count; ++i) CHECK(f.pixels[i]==color);
}

static void exercise(KiloxEngine *e) {
    uint32_t rate, features;
    uint8_t digest[33];
    memset(digest, 0xab, sizeof digest);
    CHECK(kilox_engine_info(e,&rate,&features,digest,31)==KILOX_BUFFER_TOO_SMALL);
    CHECK(digest[0]==0xab);
    OK(kilox_engine_info(e,&rate,&features,digest,32));
    OK(kilox_engine_info(e,&rate,&features,digest,33));
    CHECK(digest[32]==0xab && rate==44100 && features==EXPECTED_FEATURES);
    size_t n;
    uint8_t *data=read_bytes("exchange.rms",&n);
    OK(kilox_engine_import_rms(e,data,n,NULL));
    free(data);
    KiloxStep s;
    INIT(s);
    OK(kilox_engine_advance(e,0,&s,NULL));
    CHECK((s.flags & KILOX_STEP_BOOTING) && s.execution==KILOX_RUN_QUIESCENT);
    OK(kilox_engine_advance(e,10000000,&s,NULL));
    CHECK(!(s.flags & KILOX_STEP_BOOTING) && s.state==KILOX_STATE_ACTIVE);
    OK(kilox_engine_advance(e,0,&s,NULL));
    verify_frame(e,0xff112233u);
    KiloxAudioPuller *a=NULL, *duplicate=NULL;
    OK(kilox_engine_take_audio(e,&a));
    CHECK(kilox_engine_take_audio(e,&duplicate)==KILOX_AUDIO_IN_USE && !duplicate);
    int16_t pcm[2050]={0};
    pcm[0]=pcm[2049]=77;
    OK(kilox_audio_pull(a,pcm+1,1024));
    CHECK(pcm[0]==77 && pcm[2049]==77);
    int audible=0;
    for (int i=1; i<2049; ++i) audible |= pcm[i]!=0;
    CHECK(audible);
    OK(kilox_audio_destroy(&a));
    OK(kilox_engine_key(e,49,KILOX_KEY_PRESS));
    OK(kilox_engine_advance(e,16666667,&s,NULL));
    verify_frame(e,0xff445566u);
    OK(kilox_engine_key(e,49,KILOX_KEY_RELEASE));
    OK(kilox_engine_pointer(e,0,3,5,KILOX_POINTER_PRESS));
    OK(kilox_engine_pointer(e,0,3,5,KILOX_POINTER_RELEASE));
    data=read_bytes("exchange.state",&n);
    uint32_t warnings=99;
    CHECK(kilox_engine_load_state(e,data,n-1,&warnings,NULL)==KILOX_SNAPSHOT);
    verify_frame(e,0xff445566u);
    OK(kilox_engine_load_state(e,data,n,&warnings,NULL));
    free(data);
    CHECK(!warnings);
    verify_frame(e,0xff112233u);
    KiloxFrame f;
    INIT(f);
    OK(kilox_engine_frame(e,&f));
    CHECK(f.generation!=s.generation);
}

static void finish(KiloxEngine **e) {
    KiloxBlob *state=NULL, *rms=NULL;
    OK(kilox_engine_save_state(*e,&state,NULL));
    OK(kilox_engine_export_rms(*e,&rms,NULL));
    KiloxStep s;
    INIT(s);
    OK(kilox_engine_control(*e,KILOX_CONTROL_FORCE_DESTROY,NULL));
    OK(kilox_engine_advance(*e,0,&s,NULL));
    CHECK(s.flags & KILOX_STEP_FINISHED);
    OK(kilox_engine_destroy(e));
    CHECK(!*e);
    OK(kilox_engine_destroy(e));
    persist("exchange.state",&state);
    persist("exchange.rms",&rms);
}

/* Each binary must load the record updated by the previous process. */
static void counter_reload(void) {
    KiloxConfig c;
    INIT(c);
    c.width=240; c.height=320; c.midlet_number=1;
    KiloxEngine *e=NULL;
    size_t n;
    uint8_t *jar=read_bytes("records.jar",&n);
    OK(kilox_engine_create(KILOX_ABI_VERSION,&c,jar,n,NULL,0,&e,NULL));
    free(jar);
    uint8_t *records=read_bytes("counter.rms",&n);
    OK(kilox_engine_import_rms(e,records,n,NULL));
    CHECK(kilox_engine_import_rms(e,records,n-1,NULL)!=KILOX_OK);
    KiloxStep s;
    INIT(s);
    OK(kilox_engine_advance(e,0,&s,NULL));
    CHECK(kilox_engine_import_rms(e,records,n,NULL)!=KILOX_OK);
    free(records);
    KiloxFrame f;
    INIT(f);
    OK(kilox_engine_frame(e,&f));
    CHECK(f.pixel_count==240*320 && f.pixels[20*240+130]==(0xff902000u|EXPECTED_LAUNCHES));
    OK(kilox_engine_pointer(e,0,100,120,KILOX_POINTER_PRESS));
    OK(kilox_engine_pointer(e,0,100,120,KILOX_POINTER_RELEASE));
    OK(kilox_engine_advance(e,16666667,&s,NULL));
    OK(kilox_engine_frame(e,&f));
    CHECK(f.pixels[100*240+130]==0xff43c780u);
    KiloxBlob *image=NULL;
    OK(kilox_engine_export_rms(e,&image,NULL));
    OK(kilox_engine_destroy(&e));
    persist("counter.rms",&image);
}

static void preview_ui(int editor) {
    size_t n;
    uint8_t *jar=read_bytes(editor?"lcdui-widgets-48_0.jar":"lcdui-form-command-48_0.jar",&n);
    KiloxConfig c;
    INIT(c);
    c.width=120; c.height=120; c.midlet_number=1; c.flags=KILOX_PROFILE_NOKIA_TOUCH;
    KiloxEngine *e=NULL;
    CHECK(kilox_engine_create(KILOX_ABI_V1_0,&c,jar,n,NULL,0,&e,NULL)==KILOX_BAD_ARGUMENT);
    OK(kilox_engine_create(KILOX_ABI_VERSION,&c,jar,n,NULL,0,&e,NULL));
    free(jar);
    KiloxStep s;
    INIT(s);
    OK(kilox_engine_advance(e,0,&s,NULL));
    KiloxUi *ui=NULL;
    KiloxScreen screen;
    INIT(screen);
    screen.struct_size--;
    CHECK(kilox_engine_ui(e,&ui,&screen)==KILOX_STRUCT_TOO_SMALL && !ui);
    screen.struct_size++;
    OK(kilox_engine_ui(e,&ui,&screen));
    if (editor) {
        KiloxField field;
        INIT(field);
        OK(kilox_ui_field(ui,0,&field));
        CHECK(screen.fields && field.initial_len==1 && field.initial[0]=='A');
        uint64_t id;
        OK(kilox_engine_open_text(e,ui,0,&id));
        KiloxEvents *batch=NULL;
        size_t count;
        OK(kilox_engine_drain_events(e,&batch,&count));
        KiloxEvent item;
        INIT(item);
        OK(kilox_events_get(batch,0,&item));
        CHECK(count==1 && item.kind==KILOX_EVENT_TEXT_OPEN && item.request_id==id);
        CHECK(kilox_engine_respond(e,batch,0,1)==KILOX_BAD_ARGUMENT);
        CHECK(kilox_engine_submit_text(e,id+1,NULL,0,NULL)==KILOX_INVALID_STATE);
        OK(kilox_engine_submit_text(e,id,(const uint8_t *)"New",3,NULL));
        OK(kilox_engine_drain_events(e,&batch,&count));
        OK(kilox_events_get(batch,0,&item));
        CHECK(count==1 && item.kind==KILOX_EVENT_TEXT_CLOSE && item.request_id==id);
        OK(kilox_events_destroy(&batch));
        OK(kilox_ui_destroy(&ui));
        OK(kilox_engine_ui(e,&ui,&screen));
        OK(kilox_ui_field(ui,0,&field));
        CHECK(field.initial_len==3 && !memcmp(field.initial,"New",3));
    } else {
        KiloxCommand cmd;
        INIT(cmd);
        OK(kilox_ui_command(ui,0,&cmd));
        CHECK(screen.kind==KILOX_UI_FORM && cmd.label_len==5 && !memcmp(cmd.label,"Apply",5));
        OK(kilox_engine_activate(e,ui,0,NULL));
        OK(kilox_engine_advance(e,0,&s,NULL));
        CHECK(kilox_engine_activate(e,ui,0,NULL)==KILOX_INVALID_STATE);
    }
    OK(kilox_engine_pointer(e,1,3,4,KILOX_POINTER_PRESS));
    OK(kilox_engine_pointer(e,1,3,4,KILOX_POINTER_RELEASE));
    OK(kilox_ui_destroy(&ui));
    OK(kilox_engine_destroy(&e));
}

static KiloxEngine *prepare(void) {
    preview_ui(0);
    preview_ui(1);
    CHECK(kilox_abi_version()==KILOX_ABI_VERSION);
    size_t n;
    uint8_t *jar=read_bytes("fixture.jar",&n);
    KiloxEngine *e=NULL;
    KiloxConfig c;
    INIT(c);
    c.width=16; c.height=24; c.midlet_number=1;
    struct { KiloxError err; uint32_t sentinel; } extended;
    INIT(extended.err);
    extended.err.struct_size=sizeof extended;
    extended.sentinel=123456;
    KiloxError *err=&extended.err;
    CHECK(kilox_engine_create(KILOX_ABI_VERSION+1,NULL,NULL,0,NULL,0,&e,err)==KILOX_ABI_MISMATCH);
    CHECK(kilox_engine_create(KILOX_ABI_VERSION,&c,jar,3,NULL,0,&e,err)!=KILOX_OK);
    CHECK(!e && err->code && err->message_len && !err->message[err->message_len]);
    CHECK(err->struct_size==sizeof extended && extended.sentinel==123456);
    c.struct_size--;
    CHECK(kilox_engine_create(KILOX_ABI_VERSION,&c,jar,n,NULL,0,&e,err)==KILOX_STRUCT_TOO_SMALL);
    c.struct_size++;
    CHECK(kilox_engine_create(KILOX_ABI_VERSION,&c,NULL,n,NULL,0,&e,err)==KILOX_BAD_ARGUMENT);
    CHECK(kilox_engine_create(KILOX_ABI_VERSION,&c,jar,n,NULL,1,&e,err)==KILOX_BAD_ARGUMENT);
    CHECK(kilox_engine_create(KILOX_ABI_VERSION,&c,jar,n,NULL,0,NULL,err)==KILOX_BAD_ARGUMENT);
    KiloxPackage *pkg=NULL;
    KiloxPackageInfo info;
    INIT(info);
    OK(kilox_package_inspect(jar,n,NULL,0,&pkg,&info,err));
    CHECK(info.count==2 && info.name_len==15 && !memcmp(info.name,"Embedding Tests",15));
    KiloxEntry entry;
    INIT(entry);
    OK(kilox_package_entry(pkg,2,&entry));
    CHECK(entry.number==2 && entry.class_name_len==strlen("EmbeddingBudgetFaultMidlet"));
    KiloxBlob *icon=NULL;
    OK(kilox_package_icon(pkg,jar,n,1,16,&icon,err));
    CHECK(!icon);
    OK(kilox_package_destroy(&pkg));
    OK(kilox_engine_create(KILOX_ABI_V1_0,&c,jar,n,NULL,0,&e,err));
    CHECK(kilox_engine_pointer(e,1,3,4,KILOX_POINTER_PRESS)==KILOX_UNSUPPORTED);
    CHECK(kilox_engine_pointer(e,-1,3,4,KILOX_POINTER_PRESS)==KILOX_UNSUPPORTED);
    OK(kilox_engine_destroy(&e));
    OK(kilox_engine_create(KILOX_ABI_VERSION,&c,jar,n,NULL,0,&e,err));
    size_t bank_size;
    uint8_t *sf2=read_bytes("embedding-sine.sf2",&bank_size);
    OK(kilox_engine_set_sound_bank(e,sf2,bank_size,err));
    CHECK(kilox_engine_set_sound_bank(e,sf2,2,err)==KILOX_AUDIO);
    CHECK(err->message_len>5 && !err->message[err->message_len]);
    OK(kilox_engine_set_sound_bank(e,NULL,0,err));
    free(sf2);
    OK(kilox_engine_destroy(&e));
    c.flags=0x80000000u;
    CHECK(kilox_engine_create(KILOX_ABI_VERSION,&c,jar,n,NULL,0,&e,err)==KILOX_BAD_ARGUMENT);
    c.flags=0;
    const uint8_t malformed[]={0xff};
    c.locale=malformed; c.locale_len=1;
    CHECK(kilox_engine_create(KILOX_ABI_VERSION,&c,jar,n,NULL,0,&e,err)==KILOX_INVALID_INPUT);
    CHECK(!e);
    c.locale=NULL; c.locale_len=0;
    c.flags=KILOX_CONFIG_BUILTIN_BANK;
    KiloxStatus bank=kilox_engine_create(KILOX_ABI_VERSION,&c,jar,n,NULL,0,&e,err);
#if EXPECTED_FEATURES & KILOX_FEATURE_BUNDLED_BANK
        OK(bank);
        OK(kilox_engine_destroy(&e));
#else
    CHECK(bank==KILOX_UNSUPPORTED && !e);
#endif
    c.flags=0;
    OK(kilox_engine_create(KILOX_ABI_VERSION,&c,jar,n,NULL,0,&e,err));
    CHECK(!err->code && !err->message_len);
    free(jar);
    return e;
}
