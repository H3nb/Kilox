// SPDX-License-Identifier: GPL-3.0-only
//! Desktop MIDlet package opening, lenient sibling-JAD fallback, and load-error
//! classification shared by CLI, parallel sweep, diagnose, and GUI frontends.

use kilox::archive::{ArchiveLimits, PackageArchive};
use kilox::descriptor::PackageMatchError;
#[cfg(test)]
use kilox::session::MidletRuntime;
use kilox::session::{DeviceProfile, MidletError, MidletLimits, MidletPackageError};
#[cfg(test)]
use kilox::surface::Surface;
use kilox_ffi::{EngineConfig, FfiError, KiloxEngine};

/// Structured load/preparation error pairing a concise grouping signature with
/// the full human-readable diagnostic message.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LoadErrorDetail {
    pub signature: String,
    pub jad_digest: Option<String>,
    pub message: String,
}

/// Parameters required to instantiate a `MidletRuntime` from raw package bytes.
pub struct OpenRuntimeParams<'a> {
    pub jar_bytes: &'a [u8],
    pub jad_bytes: Option<&'a [u8]>,
    pub jar_display_name: &'a str,
    pub midlet_number: u16,
    pub main_class: Option<&'a str>,
    pub width: u32,
    pub height: u32,
    pub limits: MidletLimits,
    pub device_profile: DeviceProfile,
}

/// Opens and configures a `MidletRuntime` without booting guest bytecode yet.
#[cfg(test)]
pub fn open_runtime(params: &OpenRuntimeParams<'_>) -> Result<MidletRuntime, String> {
    // Legacy snapshot and VM instrumentation fixtures need a bare runtime.
    let surface =
        Surface::new(params.width, params.height, 0xff00_0000).map_err(|e| e.to_string())?;
    let mut rt = match params.main_class {
        Some(name) => MidletRuntime::new_with_limits(
            params.jar_bytes,
            name.as_bytes(),
            surface,
            params.limits,
        ),
        None => MidletRuntime::new_from_package_with_limits(
            params.jar_bytes,
            params.jad_bytes,
            params.midlet_number,
            surface,
            params.limits,
        ),
    }
    .map_err(|e| format!("{e:?}"))?;
    rt.set_device_profile(params.device_profile);
    rt.set_aac_playback_supported(true);
    Ok(rt)
}

/// Returns true when a paired sibling `.jad` failed descriptor parsing or
/// JAD-to-JAR matching (e.g., stale `MIDlet-Jar-Size` or duplicate JAD attribute
/// in repacked archives), so retrying standalone JAR loading is safe and useful.
fn should_retry_without_jad(err: &MidletError) -> bool {
    matches!(
        err,
        MidletError::Package(
            MidletPackageError::Descriptor(_)
                | MidletPackageError::Match(
                    PackageMatchError::JarSizeMismatch
                        | PackageMatchError::IdentityMismatch(_)
                        | PackageMatchError::MissingDescriptorAttribute(_)
                        | PackageMatchError::InvalidJarSize
                )
        )
    )
}

/// Prepares an engine, returning both a granular failure
/// signature (for sweep bucketing & AI triage) and the full error message.
pub fn open_runtime_detailed(
    params: &OpenRuntimeParams<'_>,
) -> Result<(KiloxEngine, Option<String>), LoadErrorDetail> {
    let mut effective_jad = params.jad_bytes.filter(|_| params.main_class.is_none());
    let prepare = |jad| {
        let mut config = EngineConfig::default();
        config.limits = params.limits;
        config.device_profile = params.device_profile;
        match params.main_class {
            Some(name) => KiloxEngine::prepare_runtime_for_class(
                params.jar_bytes,
                name.as_bytes(),
                params.width,
                params.height,
                config,
            ),
            None => KiloxEngine::prepare_runtime(
                params.jar_bytes,
                jad,
                params.midlet_number,
                params.width,
                params.height,
                config,
            ),
        }
    };
    let mut result = prepare(effective_jad);
    if effective_jad.is_some()
        && matches!(&result,Err(FfiError::Midlet(e)) if should_retry_without_jad(e))
    {
        effective_jad = None;
        result = prepare(None);
    }
    let engine = result.map_err(|failure| {
        let err = match failure {
            FfiError::Midlet(err) => err,
            FfiError::Surface(err) => {
                return LoadErrorDetail {
                    signature: "InvalidDimensions".into(),
                    jad_digest: None,
                    message: format!("invalid logical screen dimensions: {err}"),
                }
            }
            other => {
                return LoadErrorDetail {
                    signature: format!("{:?}", other.kind()),
                    jad_digest: None,
                    message: other.to_string(),
                }
            }
        };
        let prepare_detail = matches!(
            err,
            MidletError::Session(
                kilox::session::SessionError::Program(_)
                    | kilox::session::SessionError::Scheduler(_)
            )
        )
        .then(kilox::execution::last_prepare_error_detail)
        .flatten();
        let signature = classify_load_error(&err, prepare_detail.as_deref());
        let message = format_load_error(
            &err,
            prepare_detail.as_deref(),
            params.jar_bytes,
            params.jar_display_name,
            params.main_class.is_some(),
            params.limits.archive,
        );
        LoadErrorDetail {
            signature,
            message,
            jad_digest: effective_jad.map(crate::save::content_digest),
        }
    })?;
    Ok((engine, effective_jad.map(crate::save::content_digest)))
}

/// Classifies a package/preparation `MidletError` into a compact, actionable
/// grouping signature (preserving exact missing class/method/opcode details).
pub fn classify_load_error(err: &MidletError, prepare_detail: Option<&str>) -> String {
    if let Some(detail) = prepare_detail.map(str::trim).filter(|s| !s.is_empty()) {
        let first_line = detail.lines().next().unwrap_or(detail);
        let short = truncate_chars(first_line, 140);
        return format!("Prepare: {short}");
    }
    truncate_chars(&format!("{err:?}"), 140)
}

pub(crate) fn truncate_chars(s: &str, max_chars: usize) -> String {
    if s.chars().count() <= max_chars {
        s.to_owned()
    } else {
        let mut out: String = s.chars().take(max_chars).collect();
        out.push_str("...");
        out
    }
}

fn format_load_error(
    err: &MidletError,
    prepare_detail: Option<&str>,
    jar_bytes: &[u8],
    jar_display_name: &str,
    has_explicit_class: bool,
    archive_limits: ArchiveLimits,
) -> String {
    let mut msg = format!("Could not load '{jar_display_name}': {err:?}");
    if let Some(detail) = prepare_detail {
        msg.push_str(&format!("\nDetail: {detail}"));
    }
    if !has_explicit_class && matches!(err, MidletError::Package(_)) {
        if let Ok(archive) = PackageArchive::open_with_limits(jar_bytes, archive_limits) {
            let classes: Vec<&str> = archive
                .names()
                .filter(|name| name.ends_with(".class"))
                .take(8)
                .collect();
            if !classes.is_empty() {
                msg.push_str(&format!(
                    "\nHint: if this JAR has no MIDlet-1 manifest entry, pass --class <ClassName>.\n      Classes found in archive: {}",
                    classes.join(", ")
                ));
            }
        }
    }
    msg
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::PathBuf;

    fn fixture_jar(name: &str) -> Vec<u8> {
        let path = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
            .join("..")
            .join("..")
            .join("tests")
            .join("fixtures")
            .join(name);
        std::fs::read(path).expect("fixture JAR exists")
    }

    #[test]
    fn mismatched_or_duplicate_sibling_jad_falls_back_to_standalone_jar() {
        let jar = fixture_jar("canvas-size-dispatch-48_0.jar");
        let stale_jad = b"MIDlet-Name: Wrong\nMIDlet-Vendor: Wrong\nMIDlet-Version: 1.0\nMIDlet-Jar-URL: a.jar\nMIDlet-Jar-Size: 1\n";
        let dup_jad = b"MIDlet-Name: A\nMIDlet-Name: B\n";

        for bad_jad in [stale_jad.as_slice(), dup_jad.as_slice()] {
            let runtime = open_runtime_detailed(&OpenRuntimeParams {
                jar_bytes: &jar,
                jad_bytes: Some(bad_jad),
                jar_display_name: "canvas-scene-45_3.jar",
                midlet_number: 1,
                main_class: None,
                width: 240,
                height: 320,
                limits: MidletLimits::frontend_defaults(),
                device_profile: DeviceProfile::SonyEricssonK800i,
            });
            assert!(
                runtime.is_ok(),
                "expected fallback to standalone JAR when sibling JAD fails: {:?}",
                runtime.err()
            );
        }
    }
}
