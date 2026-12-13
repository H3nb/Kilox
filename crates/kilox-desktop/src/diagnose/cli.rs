// SPDX-License-Identifier: GPL-3.0-only

use std::path::PathBuf;

use kilox::execution::TraceMask;
use kilox::session::{DeviceProfile, MidletHeapLimits, MidletLimits};

use crate::config::{
    parse_device_profile, parse_heap_profile, parse_mib, parse_positive_usize, parse_range_u32,
    parse_range_usize, DEFAULT_FPS, DEFAULT_HEIGHT, DEFAULT_STEP_BUDGET, DEFAULT_WIDTH,
    MAX_STEP_BUDGET,
};
use crate::replay::InputRecording;
use crate::sweep::macro_script::InputMacro;

const DEFAULT_DIAGNOSE_TICKS: u32 = 180;
const DEFAULT_DIAGNOSE_TIMEOUT_MS: u64 = 20_000;

#[derive(Debug, Clone)]
pub struct DiagnoseConfig {
    pub jar_path: PathBuf,
    pub jad_path: Option<PathBuf>,
    pub midlet_number: u16,
    pub main_class: Option<String>,
    pub ticks: u32,
    pub fps: u32,
    pub width: u32,
    pub height: u32,
    pub step_budget: usize,
    pub timeout_ms: u64,
    pub device_profile: DeviceProfile,
    pub limits: MidletLimits,
    pub input_macro: InputMacro,
    pub replay: Option<InputRecording>,
    pub frames_at: Vec<u32>,
    pub out_dir: Option<PathBuf>,
    pub json_stdout: bool,
    pub trace_mask: TraceMask,
}

pub fn diagnose_usage() -> &'static str {
    "Usage: kilox-desktop diagnose <path/to/app.jar> [options]\n\
     \n\
     Run a single-command deep triage (static API audit, fault trace, hang/deadlock\n\
     classifier, multi-tick checkpoints, and PNG contact sheet) for AI & dev debugging.\n\
     \n\
     Options:\n\
       --jad <path>           Optional JAD descriptor (auto-pairs sibling .jad if present)\n\
       --midlet <N>           1-based MIDlet-N entry (default: 1)\n\
       --class <Name>         Launch a MIDlet class directly without manifest MIDlet-N\n\
       --ticks <N>            Headless ticks to execute 1..=100000 (default: 180)\n\
       --fps <hz>             Simulated frame rate 1..=120 (default: 60)\n\
       --width <px>           Logical screen width 1..=1024 (default: 240)\n\
       --height <px>          Logical screen height 1..=1024 (default: 320)\n\
       --budget <steps>       Max VM steps per tick 100..=1000000 (default: 250000)\n\
       --timeout-ms <ms>      Wall-clock timeout in ms (default: 20000)\n\
       --device <profile>     k800i | generic | nokia-s40 | nokia-touch | siemens (default: k800i)\n\
       --input <macro>        Scripted input schedule, e.g. '30:fire,60:down,90:soft1'\n\
       --replay <path>        Replay .krec.json using its initial clock and tick count\n\
       --frames-at <list>     Comma-separated ticks to capture (default: 1,30,60,120,180)\n\
       --out-dir <dir>        Write diagnosis.json, frame_NNNN.png, and contact_sheet.png\n\
       --json                 Print full JSON diagnosis to stdout\n\
       --trace <cats>         VM trace mask (default: all; use 'none' to disable)\n\
       --heap <profile>       legacy | expanded | large (default: large)\n\
       --jar-mib <N>          JAR input size limit in MiB (default: 64)\n\
       -h, --help             Show this help message"
}

pub fn parse_diagnose_config<I>(args: I) -> Result<Option<DiagnoseConfig>, String>
where
    I: IntoIterator<Item = String>,
{
    let mut iter = args.into_iter();
    let mut jar_path: Option<PathBuf> = None;
    let mut jad_path: Option<PathBuf> = None;
    let mut midlet_number = 1u16;
    let mut main_class: Option<String> = None;
    let mut ticks = DEFAULT_DIAGNOSE_TICKS;
    let mut ticks_explicit = false;
    let mut fps = None;
    let mut width = None;
    let mut height = None;
    let mut step_budget = None;
    let mut timeout_ms = DEFAULT_DIAGNOSE_TIMEOUT_MS;
    let mut device_profile = DeviceProfile::SonyEricssonK800i;
    let defaults = MidletLimits::frontend_defaults();
    let mut heap_profile = defaults.heap.profile;
    let mut archive = defaults.archive;
    let mut input_macro = InputMacro::default();
    let mut replay_path: Option<PathBuf> = None;
    let mut frames_at: Option<Vec<u32>> = None;
    let mut out_dir: Option<PathBuf> = None;
    let mut json_stdout = false;
    let mut trace_mask = TraceMask::ALL;

    while let Some(arg) = iter.next() {
        match arg.as_str() {
            "-h" | "--help" => return Ok(None),
            "--jad" => jad_path = Some(PathBuf::from(next_value(&mut iter, "--jad")?)),
            "--midlet" => {
                let raw = next_value(&mut iter, "--midlet")?;
                midlet_number = raw
                    .parse::<u16>()
                    .ok()
                    .filter(|&n| n >= 1)
                    .ok_or_else(|| format!("--midlet must be >= 1 (got '{raw}')"))?;
            }
            "--class" => {
                main_class = Some(next_value(&mut iter, "--class")?.replace('.', "/"));
            }
            "--ticks" => {
                ticks = parse_range_u32(&next_value(&mut iter, &arg)?, &arg, 1, 100_000)?;
                ticks_explicit = true;
            }
            "--fps" => {
                fps = Some(parse_range_u32(
                    &next_value(&mut iter, &arg)?,
                    &arg,
                    1,
                    120,
                )?)
            }
            "--width" => {
                width = Some(parse_range_u32(
                    &next_value(&mut iter, &arg)?,
                    &arg,
                    1,
                    1024,
                )?)
            }
            "--height" => {
                height = Some(parse_range_u32(
                    &next_value(&mut iter, &arg)?,
                    &arg,
                    1,
                    1024,
                )?)
            }
            "--budget" => {
                step_budget = Some(parse_range_usize(
                    &next_value(&mut iter, &arg)?,
                    &arg,
                    100,
                    MAX_STEP_BUDGET,
                )?)
            }
            "--timeout-ms" => {
                let raw = next_value(&mut iter, &arg)?;
                timeout_ms = raw
                    .parse::<u64>()
                    .ok()
                    .filter(|&ms| ms >= 50)
                    .ok_or_else(|| format!("--timeout-ms must be >= 50 (got '{raw}')"))?;
            }
            "--device" => device_profile = parse_device_profile(&next_value(&mut iter, &arg)?)?,
            "--input" => {
                let raw = next_value(&mut iter, &arg)?;
                input_macro = InputMacro::parse(&raw)?;
            }
            "--replay" => {
                replay_path = Some(PathBuf::from(next_value(&mut iter, &arg)?));
            }
            "--frames-at" => {
                let raw = next_value(&mut iter, &arg)?;
                let mut parsed = Vec::new();
                for part in raw.split(',') {
                    let trimmed = part.trim();
                    if trimmed.is_empty() {
                        continue;
                    }
                    let t: u32 = trimmed
                        .parse()
                        .map_err(|_| format!("invalid tick '{trimmed}' in --frames-at"))?;
                    parsed.push(t);
                }
                parsed.sort_unstable();
                parsed.dedup();
                frames_at = Some(parsed);
            }
            "--out-dir" => out_dir = Some(PathBuf::from(next_value(&mut iter, &arg)?)),
            "--json" => json_stdout = true,
            "--trace" => trace_mask = TraceMask::parse_spec(&next_value(&mut iter, &arg)?)?,
            "--heap" => heap_profile = parse_heap_profile(&next_value(&mut iter, &arg)?)?,
            "--jar-mib" => archive.archive_bytes = parse_mib(&next_value(&mut iter, &arg)?, &arg)?,
            "--jar-entries" => {
                archive.entries = parse_positive_usize(&next_value(&mut iter, &arg)?, &arg)?
            }
            flag if flag.starts_with('-') => {
                return Err(format!(
                    "unknown diagnose option '{flag}'\n\n{}",
                    diagnose_usage()
                ));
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
        return Err(format!("missing path to .jar file\n\n{}", diagnose_usage()));
    };

    if jad_path.is_none() {
        let candidate = jar_path.with_extension("jad");
        if candidate.is_file() {
            jad_path = Some(candidate);
        }
    }

    let replay = replay_path
        .as_deref()
        .map(InputRecording::load)
        .transpose()?;
    if let Some(rec) = &replay {
        if !input_macro.steps.is_empty() {
            return Err("--input conflicts with --replay".to_owned());
        }
        if !ticks_explicit {
            if rec.total_ticks > 100_000 {
                return Err("replay exceeds diagnose tick limit".to_owned());
            }
            ticks = rec.total_ticks;
        }
    }

    let defaults = replay.as_ref().filter(|r| r.schema_version > 1);
    let width = width.unwrap_or_else(|| defaults.map_or(DEFAULT_WIDTH, |r| r.width));
    let height = height.unwrap_or_else(|| defaults.map_or(DEFAULT_HEIGHT, |r| r.height));
    let fps = fps.unwrap_or_else(|| defaults.map_or(DEFAULT_FPS, |r| r.fps));
    let step_budget = step_budget.unwrap_or_else(|| {
        defaults
            .and_then(|r| r.initial.as_ref())
            .map_or(DEFAULT_STEP_BUDGET, |s| s.step_budget)
    });
    if width > 1024 || height > 1024 || fps > 120 || !(100..=MAX_STEP_BUDGET).contains(&step_budget)
    {
        return Err("replay exceeds diagnose configuration limits".to_owned());
    }
    let frames_at = frames_at.unwrap_or_else(|| {
        let mut defaults: Vec<u32> = [1, 30, 60, 120, ticks]
            .into_iter()
            .filter(|&t| t >= 1 && t <= ticks)
            .collect();
        defaults.sort_unstable();
        defaults.dedup();
        defaults
    });

    let heap = MidletHeapLimits::from(heap_profile);
    Ok(Some(DiagnoseConfig {
        jar_path,
        jad_path,
        midlet_number,
        main_class,
        ticks,
        fps,
        width,
        height,
        step_budget,
        timeout_ms,
        device_profile,
        limits: MidletLimits {
            archive,
            heap,
            ..MidletLimits::frontend_defaults()
        },
        input_macro,
        replay,
        frames_at,
        out_dir,
        json_stdout,
        trace_mask,
    }))
}

fn next_value<I: Iterator<Item = String>>(iter: &mut I, flag: &str) -> Result<String, String> {
    iter.next()
        .ok_or_else(|| format!("missing value for {flag}"))
}
