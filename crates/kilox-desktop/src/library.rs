// SPDX-License-Identifier: GPL-3.0-only
//! Game library scanner, MIDlet icon decoding, per-game configuration
//! persistence, and save-state slot storage paths.

use std::collections::BTreeMap;
use std::fs;
use std::path::{Path, PathBuf};

use kilox::archive::{ArchiveLimits, PackageArchive};
use kilox::execution::TraceMask;
use kilox::graphics::image::{RasterImage, MAX_ENCODED_PNG_BYTES};
use kilox::session::{DeviceProfile, MidletLimits};
use serde::{Deserialize, Serialize};

use crate::config::{
    parse_device_profile, Filter, Renderer, RunConfig, Shader, DEFAULT_FPS, DEFAULT_HEIGHT,
    DEFAULT_SCALE, DEFAULT_STEP_BUDGET, DEFAULT_WIDTH, MAX_STEP_BUDGET,
};
use crate::save::data_root_dir;
use crate::session::{metadata_from_archive, read_jar_bounded};
use crate::sweep::discover_jars;

const MAX_RECENT_JARS: usize = 20;
const CONFIG_FILE_NAME: &str = "desktop-config.json";
pub const SAVE_SLOT_COUNT: u8 = 4;

/// Common J2ME handset screen presets offered in the GUI.
pub const RESOLUTION_PRESETS: &[(u32, u32, &str)] = &[
    (128, 128, "128x128 (Series 40 v1)"),
    (128, 160, "128x160 (Nokia S40 / K310)"),
    (176, 208, "176x208 (Symbian S60v2)"),
    (176, 220, "176x220 (SE K750i)"),
    (240, 320, "240x320 (QVGA / K800i)"),
    (320, 240, "320x240 (Landscape QVGA)"),
    (360, 640, "360x640 (Nokia Touch)"),
];

/// Per-game emulation preferences keyed by canonical JAR path or digest.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct GameProfileConfig {
    pub width: u32,
    pub height: u32,
    pub device: String,
    pub fps: u32,
    pub use_gpu_3d: bool,
    pub scale_3d: u32,
    pub step_budget: usize,
    pub no_save: bool,
    #[serde(default)]
    pub allow_network: bool,
}

impl Default for GameProfileConfig {
    fn default() -> Self {
        Self {
            width: DEFAULT_WIDTH,
            height: DEFAULT_HEIGHT,
            device: "k800i".to_owned(),
            fps: DEFAULT_FPS,
            use_gpu_3d: false,
            scale_3d: 1,
            step_budget: DEFAULT_STEP_BUDGET,
            no_save: false,
            allow_network: false,
        }
    }
}

impl GameProfileConfig {
    pub fn device_profile(&self) -> DeviceProfile {
        parse_device_profile(&self.device).unwrap_or(DeviceProfile::SonyEricssonK800i)
    }

    pub fn to_run_config(
        &self,
        jar_path: PathBuf,
        jad_path: Option<PathBuf>,
        soundfont: Option<PathBuf>,
        muted: bool,
    ) -> RunConfig {
        RunConfig {
            jar_path,
            jad_path,
            midlet_number: 1,
            main_class: None,
            width: self.width.clamp(1, 1024),
            height: self.height.clamp(1, 1024),
            scale: DEFAULT_SCALE,
            fps: self.fps.clamp(1, 120),
            renderer: Renderer::Software,
            renderer_3d: if self.use_gpu_3d {
                Renderer::Gpu
            } else {
                Renderer::Software
            },
            scale_3d: self.use_gpu_3d.then_some(self.scale_3d.clamp(1, 16)),
            filter: Filter::Nearest,
            shader: Shader::None,
            step_budget: self.step_budget.clamp(100, MAX_STEP_BUDGET),
            limits: MidletLimits::frontend_defaults(),
            device_profile: self.device_profile(),
            save_dir: None,
            no_save: self.no_save,
            allow_network: self.allow_network,
            soundfont,
            no_audio: muted,
            smoke_ticks: None,
            dump_ppm: None,
            dump_png: None,
            log_path: None,
            console: false,
            trace_mask: TraceMask::EMPTY,
            record_path: None,
            replay_path: None,
            replay_strict: false,
        }
    }
}

/// Persistent desktop GUI preferences stored as JSON in the user data directory.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct DesktopPrefs {
    pub library_dirs: Vec<PathBuf>,
    pub recent_jars: Vec<PathBuf>,
    pub soundfont_path: Option<PathBuf>,
    pub dev_mode: bool,
    pub show_keypad: bool,
    pub nearest_filter: bool,
    pub muted: bool,
    pub default_profile: GameProfileConfig,
    pub per_game: BTreeMap<String, GameProfileConfig>,
}

impl Default for DesktopPrefs {
    fn default() -> Self {
        Self {
            library_dirs: Vec::new(),
            recent_jars: Vec::new(),
            soundfont_path: None,
            dev_mode: false,
            show_keypad: true,
            nearest_filter: true,
            muted: false,
            default_profile: GameProfileConfig::default(),
            per_game: BTreeMap::new(),
        }
    }
}

impl DesktopPrefs {
    pub fn config_path() -> Option<PathBuf> {
        data_root_dir().map(|root| root.join(CONFIG_FILE_NAME))
    }

    pub fn load() -> Self {
        let Some(path) = Self::config_path() else {
            return Self::default();
        };
        let Ok(raw) = fs::read_to_string(&path) else {
            return Self::default();
        };
        serde_json::from_str(&raw).unwrap_or_default()
    }

    pub fn save(&self) {
        let Some(path) = Self::config_path() else {
            return;
        };
        if let Some(parent) = path.parent() {
            let _ = fs::create_dir_all(parent);
        }
        if let Ok(json) = serde_json::to_string_pretty(self) {
            let _ = fs::write(path, json);
        }
    }

    pub fn add_library_dir(&mut self, dir: PathBuf) -> bool {
        if !self.library_dirs.contains(&dir) {
            self.library_dirs.push(dir);
            self.save();
            return true;
        }
        false
    }

    pub fn record_recent(&mut self, jar_path: PathBuf) {
        self.recent_jars.retain(|p| p != &jar_path);
        self.recent_jars.insert(0, jar_path);
        self.recent_jars.truncate(MAX_RECENT_JARS);
        self.save();
    }

    pub fn game_config_for(&self, jar_path: &Path) -> GameProfileConfig {
        let key = normalize_game_key(jar_path);
        self.per_game
            .get(&key)
            .cloned()
            .unwrap_or_else(|| self.default_profile.clone())
    }

    pub fn set_game_config(&mut self, jar_path: &Path, cfg: GameProfileConfig) {
        self.per_game.insert(normalize_game_key(jar_path), cfg);
        self.save();
    }
}

/// Decoded RGBA icon extracted from a JAR archive.
#[derive(Debug, Clone)]
pub struct DecodedIcon {
    pub width: u32,
    pub height: u32,
    pub rgba: Vec<u8>,
}

/// One discovered MIDlet entry displayed in the desktop Library.
#[derive(Debug, Clone)]
pub struct LibraryEntry {
    pub key: String,
    pub search_text: String,
    pub jar_path: PathBuf,
    pub jad_path: Option<PathBuf>,
    pub title: String,
    pub vendor: String,
    pub version: String,
    pub file_size_bytes: u64,
    pub icon: Option<DecodedIcon>,
}

#[derive(Default)]
pub struct Scan {
    pub entries: Vec<LibraryEntry>,
    pub unavailable: usize,
}

pub fn scan_library_dirs(dirs: &[PathBuf], initial: Scan) -> Scan {
    let mut seen: BTreeMap<_, _> = initial
        .entries
        .into_iter()
        .map(|e| (e.key.clone(), e))
        .collect();
    let mut unavailable = initial.unavailable;
    for dir in dirs {
        let Ok(items) = discover_jars(dir, true, None) else {
            unavailable += 1;
            continue;
        };
        for item in items {
            let key = normalize_game_key(&item.jar_path);
            if let std::collections::btree_map::Entry::Vacant(slot) = seen.entry(key) {
                if let Some(entry) =
                    inspect_jar_entry(&item.jar_path, item.jad_path, slot.key().clone())
                {
                    slot.insert(entry);
                } else {
                    unavailable += 1;
                }
            }
        }
    }
    let mut entries: Vec<_> = seen.into_values().collect();
    entries.sort_by(|a, b| {
        a.title
            .as_bytes()
            .iter()
            .map(u8::to_ascii_lowercase)
            .cmp(b.title.as_bytes().iter().map(u8::to_ascii_lowercase))
            .then_with(|| a.jar_path.cmp(&b.jar_path))
    });
    Scan {
        entries,
        unavailable,
    }
}

pub fn inspect_jar_entry(
    jar_path: &Path,
    jad_path: Option<PathBuf>,
    key: String,
) -> Option<LibraryEntry> {
    let file_size_bytes = fs::metadata(jar_path).ok()?.len();
    let limits = ArchiveLimits::default();
    let jar_bytes = read_jar_bounded(jar_path, limits.archive_bytes).ok()?;
    let archive = PackageArchive::open_with_limits(&jar_bytes, limits).ok();
    let meta = archive
        .as_ref()
        .map(metadata_from_archive)
        .unwrap_or_default();
    let fallback_title = jar_path
        .file_stem()
        .map(|s| s.to_string_lossy().into_owned())
        .unwrap_or_else(|| "MIDlet".to_owned());

    let icon = archive
        .as_ref()
        .and_then(|archive| decode_jar_icon(archive, &meta));

    let title = meta.name.unwrap_or(fallback_title);
    let vendor = meta.vendor.unwrap_or_else(|| "Unknown Vendor".to_owned());
    let search_text = format!("{title}\n{vendor}\n{}", jar_path.display()).to_ascii_lowercase();
    Some(LibraryEntry {
        key,
        search_text,
        jar_path: jar_path.to_path_buf(),
        jad_path: jad_path.or_else(|| {
            let sibling = jar_path.with_extension("jad");
            sibling.is_file().then_some(sibling)
        }),
        title,
        vendor,
        version: meta.version.unwrap_or_default(),
        file_size_bytes,
        icon,
    })
}

pub(crate) fn decode_jar_icon(
    archive: &PackageArchive<'_>,
    meta: &crate::session::SuiteMetadata,
) -> Option<DecodedIcon> {
    meta.icon_path
        .iter()
        .chain(&meta.fallback_icon_path)
        .find_map(|path| decode_icon_resource(archive, path))
}

fn decode_icon_resource(archive: &PackageArchive<'_>, raw_icon_path: &str) -> Option<DecodedIcon> {
    let name = raw_icon_path.trim().trim_start_matches('/');
    // Some suites disagree with their ZIP directory only in case. Permit a
    // unique fallback for the desktop thumbnail, never for guest resources.
    let data = match archive.read_bounded(name, MAX_ENCODED_PNG_BYTES).ok()? {
        Some(data) => data,
        None => {
            let mut candidates = archive.names().filter(|n| n.eq_ignore_ascii_case(name));
            let found = candidates.next()?;
            if candidates.next().is_some() {
                return None;
            }
            archive.read_bounded(found, MAX_ENCODED_PNG_BYTES).ok()??
        }
    };
    // Full-screen artwork (e.g. 240x320) is common. RasterImage checks the
    // encoded byte and pixel limits before allocation. Bound the cached copy.
    let raster = RasterImage::from_encoded(&data).ok()?;
    let surface = raster.surface();
    let (width, height) = surface.dimensions();
    let longest = width.max(height).max(64);
    let scaled = |n: u32| ((n * 64 + longest / 2) / longest).max(1);
    let (w, h) = (scaled(width), scaled(height));
    let mut rgba = Vec::with_capacity((w * h * 4) as usize);
    for y in 0..h {
        for x in 0..w {
            // Average in premultiplied space to avoid fringes around transparent pixels.
            let mut rgb = [0u64; 3];
            let mut alpha = 0u64;
            let mut count = 0u64;
            for sy in y * height / h..(y + 1) * height / h {
                for sx in x * width / w..(x + 1) * width / w {
                    let [a, r, g, b] = surface
                        .pixels()
                        .get((sy * width + sx) as usize)?
                        .to_be_bytes();
                    let a = u64::from(a);
                    for (channel, value) in rgb.iter_mut().zip([r, g, b]) {
                        *channel += u64::from(value) * a;
                    }
                    alpha += a;
                    count += 1;
                }
            }
            rgba.extend(rgb.map(|v| ((v + alpha / 2) / alpha.max(1)) as u8));
            rgba.push(((alpha + count / 2) / count.max(1)) as u8);
        }
    }
    Some(DecodedIcon {
        width: w,
        height: h,
        rgba,
    })
}

pub fn normalize_game_key(jar_path: &Path) -> String {
    jar_path
        .canonicalize()
        .unwrap_or_else(|_| jar_path.to_path_buf())
        .to_string_lossy()
        .replace('\\', "/")
}

/// Returns `(state_file_path, thumbnail_png_path)` for save-state slot `1..=SAVE_SLOT_COUNT`.
pub fn save_slot_paths(digest_hex: &str, slot: u8) -> Option<(PathBuf, PathBuf)> {
    let root = data_root_dir()?;
    let dir = root.join("states").join(digest_hex);
    Some((
        dir.join(format!("slot_{slot}.kloxst")),
        dir.join(format!("slot_{slot}.png")),
    ))
}

/// Returns file size in bytes if save-state slot `slot` exists on disk.
pub fn save_slot_size(digest_hex: &str, slot: u8) -> Option<u64> {
    let (state_path, _) = save_slot_paths(digest_hex, slot)?;
    fs::metadata(state_path).ok().map(|m| m.len())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn game_profile_config_round_trips_and_builds_run_config() {
        let mut prefs = DesktopPrefs::default();
        let jar = PathBuf::from("demo/game.jar");
        let cfg = GameProfileConfig {
            width: 176,
            height: 220,
            device: "nokia-s40".to_owned(),
            fps: 30,
            use_gpu_3d: true,
            scale_3d: 2,
            step_budget: 40_000,
            no_save: true,
            allow_network: true,
        };
        // A round-trip test must never replace the user's desktop-config.json.
        prefs.per_game.insert(normalize_game_key(&jar), cfg.clone());
        let json = serde_json::to_string(&prefs).expect("serialize prefs");
        let parsed: DesktopPrefs = serde_json::from_str(&json).expect("deserialize prefs");
        let loaded = parsed.game_config_for(&jar);
        assert_eq!(loaded, cfg);

        let run_cfg = loaded.to_run_config(jar.clone(), None, None, true);
        assert_eq!(run_cfg.width, 176);
        assert_eq!(run_cfg.height, 220);
        assert_eq!(run_cfg.device_profile, DeviceProfile::NokiaS40);
        assert_eq!(run_cfg.renderer_3d, Renderer::Gpu);
        assert_eq!(run_cfg.scale_3d, Some(2));
        assert!(run_cfg.no_audio);
        assert!(run_cfg.no_save);

        let high = GameProfileConfig {
            scale_3d: 16,
            ..cfg.clone()
        };
        assert_eq!(
            high.to_run_config(jar.clone(), None, None, true).scale_3d,
            Some(16)
        );
        let capped = GameProfileConfig {
            scale_3d: 32,
            ..cfg
        };
        assert_eq!(
            capped.to_run_config(jar, None, None, true).scale_3d,
            Some(16)
        );
    }
}
