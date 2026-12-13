// SPDX-License-Identifier: GPL-3.0-only
//! Command-line parser for `kilox-desktop sweep`.

use std::path::PathBuf;
use std::thread;

use kilox::session::{DeviceProfile, MidletHeapLimits, MidletLimits};

use crate::config::{
    parse_device_profile, parse_heap_profile, parse_mib, parse_positive_usize, parse_range_u32,
    parse_range_usize, DEFAULT_FPS, DEFAULT_HEIGHT, DEFAULT_STEP_BUDGET, DEFAULT_WIDTH,
    MAX_STEP_BUDGET,
};

use super::macro_script::InputMacro;
use super::{SweepConfig, DEFAULT_SWEEP_TICKS, DEFAULT_SWEEP_TIMEOUT_MS};

pub fn sweep_usage() -> &'static str {
    "Usage: kilox-desktop sweep <jar-or-dir> [options]\n\
     \n\
     Run multiple MIDlet JARs headless in parallel and classify outcomes.\n\
     \n\
     Options:\n\
       -r, --recursive        Scan subdirectories for .jar files\n\
       --filter <substr>      Only include JAR paths containing <substr> (case-insensitive)\n\
       -j, --jobs <N>         Worker threads 1..=64 (default: CPU core count)\n\
       --ticks <N>            Headless ticks per JAR 1..=100000 (default: 120)\n\
       --clock-ms <N>         Initial Unix time in ms for all entries (default: host clock)\n\
       --fps <hz>             Simulated frame rate 1..=120 (default: 60)\n\
       --width <px>           Logical screen width 1..=1024 (default: 240)\n\
       --height <px>          Logical screen height 1..=1024 (default: 320)\n\
       --budget <steps>       Max VM steps per tick 100..=1000000 (default: 250000)\n\
       --timeout-ms <ms>      Wall-clock timeout per JAR in ms (default: 15000)\n\
       --device <profile>     k800i | generic | nokia-s40 | nokia-touch | siemens (default: k800i)\n\
       --input <macro>        Scripted input schedule, e.g. '30:fire,60:down,90:soft1'\n\
       --report <path.json>   Write full machine-readable JSON sweep report\n\
       --diff <base.json>     Compare results against a previous JSON sweep report\n\
       --diff-images <dir>    Write Before|After|Diff PNGs for visual changes vs --diff\n\
       --thumbs <dir>         Save final PNG thumbnails for each completed JAR\n\
       --heap <profile>       legacy | expanded | large (default: large)\n\
       --heap-objects <N>     Override simultaneous heap object records\n\
       --heap-array-mib <N>   Override aggregate array payload budget\n\
       --heap-image-mib <N>   Override decoded image payload budget\n\
       --heap-fields <N>      Override aggregate user-instance field slots\n\
       --jar-mib <N>          JAR input size limit in MiB (default: 64)\n\
       --jar-entry-mib <N>    Per-entry expanded limit in MiB (default: 16)\n\
       --jar-expanded-mib <N> Total expanded limit in MiB (default: 256)\n\
       --jar-entries <N>      Maximum ZIP entries (default: 4096)\n\
       -h, --help             Show this help message"
}

pub fn parse_sweep_config<I>(args: I) -> Result<Option<SweepConfig>, String>
where
    I: IntoIterator<Item = String>,
{
    let mut iter = args.into_iter();
    let mut target: Option<PathBuf> = None;
    let mut recursive = false;
    let mut filter: Option<String> = None;
    let default_jobs = thread::available_parallelism()
        .map(usize::from)
        .unwrap_or(4)
        .clamp(1, 64);
    let mut jobs = default_jobs;
    let mut ticks = DEFAULT_SWEEP_TICKS;
    let mut clock_ms = None;
    let mut fps = DEFAULT_FPS;
    let mut width = DEFAULT_WIDTH;
    let mut height = DEFAULT_HEIGHT;
    let mut step_budget = DEFAULT_STEP_BUDGET;
    let mut timeout_ms = DEFAULT_SWEEP_TIMEOUT_MS;
    let mut device_profile = DeviceProfile::SonyEricssonK800i;
    let defaults = MidletLimits::frontend_defaults();
    let mut heap_profile = defaults.heap.profile;
    let mut heap_objects = None;
    let mut heap_arrays = None;
    let mut heap_images = None;
    let mut heap_fields = None;
    let mut archive = defaults.archive;
    let mut input_macro_spec: Option<String> = None;
    let mut input_macro = InputMacro::default();
    let mut report_path: Option<PathBuf> = None;
    let mut diff_path: Option<PathBuf> = None;
    let mut diff_images_dir: Option<PathBuf> = None;
    let mut thumbs_dir: Option<PathBuf> = None;

    while let Some(arg) = iter.next() {
        match arg.as_str() {
            "-h" | "--help" => return Ok(None),
            "-r" | "--recursive" => recursive = true,
            "--filter" => filter = Some(next_value(&mut iter, "--filter")?),
            "-j" | "--jobs" => {
                let raw = next_value(&mut iter, &arg)?;
                jobs = parse_range_usize(&raw, &arg, 1, 64)?;
            }
            "--ticks" => {
                let raw = next_value(&mut iter, "--ticks")?;
                ticks = parse_range_u32(&raw, "--ticks", 1, 100_000)?;
            }
            "--clock-ms" => {
                clock_ms = Some(
                    next_value(&mut iter, &arg)?
                        .parse::<i64>()
                        .map_err(|_| "invalid --clock-ms")?,
                )
            }
            "--fps" => {
                let raw = next_value(&mut iter, "--fps")?;
                fps = parse_range_u32(&raw, "--fps", 1, 120)?;
            }
            "--width" => {
                let raw = next_value(&mut iter, "--width")?;
                width = parse_range_u32(&raw, "--width", 1, 1024)?;
            }
            "--height" => {
                let raw = next_value(&mut iter, "--height")?;
                height = parse_range_u32(&raw, "--height", 1, 1024)?;
            }
            "--budget" => {
                let raw = next_value(&mut iter, "--budget")?;
                step_budget = parse_range_usize(&raw, "--budget", 100, MAX_STEP_BUDGET)?;
            }
            "--timeout-ms" => {
                let raw = next_value(&mut iter, "--timeout-ms")?;
                timeout_ms = raw
                    .parse::<u64>()
                    .ok()
                    .filter(|&ms| ms >= 50)
                    .ok_or_else(|| {
                        format!("--timeout-ms must be an integer >= 50 (got '{raw}')")
                    })?;
            }
            "--device" => {
                let raw = next_value(&mut iter, "--device")?;
                device_profile = parse_device_profile(&raw)?;
            }
            "--input" => {
                let raw = next_value(&mut iter, "--input")?;
                input_macro = InputMacro::parse(&raw)?;
                input_macro_spec = Some(raw);
            }
            "--report" => report_path = Some(PathBuf::from(next_value(&mut iter, "--report")?)),
            "--diff" => diff_path = Some(PathBuf::from(next_value(&mut iter, "--diff")?)),
            "--diff-images" => {
                diff_images_dir = Some(PathBuf::from(next_value(&mut iter, "--diff-images")?))
            }
            "--thumbs" => thumbs_dir = Some(PathBuf::from(next_value(&mut iter, "--thumbs")?)),
            "--heap" => heap_profile = parse_heap_profile(&next_value(&mut iter, "--heap")?)?,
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
            "--jar-mib" => archive.archive_bytes = parse_mib(&next_value(&mut iter, &arg)?, &arg)?,
            "--jar-entry-mib" => {
                archive.entry_bytes = parse_mib(&next_value(&mut iter, &arg)?, &arg)?
            }
            "--jar-expanded-mib" => {
                archive.expanded_bytes = parse_mib(&next_value(&mut iter, &arg)?, &arg)?
            }
            "--jar-entries" => {
                archive.entries = parse_positive_usize(&next_value(&mut iter, &arg)?, &arg)?
            }
            flag if flag.starts_with('-') => {
                return Err(format!(
                    "unknown sweep option '{flag}'\n\n{}",
                    sweep_usage()
                ));
            }
            positional => {
                if target.is_some() {
                    return Err(format!("unexpected extra argument '{positional}'"));
                }
                target = Some(PathBuf::from(positional));
            }
        }
    }

    let Some(target) = target else {
        return Err(format!(
            "missing target JAR or directory\n\n{}",
            sweep_usage()
        ));
    };

    let heap_defaults = MidletHeapLimits::from(heap_profile);
    let heap = MidletHeapLimits {
        object_records: heap_objects.unwrap_or(heap_defaults.object_records),
        array_bytes: heap_arrays.unwrap_or(heap_defaults.array_bytes),
        image_bytes: heap_images.unwrap_or(heap_defaults.image_bytes),
        instance_field_slots: heap_fields.or(heap_defaults.instance_field_slots),
        ..heap_defaults
    };

    Ok(Some(SweepConfig {
        target,
        clock_ms: clock_ms.unwrap_or_else(crate::session::host_clock_ms),
        recursive,
        filter,
        jobs,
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
        input_macro_spec,
        input_macro,
        report_path,
        diff_path,
        diff_images_dir,
        thumbs_dir,
    }))
}

fn next_value<I: Iterator<Item = String>>(iter: &mut I, flag: &str) -> Result<String, String> {
    iter.next()
        .ok_or_else(|| format!("missing value for {flag}"))
}
