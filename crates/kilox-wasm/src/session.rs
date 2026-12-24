// SPDX-License-Identifier: MPL-2.0
use kilox_ffi::{
    ArchiveLimits, DeviceProfile, EngineConfig, FfiError, KiloxEngine, KiloxPackage, PointerAction,
};
use wasm_bindgen::prelude::*;

#[wasm_bindgen]
pub struct Failure(pub(crate) FfiError);

#[wasm_bindgen]
impl Failure {
    pub fn kind(&self) -> String {
        use kilox_ffi::ErrorKind;
        match self.0.kind() {
            ErrorKind::InvalidInput => "InvalidInput",
            ErrorKind::InvalidState => "InvalidState",
            ErrorKind::StartupPending => "StartupPending",
            ErrorKind::GuestFault => "GuestFault",
            ErrorKind::Host => "Host",
            ErrorKind::Limit => "Limit",
            ErrorKind::Storage => "Storage",
            ErrorKind::Snapshot => "Snapshot",
            ErrorKind::Audio => "Audio",
            _ => "Unknown",
        }
        .into()
    }
    pub fn message(&self) -> String {
        self.0.diagnostic().into()
    }
}

#[wasm_bindgen]
pub struct Package(KiloxPackage);

#[wasm_bindgen]
impl Package {
    pub fn inspect(jar: &[u8], jad: Option<Vec<u8>>) -> Result<Package, Failure> {
        KiloxPackage::inspect_with_limits(jar, jad.as_deref(), ArchiveLimits::default())
            .map(Package)
            .map_err(Failure)
    }
    pub fn digest(&self) -> Vec<u8> {
        self.0.package_digest().to_vec()
    }
    pub fn name(&self) -> Option<String> {
        self.0.name().map(String::from)
    }
    pub fn vendor(&self) -> Option<String> {
        self.0.vendor().map(String::from)
    }
    pub fn version(&self) -> Option<String> {
        self.0.version().map(String::from)
    }
    pub fn suite_icon(&self) -> Option<String> {
        self.0.suite_icon().map(String::from)
    }
    pub fn count(&self) -> usize {
        self.0.entries().len()
    }
    pub fn number(&self, i: usize) -> Option<u16> {
        Some(self.0.entries().get(i)?.number)
    }
    pub fn label(&self, i: usize) -> Option<String> {
        Some(self.0.entries().get(i)?.name.clone())
    }
    pub fn class_name(&self, i: usize) -> Option<String> {
        Some(self.0.entries().get(i)?.class_name.clone())
    }
    pub fn icon(&self, i: usize) -> Option<String> {
        self.0.entries().get(i)?.icon.clone()
    }
    pub fn read(&self, jar: &[u8], number: u16, limit: usize) -> Result<Option<Vec<u8>>, Failure> {
        self.0
            .read_icon(jar, number, limit.min(524288))
            .map_err(Failure)
    }
}

#[wasm_bindgen]
pub struct Session {
    pub(crate) ui: crate::ui::Ui,
    pub(crate) scratch: Vec<u8>,
    bank: Option<kilox_ffi::SoundBank>,
    audio: Option<kilox_ffi::AudioPuller>,
    pcm: [f32; 1024],
    pub(crate) engine: KiloxEngine,
}

#[wasm_bindgen]
impl Session {
    #[allow(clippy::too_many_arguments)]
    pub fn prepare(
        jar: &[u8],
        jad: Option<Vec<u8>>,
        midlet: u16,
        width: u32,
        height: u32,
        profile: u8,
        locale: Option<String>,
        epoch: i64,
        budget: usize,
    ) -> Result<Session, Failure> {
        let mut config = EngineConfig::default();
        config.limits.archive = ArchiveLimits::default();
        config.device_profile = match profile {
            1 => DeviceProfile::SonyEricssonK800i,
            2 => DeviceProfile::NokiaS40,
            3 => DeviceProfile::NokiaTouch,
            4 => DeviceProfile::Siemens,
            _ => DeviceProfile::Generic,
        };
        config.initial_wall_clock_millis = Some(epoch);
        config.locale = locale;
        #[cfg(feature = "default-soundfont")]
        {
            config.sound_bank =
                Some(kilox_ffi::SoundBank::builtin().map_err(|e| Failure(FfiError::Audio(e)))?);
        }
        let bank = config.sound_bank.clone();
        config.key_repeat_supported = true;
        let mut engine =
            KiloxEngine::prepare_runtime(jar, jad.as_deref(), midlet, width, height, config)
                .map_err(Failure)?;
        if budget != 0 {
            engine.set_boot_budget(budget);
            engine.set_frame_budget(budget);
        }
        Ok(Self {
            bank,
            audio: None,
            pcm: [0.; 1024],
            engine,
            ui: Default::default(),
            scratch: Vec::new(),
        })
    }
    pub fn digest(&self) -> Vec<u8> {
        self.engine.package_digest().to_vec()
    }
    pub fn export_rms(&self) -> Result<Vec<u8>, Failure> {
        self.engine.export_rms_bytes().map_err(Failure)
    }
    pub fn import_rms(&mut self, data: &[u8]) -> Result<(), Failure> {
        self.engine.import_rms_bytes(data).map_err(Failure)
    }
    pub fn save(&mut self) -> Result<Vec<u8>, Failure> {
        self.engine.save_state().map_err(Failure)
    }
    pub fn restore(&mut self, data: &[u8]) -> Result<Option<String>, Failure> {
        self.engine.load_state(data).map_err(Failure)?;
        self.ui = Default::default();
        Ok(self
            .engine
            .take_restore_audio_warning()
            .map(|w| w.diagnostic().into()))
    }
    pub fn audio_rate(&self) -> u32 {
        self.engine.audio_sample_rate()
    }
    pub fn device(&mut self, rate: u32) -> Result<(), Failure> {
        self.audio = None;
        self.audio = if rate == self.audio_rate() {
            self.engine.take_audio_puller()
        } else {
            Some(
                self.engine
                    .open_audio_device(rate, self.bank.clone())
                    .map_err(Failure)?,
            )
        };
        Ok(())
    }
    pub fn pcm(&mut self) -> Option<usize> {
        if self.audio.is_none() {
            self.audio = self.engine.take_audio_puller();
        }
        self.audio
            .as_mut()?
            .render_interleaved_f32(&mut self.pcm, 2);
        Some(self.pcm.as_ptr() as usize)
    }
    pub fn tick(&mut self, dt: u64) -> Result<(), Failure> {
        self.engine.advance(dt).map(|_| ()).map_err(Failure)
    }
    pub fn booting(&self) -> bool {
        self.engine.is_booting()
    }
    pub fn finished(&self) -> bool {
        self.engine.is_finished()
    }
    pub fn pause(&mut self) {
        self.engine.pause()
    }
    pub fn resume(&mut self) {
        self.engine.resume()
    }
    pub fn request(&mut self, action: u8) -> Result<(), Failure> {
        match action {
            0 => self.engine.request_midlet_pause(),
            1 => self.engine.request_midlet_start(),
            _ => self.engine.request_midlet_destroy(true),
        }
        .map_err(Failure)
    }
    pub fn key(&mut self, code: i32, action: u8) -> Result<(), Failure> {
        if action == 2 {
            self.engine.send_key_repeat(code)
        } else {
            self.engine.send_key(code, action == 0)
        }
        .map_err(Failure)
    }
    pub fn pointer(&mut self, id: i32, x: i32, y: i32, action: u8) -> Result<(), Failure> {
        let action = match action {
            0 => PointerAction::Pressed,
            1 => PointerAction::Released,
            _ => PointerAction::Dragged,
        };
        if id == 0 {
            self.engine.send_pointer(x, y, action)
        } else {
            self.engine.send_multi_pointer(id, x, y, action)
        }
        .map_err(Failure)
    }
}
