// SPDX-License-Identifier: MIT
// Test-only frontend for the fixed clean-room AndroidEmbeddingMidlet fixture.
#include "kilox.h"
#include <android_native_app_glue.h>
#include <android/asset_manager.h>
#include <android/log.h>
#include <android/native_window.h>
#include <aaudio/AAudio.h>
#include <errno.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <unistd.h>
#include <stdatomic.h>
#include <sys/stat.h>
#include <time.h>

#define LOG(...) __android_log_print(ANDROID_LOG_INFO, "KiloxProbe", __VA_ARGS__)
#define REQUIRE(expr) do { if (!(expr)) { LOG("FAIL line=%d %s", __LINE__, #expr); abort(); } } while (0)
#define OK(expr) REQUIRE((expr)==KILOX_OK)
enum { WIDTH=240, HEIGHT=320, RATE=48000 };

typedef struct {
    KiloxEngine *engine;
    KiloxAudioPuller *audio;
    AAudioStream *stream;
    int resumed, paused, dirty, presented;
    uint64_t generation, last_tick;
    atomic_int peak, failed;
    int audio_reported, stream_reported;
    int screen_width, screen_height;
    char path[1024];
} Probe;

static KiloxStep advance(Probe *p, uint64_t dt) {
    KiloxStep step={.struct_size=sizeof step};
    OK(kilox_engine_advance(p->engine,dt,&step,NULL));
    return step;
}

static void persist(Probe *p) {
    KiloxBlob *blob=NULL;
    OK(kilox_engine_export_rms(p->engine,&blob,NULL));
    const uint8_t *data=NULL;
    size_t size=0;
    OK(kilox_blob_view(blob,&data,&size));
    char temp[sizeof p->path + 5];
    snprintf(temp,sizeof temp,"%s.tmp",p->path);
    FILE *file=fopen(temp,"wb");
    REQUIRE(file && size && fwrite(data,1,size,file)==size);
    REQUIRE(fflush(file)==0 && fsync(fileno(file))==0 && fclose(file)==0);
    REQUIRE(rename(temp,p->path)==0);
    OK(kilox_blob_destroy(&blob));
    LOG("saved bytes=%zu",size);
}

static void prepare(Probe *p, ANativeActivity *activity) {
    REQUIRE((kilox_abi_version()>>16)==(KILOX_ABI_VERSION>>16) && kilox_abi_version()>=KILOX_ABI_VERSION);
    AAsset *jar=AAssetManager_open(activity->assetManager,"fixture.jar",AASSET_MODE_BUFFER);
    REQUIRE(jar);
    KiloxConfig config={.struct_size=sizeof config,.width=WIDTH,.height=HEIGHT,
        .midlet_number=1,.audio_rate_hz=RATE};
    KiloxError error={.struct_size=sizeof error};
    KiloxEngine *legacy=NULL;
    OK(kilox_engine_create(KILOX_ABI_V1_0,&config,AAsset_getBuffer(jar),
        AAsset_getLength(jar),NULL,0,&legacy,&error));
    OK(kilox_engine_destroy(&legacy));
    KiloxPackage *pkg=NULL;
    KiloxPackageInfo info={.struct_size=sizeof info};
    OK(kilox_package_inspect(AAsset_getBuffer(jar),AAsset_getLength(jar),NULL,0,&pkg,&info,&error));
    REQUIRE(info.count && info.digest);
    KiloxStatus result=kilox_engine_create(KILOX_ABI_VERSION,&config,AAsset_getBuffer(jar),
        AAsset_getLength(jar),NULL,0,&p->engine,&error);
    AAsset_close(jar);
    if (result) LOG("create error=%s",error.message);
    OK(result);
    uint8_t digest[32];
    uint32_t rate,features;
    OK(kilox_engine_info(p->engine,&rate,&features,digest,sizeof digest));
    REQUIRE(rate==RATE && features==EXPECTED_FEATURES);
    REQUIRE(!memcmp(info.digest,digest,sizeof digest));
    OK(kilox_package_destroy(&pkg));
    char hex[65];
    for (int i=0;i<32;i++) snprintf(hex+i*2,3,"%02x",digest[i]);
    REQUIRE(activity->internalDataPath);
    REQUIRE(mkdir(activity->internalDataPath,0700)==0 || errno==EEXIST);
    int n=snprintf(p->path,sizeof p->path,"%s/%s.rms",activity->internalDataPath,hex);
    REQUIRE(n>0 && n<(int)sizeof p->path);
    FILE *file=fopen(p->path,"rb");
    if (file) {
        REQUIRE(fseek(file,0,SEEK_END)==0);
        long size=ftell(file);
        REQUIRE(size>0 && size<=8388608);
        rewind(file);
        uint8_t *data=malloc(size);
        REQUIRE(data && fread(data,1,size,file)==(size_t)size && fclose(file)==0);
        OK(kilox_engine_import_rms(p->engine,data,size,NULL));
        free(data);
        LOG("imported bytes=%ld",size);
    } else REQUIRE(errno==ENOENT);
    KiloxStep step=advance(p,0);
    REQUIRE(!(step.flags & KILOX_STEP_BOOTING) && step.state==KILOX_STATE_ACTIVE);
    KiloxUi *view=NULL;
    KiloxScreen screen={.struct_size=sizeof screen};
    OK(kilox_engine_ui(p->engine,&view,&screen));
    REQUIRE(screen.kind==KILOX_UI_CANVAS);
    OK(kilox_ui_destroy(&view));
    LOG("boot abi=%u rate=%u features=%u",kilox_abi_version(),rate,features);
}

static void present(Probe *p, ANativeWindow *window) {
    KiloxFrame f={.struct_size=sizeof f};
    OK(kilox_engine_frame(p->engine,&f));
    REQUIRE(f.width==WIDTH && f.height==HEIGHT && f.pixel_count==WIDTH*HEIGHT);
    if (p->presented && f.generation==p->generation && !p->dirty) return;
    ANativeWindow_Buffer buffer;
    REQUIRE(ANativeWindow_lock(window,&buffer,NULL)==0);
    REQUIRE(buffer.format==WINDOW_FORMAT_RGBA_8888 && buffer.width==WIDTH &&
            buffer.height==HEIGHT && buffer.stride>=WIDTH);
    for (int y=0;y<HEIGHT;y++) {
        uint32_t *dst=(uint32_t *)buffer.bits+y*buffer.stride;
        for (int x=0;x<WIDTH;x++) {
            uint32_t argb=f.pixels[y*f.stride_pixels+x];
            dst[x]=(argb&0xff00ff00u)|((argb&255u)<<16)|((argb>>16)&255u);
        }
    }
    REQUIRE(ANativeWindow_unlockAndPost(window)==0);
    p->generation=f.generation;
    p->presented=1;
    p->dirty=0;
    LOG("frame launch=%u key=%08x touch=%08x resume=%08x",f.pixels[20*WIDTH+130]&255u,
        f.pixels[100*WIDTH+20],f.pixels[100*WIDTH+130],f.pixels[180*WIDTH+20]);
}

// Only the device callback uses the leased puller while the stream is open.
static aaudio_data_callback_result_t render(AAudioStream *stream, void *user,
                                            void *buffer, int32_t frames) {
    (void)stream;
    Probe *p=user;
    int16_t *pcm=buffer;
    if (frames<=0) return AAUDIO_CALLBACK_RESULT_STOP;
    size_t count=(size_t)frames*2;
    memset(pcm,0,count*sizeof *pcm);
    if (kilox_audio_pull(p->audio,pcm,frames)!=KILOX_OK) {
        atomic_store(&p->failed,1);
        return AAUDIO_CALLBACK_RESULT_STOP;
    }
    int peak=atomic_load(&p->peak);
    for (size_t i=0;i<count;i++) {
        int v=abs(pcm[i]);
        if (v>peak) peak=v;
    }
    atomic_store(&p->peak,peak);
    return AAUDIO_CALLBACK_RESULT_CONTINUE;
}

static void start_audio(Probe *p) {
    AAudioStreamBuilder *b=NULL;
    p->stream_reported=0;
    atomic_store(&p->peak,0);
    OK(kilox_engine_take_audio(p->engine,&p->audio));
    REQUIRE(AAudio_createStreamBuilder(&b)==AAUDIO_OK);
    AAudioStreamBuilder_setFormat(b,AAUDIO_FORMAT_PCM_I16);
    AAudioStreamBuilder_setChannelCount(b,2);
    AAudioStreamBuilder_setSampleRate(b,RATE);
    AAudioStreamBuilder_setDataCallback(b,render,p);
    REQUIRE(AAudioStreamBuilder_openStream(b,&p->stream)==AAUDIO_OK);
    REQUIRE(AAudioStreamBuilder_delete(b)==AAUDIO_OK);
    REQUIRE(AAudioStream_getSampleRate(p->stream)==RATE &&
            AAudioStream_getChannelCount(p->stream)==2 &&
            AAudioStream_getFormat(p->stream)==AAUDIO_FORMAT_PCM_I16);
    REQUIRE(AAudioStream_requestStart(p->stream)==AAUDIO_OK);
    LOG("audio started");
}

static void stop_audio(Probe *p) {
    if (!p->stream) return;
    REQUIRE(AAudioStream_requestStop(p->stream)==AAUDIO_OK);
    REQUIRE(AAudioStream_close(p->stream)==AAUDIO_OK);
    p->stream=NULL;
    OK(kilox_audio_destroy(&p->audio));
    LOG("audio stopped");
}

static int32_t input(struct android_app *app, AInputEvent *event) {
    Probe *p=app->userData;
    if (!p->resumed || !app->window) return 0;
    if (AInputEvent_getType(event)==AINPUT_EVENT_TYPE_KEY &&
        AKeyEvent_getKeyCode(event)==AKEYCODE_5) {
        int action=AKeyEvent_getAction(event);
        if (action!=AKEY_EVENT_ACTION_DOWN && action!=AKEY_EVENT_ACTION_UP) return 0;
        OK(kilox_engine_key(p->engine,53,action==AKEY_EVENT_ACTION_DOWN?
            KILOX_KEY_PRESS:KILOX_KEY_RELEASE));
        return 1;
    }
    if (AInputEvent_getType(event)!=AINPUT_EVENT_TYPE_MOTION) return 0;
    int action=AMotionEvent_getAction(event)&AMOTION_EVENT_ACTION_MASK;
    if (action!=AMOTION_EVENT_ACTION_DOWN && action!=AMOTION_EVENT_ACTION_UP) return 0;
    int x=(int)(AMotionEvent_getX(event,0)*WIDTH/p->screen_width);
    int y=(int)(AMotionEvent_getY(event,0)*HEIGHT/p->screen_height);
    LOG("pointer %d %d",x,y);
    OK(kilox_engine_pointer(p->engine,0,x,y,action==AMOTION_EVENT_ACTION_DOWN?
        KILOX_POINTER_PRESS:KILOX_POINTER_RELEASE));
    return 1;
}

static void command(struct android_app *app,int32_t cmd) {
    Probe *p=app->userData;
    switch(cmd) {
    case APP_CMD_INIT_WINDOW:
        p->screen_width=ANativeWindow_getWidth(app->window);
        p->screen_height=ANativeWindow_getHeight(app->window);
        REQUIRE(p->screen_width>0 && p->screen_height>0);
        REQUIRE(ANativeWindow_setBuffersGeometry(app->window,WIDTH,HEIGHT,WINDOW_FORMAT_RGBA_8888)==0);
        OK(kilox_engine_control(p->engine,KILOX_CONTROL_INVALIDATE,NULL));
        p->dirty=1;
        LOG("surface ready");
        break;
    case APP_CMD_WINDOW_REDRAW_NEEDED: p->dirty=1; break;
    case APP_CMD_TERM_WINDOW: p->presented=0; LOG("surface lost"); break;
    case APP_CMD_RESUME:
        if (p->paused) {
            OK(kilox_engine_control(p->engine,KILOX_CONTROL_RESUME,NULL));
            OK(kilox_engine_control(p->engine,KILOX_CONTROL_MIDLET_START,NULL));
            REQUIRE(advance(p,0).state==KILOX_STATE_ACTIVE);
            p->paused=0;
            LOG("resumed");
        }
        if (!p->resumed) start_audio(p);
        p->resumed=1;
        p->last_tick=0;
        break;
    case APP_CMD_PAUSE:
        if (!p->resumed) break;
        p->resumed=0;
        stop_audio(p);
        OK(kilox_engine_control(p->engine,KILOX_CONTROL_MIDLET_PAUSE,NULL));
        REQUIRE(advance(p,0).state==KILOX_STATE_PAUSED);
        OK(kilox_engine_control(p->engine,KILOX_CONTROL_PAUSE,NULL));
        REQUIRE(advance(p,0).execution==KILOX_RUN_PAUSED);
        p->paused=1;
        persist(p);
        LOG("paused");
        break;
    }
}

void android_main(struct android_app *app) {
    Probe p={0};
    app->userData=&p;
    app->onAppCmd=command;
    app->onInputEvent=input;
    prepare(&p,app->activity);
    while (!app->destroyRequested) {
        void *data=NULL;
        int active=p.resumed && app->window;
        int result=ALooper_pollOnce(active?16:-1,NULL,NULL,&data);
        REQUIRE(result!=ALOOPER_POLL_ERROR);
        struct android_poll_source *source=data;
        if (result>=0 && source) source->process(app,source);
        if (!app->destroyRequested && p.resumed && app->window) {
            struct timespec t;
            REQUIRE(clock_gettime(CLOCK_MONOTONIC,&t)==0);
            uint64_t now=(uint64_t)t.tv_sec*1000000000+t.tv_nsec;
            advance(&p,p.last_tick?now-p.last_tick:0);
            p.last_tick=now;
            REQUIRE(!atomic_load(&p.failed));
            int64_t read=AAudioStream_getFramesRead(p.stream);
            if (!p.stream_reported && read>=2048) {
                LOG("stream consuming");
                p.stream_reported=1;
            }
            if (!p.audio_reported && atomic_load(&p.peak)>0 && read>=2048) {
                LOG("audio peak=%d consumed=%lld",atomic_load(&p.peak),(long long)read);
                p.audio_reported=1;
            }
            present(&p,app->window);
        }
    }
    stop_audio(&p);
    if (p.paused) OK(kilox_engine_control(p.engine,KILOX_CONTROL_RESUME,NULL));
    OK(kilox_engine_control(p.engine,KILOX_CONTROL_FORCE_DESTROY,NULL));
    REQUIRE(advance(&p,0).flags & KILOX_STEP_FINISHED);
    persist(&p);
    OK(kilox_engine_destroy(&p.engine));
    LOG("destroyed");
}
