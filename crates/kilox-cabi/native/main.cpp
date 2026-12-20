// SPDX-License-Identifier: MPL-2.0
#include "consumer.h"
#include <atomic>
#include <thread>
#include <memory>
#include <utility>

struct Close {
    void operator()(KiloxEngine *e) const { OK(kilox_engine_destroy(&e)); }
};

using Session = std::unique_ptr<KiloxEngine,Close>;

static void concurrent_device(KiloxEngine *e) {
    KiloxAudioPuller *a=nullptr;
    OK(kilox_engine_take_audio(e,&a));
    std::atomic<bool> done{false};
    std::atomic<unsigned> calls{0};
    std::thread device([&] {
        int16_t pcm[512]={};
        while (!done.load()) {
            OK(kilox_audio_pull(a,pcm,256));
            ++calls;
            std::this_thread::yield();
        }
    });
    while (!calls.load()) std::this_thread::yield();
    KiloxStep step;
    INIT(step);
    for (int i=0;i<64;++i) OK(kilox_engine_advance(e,1000000,&step,nullptr));
    done.store(true);
    device.join();
    OK(kilox_audio_destroy(&a));
}

int main() {
    {
        Session first(prepare());
        Session moved(std::move(first));
        CHECK(!first);
        exercise(moved.get());
        concurrent_device(moved.get());
    }
    Session session(prepare());
    exercise(session.get());
    auto *e=session.release();
    finish(&e);
    counter_reload();
}
