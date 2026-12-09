// SPDX-License-Identifier: GPL-3.0-only
//! Command-line configuration for the Kilox desktop runner.

use std::path::PathBuf;

use kilox::execution::TraceMask;
use kilox::session::{DeviceProfile, MidletHeapLimits, MidletHeapProfile, MidletLimits};

use crate::audit::{audit_usage, parse_audit_config, AuditConfig};
use crate::diagnose::{diagnose_usage, parse_diagnose_config, DiagnoseConfig};
use crate::sweep::config::{parse_sweep_config, sweep_usage};
use crate::sweep::SweepConfig;

pub const DEFAULT_WIDTH: u32 = 240;
pub const DEFAULT_HEIGHT: u32 = 320;
pub const DEFAULT_SCALE: u32 = 2;
pub const DEFAULT_FPS: u32 = 60;
pub const DEFAULT_STEP_BUDGET: usize = 50_000;
const MIB: usize = 1024 * 1024;

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum Renderer {
    #[default]
    Software,
    Gpu,
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum Filter {
    #[default]
    Nearest,
    Linear,
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum Shader {
    #[default]
    None,
    Crt,
}

#[derive(Debug, Clone)]
pub struct RunConfig {
    pub jar_path: PathBuf,
    pub jad_path: Option<PathBuf>,
    pub midlet_number: u16,
    pub main_class: Option<String>,
    pub width: u32,
    pub height: u32,
    #[cfg_attr(not(feature = "wgpu"), allow(dead_code))]
    pub scale: u32,
    pub fps: u32,
    pub renderer: Renderer,
    pub renderer_3d: Renderer,
    pub scale_3d: Option<u32>,
    pub filter: Filter,
    pub shader: Shader,
    pub step_budget: usize,
    pub limits: MidletLimits,
    pub device_profile: DeviceProfile,
    pub save_dir: Option<PathBuf>,
    pub no_save: bool,
    #[cfg_attr(not(feature = "wgpu"), allow(dead_code))]
    pub soundfont: Option<PathBuf>,
    #[cfg_attr(not(feature = "wgpu"), allow(dead_code))]
    pub no_audio: bool,
    pub smoke_ticks: Option<u32>,
    pub dump_ppm: Option<PathBuf>,
    pub dump_png: Option<PathBuf>,
    pub log_path: Option<PathBuf>,
    pub console: bool,
    pub trace_mask: TraceMask,
    #[cfg_attr(not(feature = "wgpu"), allow(dead_code))]
    pub record_path: Option<PathBuf>,
    pub replay_path: Option<PathBuf>,
}

#[derive(Debug, Clone)]
pub enum CliCommand {
    #[cfg(feature = "gui")]
    Gui(Option<PathBuf>),
    Run(RunConfig),
    Sweep(SweepConfig),
    Diagnose(DiagnoseConfig),
    Audit(AuditConfig),
    Help(&'static str),
}

impl CliCommand {
    pub fn parse<I>(args: I) -> Result<Self, String>
    where
        I: IntoIterator<Item = String>,
    {
        let mut iter = args.into_iter();
        let Some(first) = iter.next() else {
            #[cfg(feature = "gui")]
            {
                return Ok(Self::Gui(None));
            }
            #[cfg(not(feature = "gui"))]
            {
                return Err(format!("missing path to .jar file\n\n{}", usage()));
            }
        };
        match first.as_str() {
            "ui" => {
                #[cfg(feature = "gui")]
                {
                    let initial = iter.next();
                    if let Some(flag) = initial.as_deref() {
                        if matches!(flag, "-h" | "--help") {
                            return Ok(Self::Help(usage()));
                        }
                    }
                    if let Some(extra) = iter.next() {
                        return Err(format!("unexpected extra argument '{extra}' after 'ui'"));
                    }
                    Ok(Self::Gui(initial.map(PathBuf::from)))
                }
                #[cfg(not(feature = "gui"))]
                {
                    let _ = iter;
                    Err(
                        "GUI mode requires a build with --features gui (enabled by default)"
                            .to_owned(),
                    )
                }
            }
            "sweep" => match parse_sweep_config(iter)? {
                Some(cfg) => Ok(Self::Sweep(cfg)),
                None => Ok(Self::Help(sweep_usage())),
            },
            "diagnose" => match parse_diagnose_config(iter)? {
                Some(cfg) => Ok(Self::Diagnose(cfg)),
                None => Ok(Self::Help(diagnose_usage())),
            },
            "audit" => match parse_audit_config(iter)? {
                Some(cfg) => Ok(Self::Audit(cfg)),
                None => Ok(Self::Help(audit_usage())),
            },
            "run" => match RunConfig::parse(iter)? {
                Some(cfg) => Ok(Self::Run(cfg)),
                None => Ok(Self::Help(usage())),
            },
            _ => match RunConfig::parse(std::iter::once(first).chain(iter))? {
                Some(cfg) => Ok(Self::Run(cfg)),
                None => Ok(Self::Help(usage())),
            },
        }
    }
}

pub fn usage() -> &'static str {
    "Usage: kilox-desktop                                (launch interactive GUI)\n\
     \x20      kilox-desktop ui [path/to/app.jar]           (launch GUI, optionally opening a JAR)\n\
     \x20      kilox-desktop <path/to/app.jar> [options]    (direct CLI window or headless smoke)\n\
     \x20      kilox-desktop sweep <jar-or-dir> [options]   (parallel headless batch testing)\n\
     \x20      kilox-desktop diagnose <app.jar> [options]   (single-command AI/dev triage bundle)\n\
     \x20      kilox-desktop audit <jar-or-dir> [options] (static API coverage matrix)\n\
     \n\
     Options:\n\
       --jad <path>         Optional JAD descriptor file\n\
       --midlet <N>         1-based MIDlet-N entry from manifest/JAD (default: 1)\n\
       --class <Name>       Launch a MIDlet class directly without manifest MIDlet-N\n\
       --width <px>         Logical screen width (default: 240)\n\
       --height <px>        Logical screen height (default: 320)\n\
       --scale <factor>     Integer window scale 1..=8 (default: 2)\n\
       --fps <hz>           Target frame rate 1..=120 (default: 60)\n\
       --renderer <mode>    software | gpu (default: software, gpu requires feature wgpu)\n\
       --3d <mode>          software | gpu (default: software, gpu requires feature wgpu)\n\
       --3d-scale <N>       Internal screen raster scale (default: 1, requires --3d gpu)\n\
       --filter <mode>      nearest | linear (GPU window, default: nearest)\n\
       --shader <effect>    none | crt (GPU window, default: none)\n\
       --budget <steps>     Max VM steps per run slice (default: 50000)\n\
       --device <profile>   Device properties: k800i | generic | nokia-s40 | nokia-touch | siemens (default: k800i)\n\
       --heap <profile>     Heap profile: legacy | expanded | large (default: large)\n\
       --heap-objects <N>   Override simultaneous heap object records\n\
       --heap-array-mib <N> Override aggregate array payload budget (large default: 32 MiB)\n\
       --heap-image-mib <N> Override decoded image payload budget in MiB\n\
       --heap-fields <N>    Override aggregate user-instance field slots\n\
       --jar-mib <N>        JAR input size limit in MiB (default: 64)\n\
       --jar-entry-mib <N>  Per-entry expanded limit in MiB (default: 16)\n\
       --jar-expanded-mib <N>  Total expanded limit in MiB (default: 256)\n\
       --jar-entries <N>    Maximum ZIP entries (default: 4096)\n\
       --save-dir <path>    Directory for durable RMS RecordStore saves (records.bin)\n\
       --no-save            Disable durable disk RMS persistence\n\
       --soundfont <path>   SoundFont (.sf2) path for MIDI playback (or KILOX_SOUNDFONT)\n\
       --no-audio           Disable audio output in desktop window mode\n\
       --smoke-ticks <N>    Run N ticks headless without opening a window\n\
       --dump-ppm <path>    Save the final screen frame as a binary PPM (P6) image\n\
       --dump-png <path>    Save the final screen frame as a PNG image\n\
       --console            Stream guest System.out and System.err live to the terminal\n\
       --trace <cats>       Opt-in VM diagnostic trace (all|exceptions|probes|api|lcdui|media|rms|net|3d)\n\
       --record <path>      Record inputs from software window to a .krec.json replay file\n\
       --replay <path>      Replay deterministic inputs from a .krec.json file\n\
       --log <path>         Create a runtime log with periodic guest thread snapshots\n\
       -h, --help           Show this help message\n\
     \n\
     Controls (Window Mode):\n\
       Arrows / WASD        D-pad (Up / Down / Left / Right)\n\
       Enter / Space / Z    Fire / Select\n\
       0-9, *, #            Numeric keypad ([ / - for *, ] / = for #)\n\
       Q / F1               Left softkey (activates first visible MIDP command)\n\
       E / F2               Right softkey (activates second visible MIDP command)\n\
       X / C                Game C / Game D\n\
       Mouse Left           Pointer press / drag / release on Canvas\n\
       P                    Pause / Resume VM execution\n\
       F5 / F8              Quick save / Quick load in-memory checkpoint\n\
       F6 / F7              Decrease / Increase emulation speed (0.25x .. 8x)\n\
       F12                  Write a thread snapshot when --log is enabled\n\
       Esc                  Quit"
}

impl RunConfig {
    pub fn parse<I>(args: I) -> Result<Option<Self>, String>
    where
        I: IntoIterator<Item = String>,
    {
        let mut iter = args.into_iter();
        let mut jar_path: Option<PathBuf> = None;
        let mut jad_path: Option<PathBuf> = None;
        let mut midlet_number = 1u16;
        let mut main_class: Option<String> = None;
        let mut width = DEFAULT_WIDTH;
        let mut height = DEFAULT_HEIGHT;
        let mut scale = DEFAULT_SCALE;
        let mut fps = DEFAULT_FPS;
        let mut renderer = Renderer::default();
        let mut renderer_3d = Renderer::default();
        let mut scale_3d = None;
        let mut filter = Filter::default();
        let mut shader = Shader::default();
        let mut step_budget = DEFAULT_STEP_BUDGET;
        let mut device_profile = DeviceProfile::SonyEricssonK800i;
        let defaults = MidletLimits::frontend_defaults();
        let mut heap_profile = defaults.heap.profile;
        let mut heap_objects = None;
        let mut heap_arrays = None;
        let mut heap_images = None;
        let mut heap_fields = None;
        let mut archive = defaults.archive;
        let mut save_dir: Option<PathBuf> = None;
        let mut no_save = false;
        let mut soundfont: Option<PathBuf> = None;
        let mut no_audio = false;
        let mut smoke_ticks: Option<u32> = None;
        let mut dump_ppm: Option<PathBuf> = None;
        let mut dump_png: Option<PathBuf> = None;
        let mut log_path = None;
        let mut console = false;
        let mut trace_mask = TraceMask::EMPTY;
        let mut record_path: Option<PathBuf> = None;
        let mut replay_path: Option<PathBuf> = None;

        while let Some(arg) = iter.next() {
            match arg.as_str() {
                "-h" | "--help" => return Ok(None),
                "--jad" => {
                    let value = next_value(&mut iter, "--jad")?;
                    jad_path = Some(PathBuf::from(value));
                }
                "--midlet" => {
                    let value = next_value(&mut iter, "--midlet")?;
                    midlet_number = parse_positive_u16(&value, "--midlet")?;
                }
                "--class" => {
                    let value = next_value(&mut iter, "--class")?;
                    main_class = Some(value.replace('.', "/"));
                }
                "--device" => {
                    let value = next_value(&mut iter, "--device")?;
                    device_profile = parse_device_profile(&value)?;
                }
                "--width" => {
                    let value = next_value(&mut iter, "--width")?;
                    width = parse_range_u32(&value, "--width", 1, 1024)?;
                }
                "--height" => {
                    let value = next_value(&mut iter, "--height")?;
                    height = parse_range_u32(&value, "--height", 1, 1024)?;
                }
                "--scale" => {
                    let value = next_value(&mut iter, "--scale")?;
                    scale = parse_range_u32(&value, "--scale", 1, 8)?;
                }
                "--fps" => {
                    let value = next_value(&mut iter, "--fps")?;
                    fps = parse_range_u32(&value, "--fps", 1, 120)?;
                }
                "--renderer" | "--3d" => {
                    let mode = match next_value(&mut iter, &arg)?.as_str() {
                        "software" => Renderer::Software,
                        "gpu" => Renderer::Gpu,
                        value => {
                            return Err(format!(
                                "invalid {arg} '{value}': expected gpu or software"
                            ))
                        }
                    };
                    if arg == "--3d" {
                        renderer_3d = mode;
                    } else {
                        renderer = mode;
                    }
                }
                "--3d-scale" => {
                    let value = next_value(&mut iter, &arg)?;
                    scale_3d = Some(parse_range_u32(&value, &arg, 1, u32::MAX)?);
                }
                "--filter" => {
                    filter = match next_value(&mut iter, &arg)?.as_str() {
                        "nearest" => Filter::Nearest,
                        "linear" => Filter::Linear,
                        value => {
                            return Err(format!(
                                "invalid --filter '{value}': expected nearest or linear"
                            ))
                        }
                    };
                }
                "--shader" => {
                    shader = match next_value(&mut iter, &arg)?.as_str() {
                        "none" => Shader::None,
                        "crt" => Shader::Crt,
                        value => {
                            return Err(format!("invalid --shader '{value}': expected none or crt"))
                        }
                    };
                }
                "--budget" => {
                    let value = next_value(&mut iter, "--budget")?;
                    step_budget = parse_range_usize(&value, "--budget", 100, 65_536)?;
                }
                "--heap" => {
                    let value = next_value(&mut iter, "--heap")?;
                    heap_profile = parse_heap_profile(&value)?;
                }
                "--heap-objects" => {
                    heap_objects = Some(parse_positive_usize(&next_value(&mut iter, &arg)?, &arg)?);
                }
                "--heap-array-mib" => {
                    heap_arrays = Some(parse_mib(&next_value(&mut iter, &arg)?, &arg)?);
                }
                "--heap-image-mib" => {
                    heap_images = Some(parse_mib(&next_value(&mut iter, &arg)?, &arg)?);
                }
                "--heap-fields" => {
                    heap_fields = Some(parse_positive_usize(&next_value(&mut iter, &arg)?, &arg)?);
                }
                "--jar-mib" => {
                    archive.archive_bytes = parse_mib(&next_value(&mut iter, &arg)?, &arg)?
                }
                "--jar-entry-mib" => {
                    archive.entry_bytes = parse_mib(&next_value(&mut iter, &arg)?, &arg)?
                }
                "--jar-expanded-mib" => {
                    archive.expanded_bytes = parse_mib(&next_value(&mut iter, &arg)?, &arg)?
                }
                "--jar-entries" => {
                    archive.entries = parse_positive_usize(&next_value(&mut iter, &arg)?, &arg)?
                }
                "--save-dir" => {
                    let value = next_value(&mut iter, "--save-dir")?;
                    save_dir = Some(PathBuf::from(value));
                }
                "--no-save" => {
                    no_save = true;
                }
                "--soundfont" => {
                    let value = next_value(&mut iter, "--soundfont")?;
                    soundfont = Some(PathBuf::from(value));
                }
                "--no-audio" => {
                    no_audio = true;
                }
                "--smoke-ticks" => {
                    let value = next_value(&mut iter, "--smoke-ticks")?;
                    smoke_ticks = Some(parse_range_u32(&value, "--smoke-ticks", 1, 100_000)?);
                }
                "--dump-ppm" => {
                    let value = next_value(&mut iter, "--dump-ppm")?;
                    dump_ppm = Some(PathBuf::from(value));
                }
                "--dump-png" => {
                    let value = next_value(&mut iter, "--dump-png")?;
                    dump_png = Some(PathBuf::from(value));
                }
                "--console" => {
                    console = true;
                }
                "--trace" => {
                    let value = next_value(&mut iter, "--trace")?;
                    trace_mask = TraceMask::parse_spec(&value)?;
                }
                "--record" => {
                    let value = next_value(&mut iter, "--record")?;
                    record_path = Some(PathBuf::from(value));
                }
                "--replay" => {
                    let value = next_value(&mut iter, "--replay")?;
                    replay_path = Some(PathBuf::from(value));
                }
                "--log" => log_path = Some(PathBuf::from(next_value(&mut iter, &arg)?)),
                flag if flag.starts_with('-') => {
                    return Err(format!("unknown option '{flag}'\n\n{}", usage()));
                }
                positional => {
                    if jar_path.is_some() {
                        return Err(format!("unexpected extra argument '{positional}'"));
                    }
                    jar_path = Some(PathBuf::from(positional));
                }
            }
        }

        let Some(jar_path) = jar_path else {
            return Err(format!("missing path to .jar file\n\n{}", usage()));
        };
        let defaults = MidletHeapLimits::from(heap_profile);
        let heap = MidletHeapLimits {
            object_records: heap_objects.unwrap_or(defaults.object_records),
            array_bytes: heap_arrays.unwrap_or(defaults.array_bytes),
            image_bytes: heap_images.unwrap_or(defaults.image_bytes),
            instance_field_slots: heap_fields.or(defaults.instance_field_slots),
            ..defaults
        };

        let config = Self {
            jar_path,
            jad_path,
            midlet_number,
            main_class,
            width,
            height,
            scale,
            fps,
            renderer,
            renderer_3d,
            scale_3d,
            filter,
            shader,
            step_budget,
            limits: MidletLimits { archive, heap },
            device_profile,
            save_dir,
            no_save,
            soundfont,
            no_audio,
            smoke_ticks,
            dump_ppm,
            dump_png,
            log_path,
            console,
            trace_mask,
            record_path,
            replay_path,
        };
        config.validate_window_options()?;
        Ok(Some(config))
    }

    fn validate_window_options(&self) -> Result<(), String> {
        if self.scale_3d.is_some() && self.renderer_3d != Renderer::Gpu {
            return Err("--3d-scale requires --3d gpu".to_owned());
        }
        if self.renderer_3d == Renderer::Gpu && !cfg!(feature = "wgpu") {
            return Err("--3d gpu requires a build with --features wgpu".to_owned());
        }
        if self.smoke_ticks.is_some() {
            return Ok(());
        }
        match self.renderer {
            Renderer::Gpu if !cfg!(feature = "wgpu") => {
                Err("GPU windows require a build with --features wgpu".to_owned())
            }
            Renderer::Software if self.filter != Filter::Nearest || self.shader != Shader::None => {
                Err("--filter linear and --shader crt require --renderer gpu".to_owned())
            }
            _ => Ok(()),
        }
    }
}

fn next_value<I: Iterator<Item = String>>(iter: &mut I, flag: &str) -> Result<String, String> {
    iter.next()
        .ok_or_else(|| format!("missing value for {flag}"))
}

fn parse_positive_u16(raw: &str, flag: &str) -> Result<u16, String> {
    let parsed: u16 = raw
        .parse()
        .map_err(|_| format!("invalid integer for {flag}: '{raw}'"))?;
    if parsed == 0 {
        return Err(format!("{flag} must be >= 1"));
    }
    Ok(parsed)
}

pub(crate) fn parse_device_profile(value: &str) -> Result<DeviceProfile, String> {
    match value {
        "k800i" => Ok(DeviceProfile::SonyEricssonK800i),
        "generic" => Ok(DeviceProfile::Generic),
        "nokia-s40" => Ok(DeviceProfile::NokiaS40),
        "nokia-touch" => Ok(DeviceProfile::NokiaTouch),
        "siemens" => Ok(DeviceProfile::Siemens),
        _ => Err(format!(
            "invalid --device '{value}'. Expected k800i, generic, nokia-s40, nokia-touch or siemens"
        )),
    }
}

pub(crate) fn parse_heap_profile(value: &str) -> Result<MidletHeapProfile, String> {
    match value.to_ascii_lowercase().as_str() {
        "legacy" => Ok(MidletHeapProfile::Legacy),
        "expanded" => Ok(MidletHeapProfile::Expanded),
        "large" => Ok(MidletHeapProfile::Large),
        _ => Err(format!(
            "invalid --heap '{value}': expected legacy, expanded, or large"
        )),
    }
}

pub(crate) fn parse_positive_usize(raw: &str, flag: &str) -> Result<usize, String> {
    raw.parse()
        .ok()
        .filter(|&value| value > 0)
        .ok_or_else(|| format!("{flag} must be a positive integer"))
}

pub(crate) fn parse_mib(raw: &str, flag: &str) -> Result<usize, String> {
    parse_positive_usize(raw, flag)?
        .checked_mul(MIB)
        .ok_or_else(|| format!("{flag} is too large"))
}

pub(crate) fn parse_range_u32(raw: &str, flag: &str, min: u32, max: u32) -> Result<u32, String> {
    let parsed: u32 = raw
        .parse()
        .map_err(|_| format!("invalid integer for {flag}: '{raw}'"))?;
    if !(min..=max).contains(&parsed) {
        return Err(format!("{flag} must be between {min} and {max}"));
    }
    Ok(parsed)
}

pub(crate) fn parse_range_usize(
    raw: &str,
    flag: &str,
    min: usize,
    max: usize,
) -> Result<usize, String> {
    let parsed: usize = raw
        .parse()
        .map_err(|_| format!("invalid integer for {flag}: '{raw}'"))?;
    if !(min..=max).contains(&parsed) {
        return Err(format!("{flag} must be between {min} and {max}"));
    }
    Ok(parsed)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_defaults_and_overrides() {
        let cfg = RunConfig::parse([
            "demo.jar".into(),
            "--width".into(),
            "176".into(),
            "--height".into(),
            "208".into(),
            "--scale".into(),
            "3".into(),
            "--class".into(),
            "com.example.DemoMidlet".into(),
            "--heap".into(),
            "expanded".into(),
            "--save-dir".into(),
            "saves/demo".into(),
            "--soundfont".into(),
            "gm.sf2".into(),
            "--smoke-ticks".into(),
            "10".into(),
            "--log".into(),
            "session.log".into(),
        ])
        .unwrap()
        .unwrap();

        assert_eq!(cfg.jar_path, PathBuf::from("demo.jar"));
        assert_eq!(cfg.width, 176);
        assert_eq!(cfg.height, 208);
        assert_eq!(cfg.scale, 3);
        assert_eq!(cfg.main_class.as_deref(), Some("com/example/DemoMidlet"));
        assert_eq!(cfg.limits.heap.profile, MidletHeapProfile::Expanded);
        assert_eq!(cfg.device_profile, DeviceProfile::SonyEricssonK800i);
        let generic = RunConfig::parse(["demo.jar", "--device", "generic"].map(String::from))
            .unwrap()
            .unwrap();
        assert_eq!(generic.device_profile, DeviceProfile::Generic);
        assert_eq!(generic.limits.heap.array_bytes, 32 * MIB);
        assert_eq!(generic.log_path, None);
        assert_eq!(cfg.save_dir, Some(PathBuf::from("saves/demo")));
        assert!(!cfg.no_save);
        assert_eq!(cfg.soundfont, Some(PathBuf::from("gm.sf2")));
        assert!(!cfg.no_audio);
        assert_eq!(cfg.smoke_ticks, Some(10));
        assert_eq!(cfg.log_path, Some(PathBuf::from("session.log")));
    }

    #[test]
    fn help_returns_none() {
        assert!(RunConfig::parse(["--help".into()]).unwrap().is_none());
    }

    #[test]
    fn gpu_window_options_are_opt_in_and_smoke_stays_headless() {
        let parse = |args: &[&str]| RunConfig::parse(args.iter().copied().map(String::from));
        let defaults = parse(&["demo.jar"]).unwrap().unwrap();
        assert_eq!(defaults.renderer, Renderer::Software);
        assert_eq!(defaults.filter, Filter::Nearest);
        assert_eq!(defaults.shader, Shader::None);
        assert!(parse(&["demo.jar", "--filter", "linear"]).is_err());
        assert!(parse(&["demo.jar", "--shader", "crt"]).is_err());
        assert!(parse(&["demo.jar", "--shader", "bloom"]).is_err());
        let window = parse(&[
            "demo.jar",
            "--renderer",
            "gpu",
            "--filter",
            "linear",
            "--shader",
            "crt",
        ]);
        if cfg!(feature = "wgpu") {
            assert_eq!(window.unwrap().unwrap().renderer, Renderer::Gpu);
        } else {
            assert!(window.unwrap_err().contains("--features wgpu"));
        }
        let smoke = parse(&[
            "demo.jar",
            "--renderer",
            "gpu",
            "--filter",
            "linear",
            "--shader",
            "crt",
            "--smoke-ticks",
            "1",
        ])
        .unwrap()
        .unwrap();
        assert_eq!(smoke.smoke_ticks, Some(1));
        assert_eq!(smoke.filter, Filter::Linear);
        assert_eq!(smoke.shader, Shader::Crt);
    }

    #[test]
    fn gpu_3d_selection_is_independent_of_window_and_smoke_options() {
        let parse = |args: &[&str]| RunConfig::parse(args.iter().copied().map(String::from));
        let default = parse(&["demo.jar"]).unwrap().unwrap();
        assert_eq!(default.renderer_3d, Renderer::Software);
        assert_eq!(default.scale_3d, None);
        assert!(parse(&["demo.jar", "--3d-scale", "2"]).is_err());
        assert!(parse(&["demo.jar", "--3d", "gpu", "--3d-scale", "0"]).is_err());
        assert!(parse(&["demo.jar", "--3d", "gpu", "--3d-scale", "4294967296"]).is_err());
        assert!(parse(&["demo.jar", "--3d", "invalid"]).is_err());
        let explicit = parse(&[
            "demo.jar",
            "--smoke-ticks",
            "1",
            "--3d",
            "gpu",
            "--3d-scale",
            "4",
        ]);
        if cfg!(feature = "wgpu") {
            let cfg = explicit.unwrap().unwrap();
            assert_eq!(cfg.renderer, Renderer::Software);
            assert_eq!(cfg.renderer_3d, Renderer::Gpu);
            assert_eq!(cfg.scale_3d, Some(4));
            assert_eq!(cfg.smoke_ticks, Some(1));
        } else {
            assert!(explicit.unwrap_err().contains("--features wgpu"));
        }
    }

    #[test]
    fn host_limits_override_the_selected_preset_independently_of_option_order() {
        let config = RunConfig::parse(
            [
                "game.jar",
                "--heap-objects",
                "52000",
                "--heap",
                "large",
                "--heap-array-mib",
                "12",
                "--heap-image-mib",
                "16",
                "--jar-mib",
                "72",
            ]
            .map(str::to_owned),
        )
        .unwrap()
        .unwrap();
        assert_eq!(config.limits.heap.profile, MidletHeapProfile::Large);
        assert_eq!(config.limits.heap.object_records, 52_000);
        assert_eq!(config.limits.heap.array_bytes, 12 * MIB);
        assert_eq!(config.limits.heap.image_bytes, 16 * MIB);
        assert_eq!(config.limits.archive.archive_bytes, 72 * MIB);
    }

    #[test]
    fn cli_command_parses_sweep_subcommand_and_run_console_options() {
        let sweep_cmd = CliCommand::parse(
            [
                "sweep",
                "roms",
                "-r",
                "-j",
                "4",
                "--ticks",
                "90",
                "--input",
                "20:fire,50:down",
                "--report",
                "out.json",
                "--thumbs",
                "thumbs",
            ]
            .map(str::to_owned),
        )
        .expect("sweep command should parse");
        match sweep_cmd {
            CliCommand::Sweep(cfg) => {
                assert_eq!(cfg.target, PathBuf::from("roms"));
                assert!(cfg.recursive);
                assert_eq!(cfg.jobs, 4);
                assert_eq!(cfg.ticks, 90);
                assert_eq!(cfg.input_macro.steps.len(), 2);
                assert_eq!(cfg.report_path, Some(PathBuf::from("out.json")));
                assert_eq!(cfg.thumbs_dir, Some(PathBuf::from("thumbs")));
            }
            other => panic!("expected Sweep command, got {other:?}"),
        }

        let run_cmd = CliCommand::parse(
            [
                "demo.jar",
                "--console",
                "--trace",
                "exceptions,probes",
                "--record",
                "take1.krec.json",
                "--replay",
                "golden.krec.json",
                "--dump-png",
                "frame.png",
            ]
            .map(str::to_owned),
        )
        .expect("run command should parse");
        match run_cmd {
            CliCommand::Run(cfg) => {
                assert!(cfg.console);
                assert_eq!(
                    cfg.trace_mask,
                    TraceMask::EXCEPTIONS.union(TraceMask::PROBES)
                );
                assert_eq!(cfg.record_path, Some(PathBuf::from("take1.krec.json")));
                assert_eq!(cfg.replay_path, Some(PathBuf::from("golden.krec.json")));
                assert_eq!(cfg.dump_png, Some(PathBuf::from("frame.png")));
            }
            other => panic!("expected Run command, got {other:?}"),
        }

        let audit_cmd =
            CliCommand::parse(["audit", "roms", "-r", "--top", "15"].map(str::to_owned))
                .expect("audit command should parse");
        match audit_cmd {
            CliCommand::Audit(cfg) => {
                assert_eq!(cfg.target, PathBuf::from("roms"));
                assert!(cfg.recursive);
                assert_eq!(cfg.top, 15);
            }
            other => panic!("expected Audit command, got {other:?}"),
        }

        let empty = CliCommand::parse(std::iter::empty::<String>());
        let explicit_ui = CliCommand::parse(["ui", "demo.jar"].map(str::to_owned));
        #[cfg(feature = "gui")]
        {
            assert!(matches!(empty, Ok(CliCommand::Gui(None))));
            assert!(matches!(
                explicit_ui,
                Ok(CliCommand::Gui(Some(ref p))) if p.as_os_str() == "demo.jar"
            ));
        }
        #[cfg(not(feature = "gui"))]
        {
            assert!(empty.is_err());
            assert!(explicit_ui.is_err());
        }
    }
}
