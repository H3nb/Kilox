// SPDX-License-Identifier: GPL-3.0-only
use std::cell::RefCell;
use std::fmt;
use std::path::Path;
use std::sync::atomic::{AtomicI64, Ordering};
use std::time::{SystemTime, UNIX_EPOCH};

use jni::errors::{Error as JniError, ThrowRuntimeExAndDefault};
use jni::objects::{JByteArray, JClass, JIntArray, JObject, JShortArray, JString};
use jni::sys::{jboolean, jint, jlong, jstring};
use jni::{Env, EnvUnowned};
use kilox_ffi::{EngineConfig, EngineState, FfiError, KiloxEngine, PointerAction, RunStatus};
use kilox_host::RecordStorageError;

use crate::soundfont;
use crate::storage;

#[cfg(all(target_os = "android", feature = "wgpu"))]
use crate::gpu::AndroidGpu;

struct Session {
    token: jlong,
    engine: KiloxEngine,
    pixels: Vec<i32>,
    audio: Vec<i16>,
    renderer_info: String,
    #[cfg(all(target_os = "android", feature = "wgpu"))]
    gpu: Option<AndroidGpu>,
}

thread_local! {
    // The token is an identifier, never an address. The Java thread creating
    // the session is the only thread that can access it; exiting drops it.
    static SESSION: RefCell<Option<Session>> = const { RefCell::new(None) };
}
static NEXT_TOKEN: AtomicI64 = AtomicI64::new(1);

#[derive(Debug)]
enum BridgeError {
    Input(&'static str),
    Handle(&'static str),
    Allocation,
    Storage(RecordStorageError),
    Engine(FfiError),
    Jni(JniError),
    #[cfg(all(target_os = "android", feature = "wgpu"))]
    Gpu(String),
}

impl fmt::Display for BridgeError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Input(message) => write!(f, "Input: {message}"),
            Self::Handle(message) => write!(f, "Handle: {message}"),
            Self::Allocation => f.write_str("Allocation: native staging buffer"),
            Self::Storage(error) => write!(f, "Storage: {error}"),
            Self::Engine(error) => write!(f, "Engine: {error}"),
            Self::Jni(error) => write!(f, "JNI: {error}"),
            #[cfg(all(target_os = "android", feature = "wgpu"))]
            Self::Gpu(error) => write!(f, "GPU: {error}; reopen the MIDlet to restart"),
        }
    }
}

impl std::error::Error for BridgeError {}

impl From<JniError> for BridgeError {
    fn from(error: JniError) -> Self {
        Self::Jni(error)
    }
}

impl From<FfiError> for BridgeError {
    fn from(error: FfiError) -> Self {
        Self::Engine(error)
    }
}

fn with_env<'local, T: Default>(
    mut env: EnvUnowned<'local>,
    call: impl FnOnce(&mut Env<'local>) -> Result<T, BridgeError>,
) -> T {
    env.with_env(call).resolve::<ThrowRuntimeExAndDefault>()
}

fn with_slot<T>(
    call: impl FnOnce(&mut Option<Session>) -> Result<T, BridgeError>,
) -> Result<T, BridgeError> {
    SESSION
        .try_with(|cell| {
            let mut slot = cell
                .try_borrow_mut()
                .map_err(|_| BridgeError::Handle("reentrant native call"))?;
            call(&mut slot)
        })
        .map_err(|_| BridgeError::Handle("owner thread has already exited"))?
}

fn with_session<T>(
    token: jlong,
    call: impl FnOnce(&mut Session) -> Result<T, BridgeError>,
) -> Result<T, BridgeError> {
    with_slot(|slot| {
        let session = slot
            .as_mut()
            .filter(|session| session.token == token)
            .ok_or(BridgeError::Handle("stale handle or wrong owner thread"))?;
        call(session)
    })
}

fn install(
    slot: &mut Option<Session>,
    engine: KiloxEngine,
    renderer_info: String,
    #[cfg(all(target_os = "android", feature = "wgpu"))] gpu: Option<AndroidGpu>,
) -> Result<jlong, BridgeError> {
    let token = NEXT_TOKEN
        .try_update(Ordering::Relaxed, Ordering::Relaxed, |next| {
            next.checked_add(1)
        })
        .map_err(|_| BridgeError::Handle("native handle space exhausted"))?;
    *slot = Some(Session {
        token,
        engine,
        pixels: Vec::new(),
        audio: Vec::new(),
        renderer_info,
        #[cfg(all(target_os = "android", feature = "wgpu"))]
        gpu,
    });
    Ok(token)
}

fn close(token: jlong) -> Result<(), BridgeError> {
    with_slot(|slot| match slot {
        Some(session) if session.token == token => {
            *slot = None;
            Ok(())
        }
        _ => Err(BridgeError::Handle("stale handle or wrong owner thread")),
    })
}

fn elapsed(nanos: jlong) -> Result<u64, BridgeError> {
    u64::try_from(nanos).map_err(|_| BridgeError::Input("negative elapsed time"))
}

fn resize_staging<T: Copy>(out: &mut Vec<T>, length: usize, fill: T) -> Result<(), BridgeError> {
    out.try_reserve_exact(length.saturating_sub(out.len()))
        .map_err(|_| BridgeError::Allocation)?;
    out.resize(length, fill);
    Ok(())
}

// SAFETY: The unique JNI symbol and ABI match org.kilox.android.NativeEngine.archiveLimit.
#[allow(unsafe_code)]
#[unsafe(no_mangle)]
extern "system" fn Java_org_kilox_android_NativeEngine_archiveLimit<'local>(
    _env: EnvUnowned<'local>,
    _class: JClass<'local>,
) -> jint {
    jint::try_from(EngineConfig::default().limits.archive.archive_bytes).unwrap_or(jint::MAX)
}

// SAFETY: The unique JNI symbol and ABI match org.kilox.android.NativeEngine.soundFontLimit.
#[allow(unsafe_code)]
#[unsafe(no_mangle)]
extern "system" fn Java_org_kilox_android_NativeEngine_soundFontLimit<'local>(
    _env: EnvUnowned<'local>,
    _class: JClass<'local>,
) -> jlong {
    soundfont::MAX_BYTES as jlong
}

// SAFETY: The unique JNI symbol and ABI match org.kilox.android.NativeEngine.validateSoundFont.
#[allow(unsafe_code)]
#[unsafe(no_mangle)]
extern "system" fn Java_org_kilox_android_NativeEngine_validateSoundFont<'local>(
    env: EnvUnowned<'local>,
    _class: JClass<'local>,
    path: JString<'local>,
) {
    with_env(env, |env| {
        let path = path.try_to_string(env)?;
        soundfont::load(Path::new(&path)).map_err(FfiError::Audio)?;
        Ok(())
    });
}

// SAFETY: The unique JNI symbol and ABI match org.kilox.android.NativeEngine.create.
#[allow(unsafe_code)]
#[unsafe(no_mangle)]
extern "system" fn Java_org_kilox_android_NativeEngine_create<'local>(
    env: EnvUnowned<'local>,
    _class: JClass<'local>,
    jar: JByteArray<'local>,
    storage_path: JString<'local>,
    width: jint,
    height: jint,
    sample_rate: jint,
    surface: JObject<'local>,
    surface_width: jint,
    surface_height: jint,
    scale: jint,
    sound_font_path: JString<'local>,
) -> jlong {
    with_env(env, |env| {
        with_slot(|slot| {
            if slot.is_some() {
                return Err(BridgeError::Handle("owner thread already has an engine"));
            }
            let mut config = EngineConfig::default();
            config.key_repeat_supported = false;
            config.initial_wall_clock_millis = SystemTime::now()
                .duration_since(UNIX_EPOCH)
                .ok()
                .and_then(|duration| i64::try_from(duration.as_millis()).ok());
            if jar.len(env)? > config.limits.archive.archive_bytes {
                return Err(BridgeError::Input("JAR exceeds the engine archive budget"));
            }
            config.audio_sample_rate_hz = u32::try_from(sample_rate)
                .map_err(|_| BridgeError::Input("negative audio sample rate"))?;
            let width = u32::try_from(width).map_err(|_| BridgeError::Input("negative width"))?;
            let height =
                u32::try_from(height).map_err(|_| BridgeError::Input("negative height"))?;
            let path = storage_path.try_to_string(env)?;
            let jar = env.convert_byte_array(&jar)?;
            config.sound_bank = if !sound_font_path.is_null() {
                let path = sound_font_path.try_to_string(env)?;
                Some(soundfont::load(Path::new(&path)).map_err(FfiError::Audio)?)
            } else {
                Some(kilox_audio::SoundBank::builtin().map_err(FfiError::Audio)?)
            };
            config.record_storage = Some(Box::new(
                storage::open(Path::new(&path)).map_err(BridgeError::Storage)?,
            ));
            let scale =
                u32::try_from(scale).map_err(|_| BridgeError::Input("negative GPU scale"))?;
            let extent = surface_size(surface_width, surface_height)?;
            #[cfg(all(target_os = "android", feature = "wgpu"))]
            let (gpu, renderer_info) = if scale > 0 {
                match AndroidGpu::new(env, &surface, (width, height), extent, scale) {
                    Ok((gpu, renderer)) => {
                        let info = gpu.info();
                        config.renderer_3d = Some(Box::new(renderer));
                        (Some(gpu), info)
                    }
                    Err(reason) => (None, format!("Software fallback: {reason}")),
                }
            } else {
                (None, "Software selected".into())
            };
            #[cfg(not(all(target_os = "android", feature = "wgpu")))]
            let renderer_info = {
                let _ = (surface, extent);
                if scale > 0 {
                    "Software fallback: Android wgpu feature is unavailable".into()
                } else {
                    "Software selected".into()
                }
            };
            let engine = KiloxEngine::prepare_runtime(&jar, None, 1, width, height, config)?;
            install(
                slot,
                engine,
                renderer_info,
                #[cfg(all(target_os = "android", feature = "wgpu"))]
                gpu,
            )
        })
    })
}

fn surface_size(width: jint, height: jint) -> Result<(u32, u32), BridgeError> {
    let width = u32::try_from(width).map_err(|_| BridgeError::Input("negative surface width"))?;
    let height =
        u32::try_from(height).map_err(|_| BridgeError::Input("negative surface height"))?;
    Ok((width, height))
}

// SAFETY: The JNI symbol and ABI match org.kilox.android.NativeEngine.rendererInfo.
#[allow(unsafe_code)]
#[unsafe(no_mangle)]
extern "system" fn Java_org_kilox_android_NativeEngine_rendererInfo<'local>(
    env: EnvUnowned<'local>,
    _class: JClass<'local>,
    token: jlong,
) -> jstring {
    with_env(env, |env| {
        with_session(token, |session| {
            Ok(env.new_string(&session.renderer_info)?.into_raw())
        })
    })
}

// SAFETY: The JNI symbol and ABI match org.kilox.android.NativeEngine.setSurface.
#[allow(unsafe_code)]
#[unsafe(no_mangle)]
extern "system" fn Java_org_kilox_android_NativeEngine_setSurface<'local>(
    env: EnvUnowned<'local>,
    _class: JClass<'local>,
    token: jlong,
    surface: JObject<'local>,
    width: jint,
    height: jint,
) {
    with_env(env, |env| {
        with_session(token, |session| {
            let extent = surface_size(width, height)?;
            #[cfg(all(target_os = "android", feature = "wgpu"))]
            if let Some(gpu) = &mut session.gpu {
                if surface.is_null() {
                    gpu.detach();
                } else {
                    gpu.attach(env, &surface, extent)
                        .map_err(BridgeError::Gpu)?;
                }
            }
            #[cfg(not(all(target_os = "android", feature = "wgpu")))]
            let _ = (env, session, surface, extent);
            Ok(())
        })
    });
}

// SAFETY: The JNI symbol and ABI match org.kilox.android.NativeEngine.drawGpu.
#[allow(unsafe_code)]
#[unsafe(no_mangle)]
extern "system" fn Java_org_kilox_android_NativeEngine_drawGpu<'local>(
    env: EnvUnowned<'local>,
    _class: JClass<'local>,
    token: jlong,
) -> jboolean {
    with_env(env, |_| {
        with_session(token, |session| {
            #[cfg(all(target_os = "android", feature = "wgpu"))]
            if let Some(gpu) = &mut session.gpu {
                return gpu
                    .draw(session.engine.framebuffer_surface())
                    .map_err(BridgeError::Gpu);
            }
            let _ = session;
            Ok(false)
        })
    })
}

// SAFETY: The JNI symbol and ABI match org.kilox.android.NativeEngine.takeGpuWarning.
#[allow(unsafe_code)]
#[unsafe(no_mangle)]
extern "system" fn Java_org_kilox_android_NativeEngine_takeGpuWarning<'local>(
    env: EnvUnowned<'local>,
    _class: JClass<'local>,
    token: jlong,
) -> jstring {
    with_env(env, |env| {
        with_session(token, |session| {
            #[cfg(all(target_os = "android", feature = "wgpu"))]
            if let Some(message) = session
                .gpu
                .as_ref()
                .and_then(AndroidGpu::take_offscreen_warning)
            {
                return Ok(env.new_string(message)?.into_raw());
            }
            let _ = (env, session);
            Ok(std::ptr::null_mut())
        })
    })
}

// SAFETY: The JNI symbol and ABI match org.kilox.android.NativeEngine.gpuStats.
#[allow(unsafe_code)]
#[unsafe(no_mangle)]
extern "system" fn Java_org_kilox_android_NativeEngine_gpuStats<'local>(
    env: EnvUnowned<'local>,
    _class: JClass<'local>,
    token: jlong,
) -> jstring {
    with_env(env, |env| {
        with_session(token, |session| {
            #[cfg(all(target_os = "android", feature = "wgpu"))]
            if let Some(gpu) = &session.gpu {
                let stats = gpu.stats().map_err(BridgeError::Gpu)?;
                return Ok(env.new_string(stats)?.into_raw());
            }
            let _ = session;
            Ok(env.new_string("attachmentBytes=0")?.into_raw())
        })
    })
}

// SAFETY: The JNI symbol and ABI match org.kilox.android.NativeEngine.destroyGpuForTest.
#[allow(unsafe_code)]
#[unsafe(no_mangle)]
extern "system" fn Java_org_kilox_android_NativeEngine_destroyGpuForTest<'local>(
    env: EnvUnowned<'local>,
    _class: JClass<'local>,
    token: jlong,
) {
    with_env(env, |_| {
        with_session(token, |session| {
            #[cfg(all(target_os = "android", feature = "wgpu"))]
            if let Some(gpu) = &session.gpu {
                gpu.destroy_device_for_test().map_err(BridgeError::Gpu)?;
            }
            let _ = session;
            Ok(())
        })
    });
}

// SAFETY: The unique JNI symbol and ABI match org.kilox.android.NativeEngine.boot.
#[allow(unsafe_code)]
#[unsafe(no_mangle)]
extern "system" fn Java_org_kilox_android_NativeEngine_boot<'local>(
    env: EnvUnowned<'local>,
    _class: JClass<'local>,
    token: jlong,
    nanos: jlong,
) -> jboolean {
    with_env(env, |_| {
        with_session(token, |session| {
            Ok(jboolean::from(
                session.engine.boot(elapsed(nanos)?)? == RunStatus::Complete,
            ))
        })
    })
}

// SAFETY: The unique JNI symbol and ABI match org.kilox.android.NativeEngine.stepFrame.
#[allow(unsafe_code)]
#[unsafe(no_mangle)]
extern "system" fn Java_org_kilox_android_NativeEngine_stepFrame<'local>(
    env: EnvUnowned<'local>,
    _class: JClass<'local>,
    token: jlong,
    nanos: jlong,
    output: JIntArray<'local>,
) -> jint {
    with_env(env, |env| {
        with_session(token, |session| {
            #[cfg(all(target_os = "android", feature = "wgpu"))]
            if let Some(gpu) = &session.gpu {
                gpu.check_device().map_err(BridgeError::Gpu)?;
            }
            let step = session
                .engine
                .step_frame(elapsed(nanos)?)
                .map_err(|error| {
                    #[cfg(all(target_os = "android", feature = "wgpu"))]
                    if let Some(gpu) = &session.gpu {
                        return BridgeError::Gpu(
                            gpu.check_device()
                                .err()
                                .unwrap_or_else(|| format!("guest/GPU frame failed ({error})")),
                        );
                    }
                    BridgeError::Engine(error)
                })?;
            if !output.is_null() {
                let pixels = session.engine.framebuffer_argb();
                if !pixels.is_empty() {
                    if output.len(env)? != pixels.len() {
                        return Err(BridgeError::Input("incorrect framebuffer array length"));
                    }
                    resize_staging(&mut session.pixels, pixels.len(), 0)?;
                    for (dst, &src) in session.pixels.iter_mut().zip(pixels) {
                        *dst = src.cast_signed();
                    }
                    output.set_region(env, 0, &session.pixels)?;
                }
            }
            Ok(match step.state {
                EngineState::Active => 1,
                EngineState::Paused => 2,
                EngineState::Destroyed => 3,
                _ => 0,
            })
        })
    })
}

// SAFETY: The unique JNI symbol and ABI match org.kilox.android.NativeEngine.sendKey.
#[allow(unsafe_code)]
#[unsafe(no_mangle)]
extern "system" fn Java_org_kilox_android_NativeEngine_sendKey<'local>(
    env: EnvUnowned<'local>,
    _class: JClass<'local>,
    token: jlong,
    key: jint,
    pressed: jboolean,
) {
    with_env(env, |_| {
        with_session(token, |session| {
            Ok(session.engine.send_key(key, pressed)?)
        })
    });
}

// SAFETY: The unique JNI symbol and ABI match org.kilox.android.NativeEngine.sendPointer.
#[allow(unsafe_code)]
#[unsafe(no_mangle)]
extern "system" fn Java_org_kilox_android_NativeEngine_sendPointer<'local>(
    env: EnvUnowned<'local>,
    _class: JClass<'local>,
    token: jlong,
    x: jint,
    y: jint,
    action: jint,
) {
    with_env(env, |_| {
        let action = match action {
            0 => PointerAction::Pressed,
            1 => PointerAction::Dragged,
            2 => PointerAction::Released,
            _ => return Err(BridgeError::Input("unknown pointer transition")),
        };
        with_session(token, |session| {
            Ok(session.engine.send_pointer(x, y, action)?)
        })
    });
}

// SAFETY: The unique JNI symbol and ABI match org.kilox.android.NativeEngine.setPaused.
#[allow(unsafe_code)]
#[unsafe(no_mangle)]
extern "system" fn Java_org_kilox_android_NativeEngine_setPaused<'local>(
    env: EnvUnowned<'local>,
    _class: JClass<'local>,
    token: jlong,
    paused: jboolean,
) {
    with_env(env, |_| {
        with_session(token, |session| {
            if paused {
                session.engine.pause();
            } else {
                session.engine.resume();
            }
            Ok(())
        })
    });
}

// SAFETY: The unique JNI symbol and ABI match org.kilox.android.NativeEngine.requestLifecycle.
#[allow(unsafe_code)]
#[unsafe(no_mangle)]
extern "system" fn Java_org_kilox_android_NativeEngine_requestLifecycle<'local>(
    env: EnvUnowned<'local>,
    _class: JClass<'local>,
    token: jlong,
    command: jint,
) {
    with_env(env, |_| {
        with_session(token, |session| {
            match command {
                0 => session.engine.request_midlet_start()?,
                1 => session.engine.request_midlet_pause()?,
                2 => session.engine.request_midlet_destroy(true)?,
                _ => return Err(BridgeError::Input("unknown MIDlet lifecycle command")),
            }
            Ok(())
        })
    });
}

// SAFETY: The unique JNI symbol and ABI match org.kilox.android.NativeEngine.pullAudioPcm.
#[allow(unsafe_code)]
#[unsafe(no_mangle)]
extern "system" fn Java_org_kilox_android_NativeEngine_pullAudioPcm<'local>(
    env: EnvUnowned<'local>,
    _class: JClass<'local>,
    token: jlong,
    output: JShortArray<'local>,
) {
    with_env(env, |env| {
        let len = output.len(env)?;
        if !len.is_multiple_of(2) {
            return Err(BridgeError::Input("stereo PCM requires pairs of samples"));
        }
        with_session(token, |session| {
            resize_staging(&mut session.audio, len, 0)?;
            session.engine.pull_audio_pcm(&mut session.audio);
            output.set_region(env, 0, &session.audio)?;
            Ok(())
        })
    });
}

// SAFETY: The unique JNI symbol and ABI match org.kilox.android.NativeEngine.close.
#[allow(unsafe_code)]
#[unsafe(no_mangle)]
extern "system" fn Java_org_kilox_android_NativeEngine_close<'local>(
    env: EnvUnowned<'local>,
    _class: JClass<'local>,
    token: jlong,
) {
    with_env(env, |_| close(token));
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn handle_rejects_cross_thread_access_and_stays_stale_after_reopening() {
        const JAR: &[u8] = include_bytes!("../../../tests/fixtures/siemens-tone-48_0.jar");
        let open = || {
            let engine =
                KiloxEngine::prepare_runtime(JAR, None, 1, 16, 16, EngineConfig::default())
                    .unwrap();
            with_slot(|slot| {
                install(
                    slot,
                    engine,
                    "Software selected".into(),
                    #[cfg(all(target_os = "android", feature = "wgpu"))]
                    None,
                )
            })
            .unwrap()
        };
        let first = open();
        std::thread::spawn(move || {
            assert!(matches!(close(first), Err(BridgeError::Handle(_))));
        })
        .join()
        .unwrap();
        assert!(with_session(first, |_| Ok(())).is_ok());
        close(first).unwrap();
        let second = open();
        assert_ne!(first, second);
        assert!(matches!(
            with_session(first, |_| Ok(())),
            Err(BridgeError::Handle(_))
        ));
        close(second).unwrap();
    }
}
