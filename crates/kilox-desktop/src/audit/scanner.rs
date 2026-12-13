// SPDX-License-Identifier: GPL-3.0-only
//! Clean-room static API coverage matrix (`kilox-desktop audit <jar-or-dir>`).
//!
//! Scans JVM constant-pool `CONSTANT_Class` entries across one JAR or an entire
//! game library without executing or decompiling bytecode, comparing every
//! external class reference against Kilox's live built-in VM + classlib class
//! inventory (`supported_standard_classes`).

use std::collections::{BTreeMap, BTreeSet};
use std::fmt::Write as _;
use std::fs;
use std::path::PathBuf;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::thread;
use std::time::Instant;

use kilox::archive::{ArchiveLimits, PackageArchive};
use kilox::classfile::{parse_class, Constant};
use kilox::execution::supported_standard_classes;
use kilox::midp_classlib_bundles;
use kilox::session::MidletLimits;
use serde::{Deserialize, Serialize};

use crate::config::{parse_mib, parse_positive_usize};
use crate::session::read_jar_bounded;
use crate::sweep::{discover_jars, DiscoveredJar};

const DEFAULT_TOP_ROWS: usize = 25;
const MAX_EXAMPLE_JARS: usize = 5;

const API_NAMESPACE_PREFIXES: &[(&str, &str)] = &[
    ("javax/microedition/m3g/", "jsr184_m3g"),
    ("javax/microedition/khronos/opengles/", "jsr239_gles"),
    ("javax/microedition/khronos/egl/", "jsr239_egl"),
    ("com/mascotcapsule/micro3d/", "mascot_capsule_v3"),
    ("com/nokia/mid/ui/", "nokia_ui"),
    ("com/nokia/mid/sound/", "nokia_sound"),
    ("com/nokia/mid/m3d/", "nokia_m3d"),
    ("com/siemens/mp/", "siemens_mp"),
    ("com/sonyericsson/", "sony_ericsson"),
    ("com/motorola/", "motorola"),
    ("com/samsung/util/", "samsung_util"),
    ("com/vodafone/", "vodafone"),
    ("javax/microedition/media/", "jsr135_mmapi"),
    ("javax/microedition/lcdui/game/", "midp2_game_api"),
    ("javax/microedition/rms/", "midp_rms"),
    ("javax/microedition/io/HttpConnection", "midp_http"),
    ("javax/microedition/io/HttpsConnection", "midp_https"),
    ("javax/microedition/io/SocketConnection", "midp_socket"),
    ("javax/microedition/io/file/", "jsr75_file_connection"),
    ("javax/microedition/pim/", "jsr75_pim"),
    ("javax/bluetooth/", "jsr82_bluetooth"),
    ("javax/obex/", "jsr82_obex"),
    ("javax/wireless/messaging/", "jsr120_wma"),
    ("javax/microedition/location/", "jsr179_location"),
    ("javax/microedition/content/", "jsr211_chapi"),
    ("javax/microedition/m2g/", "jsr226_svg"),
    ("javax/microedition/sensor/", "jsr256_sensor"),
    ("javax/microedition/amms/", "jsr234_amms"),
    ("javax/microedition/global/", "jsr238_mia"),
    ("java/nio/", "java_nio"),
];

#[derive(Debug, Clone)]
pub struct AuditConfig {
    pub target: PathBuf,
    pub recursive: bool,
    pub filter: Option<String>,
    pub jobs: usize,
    pub top: usize,
    pub json_path: Option<PathBuf>,
    pub json_stdout: bool,
    pub archive_limits: ArchiveLimits,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum JarCoverageStatus {
    Full,
    Partial,
    ParseError,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct JarAuditEntry {
    pub relative_path: String,
    pub midlet_name: Option<String>,
    pub class_count: usize,
    pub parse_errors: usize,
    /// Coverage only describes the class symbols that could be read.
    #[serde(default)]
    pub incomplete_scan: bool,
    pub status: JarCoverageStatus,
    pub detected_apis: Vec<String>,
    pub missing_classes: Vec<String>,
    pub error_note: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ApiUsageRow {
    pub api: String,
    pub jar_count: usize,
    pub percent: f32,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct MissingPackageRow {
    pub package: String,
    pub jar_count: usize,
    pub percent: f32,
    pub example_classes: Vec<String>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct MissingClassRow {
    pub class_name: String,
    pub jar_count: usize,
    pub percent: f32,
    pub example_jars: Vec<String>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct CoverageMatrixReport {
    pub schema_version: u32,
    pub target: String,
    pub elapsed_ms: u64,
    pub supported_class_count: usize,
    pub total_jars: usize,
    pub full_coverage_jars: usize,
    pub partial_coverage_jars: usize,
    pub parse_error_jars: usize,
    pub api_usage: Vec<ApiUsageRow>,
    pub missing_packages: Vec<MissingPackageRow>,
    pub missing_classes: Vec<MissingClassRow>,
    #[serde(deserialize_with = "read_jar_entries")]
    pub jars: Vec<JarAuditEntry>,
}

fn read_jar_entries<'de, D: serde::Deserializer<'de>>(
    deserializer: D,
) -> Result<Vec<JarAuditEntry>, D::Error> {
    let mut entries = Vec::<JarAuditEntry>::deserialize(deserializer)?;
    // Older schema-1 reports carried only the counts and coverage status.
    for entry in &mut entries {
        entry.incomplete_scan |=
            entry.parse_errors != 0 || entry.status == JarCoverageStatus::ParseError;
    }
    Ok(entries)
}

pub fn audit_usage() -> &'static str {
    "Usage: kilox-desktop audit <jar-or-dir> [options]\n\
     \n\
     Perform a clean-room static constant-pool API coverage scan across one JAR\n\
     or an entire game library against Kilox's live VM + classlib inventory.\n\
     \n\
     Options:\n\
       -r, --recursive        Recurse into subdirectories when target is a folder\n\
       --filter <substr>      Only scan JARs whose relative path contains <substr>\n\
       -j, --jobs <N>         Parallel worker threads (default: CPU core count)\n\
       --top <N>              Maximum rows in summary tables (default: 25)\n\
       --json [path]          Print JSON to stdout, or write to <path> if given\n\
       --out <path>           Write full JSON coverage matrix to <path>\n\
       --jar-mib <N>          JAR input size limit in MiB (default: 64)\n\
       -h, --help             Show this help message"
}

pub fn parse_audit_config<I>(args: I) -> Result<Option<AuditConfig>, String>
where
    I: IntoIterator<Item = String>,
{
    let mut iter = args.into_iter().peekable();
    let mut target: Option<PathBuf> = None;
    let mut recursive = false;
    let mut filter: Option<String> = None;
    let mut jobs = thread::available_parallelism()
        .map(|n| n.get())
        .unwrap_or(1);
    let mut top = DEFAULT_TOP_ROWS;
    let mut json_path: Option<PathBuf> = None;
    let mut json_stdout = false;
    let mut archive_limits = MidletLimits::frontend_defaults().archive;

    while let Some(arg) = iter.next() {
        match arg.as_str() {
            "-h" | "--help" => return Ok(None),
            "-r" | "--recursive" => recursive = true,
            "--filter" => filter = Some(next_value(&mut iter, "--filter")?),
            "-j" | "--jobs" => {
                jobs = parse_positive_usize(&next_value(&mut iter, &arg)?, &arg)?;
            }
            "--top" => top = parse_positive_usize(&next_value(&mut iter, "--top")?, "--top")?,
            "--out" => json_path = Some(PathBuf::from(next_value(&mut iter, "--out")?)),
            "--json" => {
                if let Some(next) = iter.peek() {
                    if !next.starts_with('-') && target.is_some() {
                        json_path = Some(PathBuf::from(iter.next().unwrap_or_default()));
                        continue;
                    }
                }
                json_stdout = true;
            }
            "--jar-mib" => {
                archive_limits.archive_bytes =
                    parse_mib(&next_value(&mut iter, "--jar-mib")?, "--jar-mib")?;
            }
            flag if flag.starts_with('-') => {
                return Err(format!(
                    "unknown audit option '{flag}'\n\n{}",
                    audit_usage()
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
            "missing target .jar or directory\n\n{}",
            audit_usage()
        ));
    };

    Ok(Some(AuditConfig {
        target,
        recursive,
        filter,
        jobs,
        top,
        json_path,
        json_stdout,
        archive_limits,
    }))
}

/// Runs a static constant-pool API coverage scan across all discovered JARs.
pub fn run_audit(config: &AuditConfig) -> Result<CoverageMatrixReport, String> {
    let started = Instant::now();
    let discovered = discover_jars(&config.target, config.recursive, config.filter.as_deref())?;
    let supported = supported_standard_classes(&midp_classlib_bundles())
        .map_err(|error| format!("Unable to enumerate standard VM classes: {error:?}"))?;

    let worker_count = config.jobs.max(1).min(discovered.len().max(1));
    let mut indexed_results: Vec<(usize, JarAuditEntry)> = if worker_count <= 1 {
        discovered
            .iter()
            .enumerate()
            .map(|(idx, jar)| (idx, scan_single_jar(jar, config.archive_limits, &supported)))
            .collect()
    } else {
        let next_idx = AtomicUsize::new(0);
        let limits = config.archive_limits;
        thread::scope(|scope| {
            let mut handles = Vec::with_capacity(worker_count);
            for _ in 0..worker_count {
                let next_idx = &next_idx;
                let discovered = &discovered;
                let supported = &supported;
                handles.push(scope.spawn(move || {
                    let mut local = Vec::new();
                    loop {
                        let idx = next_idx.fetch_add(1, Ordering::Relaxed);
                        if idx >= discovered.len() {
                            break;
                        }
                        local.push((idx, scan_single_jar(&discovered[idx], limits, supported)));
                    }
                    local
                }));
            }
            let mut all = Vec::with_capacity(discovered.len());
            for handle in handles {
                if let Ok(chunk) = handle.join() {
                    all.extend(chunk);
                }
            }
            all
        })
    };
    indexed_results.sort_by_key(|(idx, _)| *idx);

    let mut jars = Vec::with_capacity(indexed_results.len());
    let mut full_coverage_jars = 0usize;
    let mut partial_coverage_jars = 0usize;
    let mut parse_error_jars = 0usize;

    let mut api_counts: BTreeMap<String, usize> = BTreeMap::new();
    let mut missing_class_jars: BTreeMap<String, Vec<String>> = BTreeMap::new();
    let mut missing_pkg_jars: BTreeMap<String, BTreeSet<String>> = BTreeMap::new();
    let mut missing_pkg_classes: BTreeMap<String, BTreeSet<String>> = BTreeMap::new();

    for (_, entry) in indexed_results {
        match entry.status {
            JarCoverageStatus::Full => full_coverage_jars += 1,
            JarCoverageStatus::Partial => partial_coverage_jars += 1,
            JarCoverageStatus::ParseError => parse_error_jars += 1,
        }
        for api in &entry.detected_apis {
            *api_counts.entry(api.clone()).or_insert(0) += 1;
        }
        for cls in &entry.missing_classes {
            missing_class_jars
                .entry(cls.clone())
                .or_default()
                .push(entry.relative_path.clone());
            let pkg = package_of(cls);
            missing_pkg_jars
                .entry(pkg.clone())
                .or_default()
                .insert(entry.relative_path.clone());
            missing_pkg_classes
                .entry(pkg)
                .or_default()
                .insert(cls.clone());
        }
        jars.push(entry);
    }

    let total_jars = jars.len();
    let denom = total_jars.max(1) as f32;

    let mut api_usage: Vec<ApiUsageRow> = api_counts
        .into_iter()
        .map(|(api, jar_count)| ApiUsageRow {
            api,
            jar_count,
            percent: (jar_count as f32 * 100.0) / denom,
        })
        .collect();
    api_usage.sort_by(|a, b| {
        b.jar_count
            .cmp(&a.jar_count)
            .then_with(|| a.api.cmp(&b.api))
    });

    let mut missing_packages: Vec<MissingPackageRow> = missing_pkg_jars
        .into_iter()
        .map(|(package, affected)| {
            let jar_count = affected.len();
            let example_classes = missing_pkg_classes
                .remove(&package)
                .map(|set| set.into_iter().take(MAX_EXAMPLE_JARS).collect())
                .unwrap_or_default();
            MissingPackageRow {
                package,
                jar_count,
                percent: (jar_count as f32 * 100.0) / denom,
                example_classes,
            }
        })
        .collect();
    missing_packages.sort_by(|a, b| {
        b.jar_count
            .cmp(&a.jar_count)
            .then_with(|| a.package.cmp(&b.package))
    });

    let mut missing_classes: Vec<MissingClassRow> = missing_class_jars
        .into_iter()
        .map(|(class_name, mut affected)| {
            let jar_count = affected.len();
            affected.truncate(MAX_EXAMPLE_JARS);
            MissingClassRow {
                class_name,
                jar_count,
                percent: (jar_count as f32 * 100.0) / denom,
                example_jars: affected,
            }
        })
        .collect();
    missing_classes.sort_by(|a, b| {
        b.jar_count
            .cmp(&a.jar_count)
            .then_with(|| a.class_name.cmp(&b.class_name))
    });

    let elapsed_ms = u64::try_from(started.elapsed().as_millis()).unwrap_or(u64::MAX);
    Ok(CoverageMatrixReport {
        schema_version: 1,
        target: config.target.to_string_lossy().into_owned(),
        elapsed_ms,
        supported_class_count: supported.len(),
        total_jars,
        full_coverage_jars,
        partial_coverage_jars,
        parse_error_jars,
        api_usage,
        missing_packages,
        missing_classes,
        jars,
    })
}

/// CLI entrypoint for `kilox-desktop audit ...`.
pub fn run_audit_cli(config: &AuditConfig) -> Result<(), String> {
    let report = run_audit(config)?;
    if let Some(path) = &config.json_path {
        if let Some(parent) = path.parent().filter(|p| !p.as_os_str().is_empty()) {
            fs::create_dir_all(parent).map_err(|err| {
                format!("failed to create directory '{}': {err}", parent.display())
            })?;
        }
        let json = serde_json::to_string_pretty(&report)
            .map_err(|err| format!("failed to serialize audit JSON: {err}"))?;
        fs::write(path, json)
            .map_err(|err| format!("failed to write '{}': {err}", path.display()))?;
    }
    if config.json_stdout {
        let json = serde_json::to_string_pretty(&report)
            .map_err(|err| format!("failed to serialize audit JSON: {err}"))?;
        println!("{json}");
    } else {
        print!("{}", format_human_matrix(&report, config.top));
        if let Some(path) = &config.json_path {
            println!("Saved JSON coverage matrix to {}", path.display());
        }
    }
    Ok(())
}

fn scan_single_jar(
    jar: &DiscoveredJar,
    limits: ArchiveLimits,
    supported: &BTreeSet<String>,
) -> JarAuditEntry {
    let bytes = match read_jar_bounded(&jar.jar_path, limits.archive_bytes) {
        Ok(b) => b,
        Err(err) => {
            return JarAuditEntry {
                relative_path: jar.relative_path.clone(),
                midlet_name: None,
                class_count: 0,
                parse_errors: 1,
                incomplete_scan: true,
                status: JarCoverageStatus::ParseError,
                detected_apis: Vec::new(),
                missing_classes: Vec::new(),
                error_note: Some(err),
            };
        }
    };

    let archive = match PackageArchive::open_with_limits(&bytes, limits) {
        Ok(a) => a,
        Err(err) => {
            return JarAuditEntry {
                relative_path: jar.relative_path.clone(),
                midlet_name: None,
                class_count: 0,
                parse_errors: 1,
                incomplete_scan: true,
                status: JarCoverageStatus::ParseError,
                detected_apis: Vec::new(),
                missing_classes: Vec::new(),
                error_note: Some(format!("archive open failed: {err}")),
            };
        }
    };

    let midlet_name = archive
        .lenient_suite_manifest_main()
        .ok()
        .flatten()
        .and_then(|m| m.get("MIDlet-Name").map(|s| s.trim().to_owned()));

    let mut internal_classes: BTreeSet<String> = BTreeSet::new();
    let mut referenced_classes: BTreeSet<String> = BTreeSet::new();
    let mut class_count = 0usize;
    let mut parse_errors = 0usize;
    let mut first_parse_error: Option<String> = None;

    let entry_names: Vec<String> = archive.names().map(str::to_owned).collect();
    for entry in &entry_names {
        let Some(internal_from_path) = entry.strip_suffix(".class") else {
            continue;
        };
        class_count += 1;
        internal_classes.insert(internal_from_path.to_owned());

        let Ok(Some(class_bytes)) = archive.read(entry) else {
            parse_errors += 1;
            first_parse_error.get_or_insert_with(|| format!("Could not read {entry}"));
            continue;
        };
        let cf = match parse_class(&class_bytes) {
            Ok(cf) => cf,
            Err(err) => {
                parse_errors += 1;
                if first_parse_error.is_none() {
                    first_parse_error = Some(format!("{entry}: {err:?}"));
                }
                continue;
            }
        };
        if let Some(declared) = cf
            .class_name_bytes()
            .and_then(|b| std::str::from_utf8(b).ok())
        {
            internal_classes.insert(declared.to_owned());
        }
        for constant in &cf.constant_pool {
            if let Constant::Class { name_index } = constant {
                if let Some(raw) = cf.utf8_bytes(*name_index) {
                    if let Ok(sym) = std::str::from_utf8(raw) {
                        if let Some(norm) = normalize_class_symbol(sym) {
                            referenced_classes.insert(norm.to_owned());
                        }
                    }
                }
            }
        }
    }

    let mut detected_apis = BTreeSet::new();
    let mut missing_classes = Vec::new();
    for sym in &referenced_classes {
        if internal_classes.contains(sym) {
            continue;
        }
        for &(prefix, tag) in API_NAMESPACE_PREFIXES {
            if sym.starts_with(prefix) {
                detected_apis.insert(tag.to_owned());
            }
        }
        if !supported.contains(sym) {
            missing_classes.push(sym.clone());
        }
    }

    let status = if class_count == 0 || (parse_errors > 0 && parse_errors == class_count) {
        JarCoverageStatus::ParseError
    } else if missing_classes.is_empty() {
        JarCoverageStatus::Full
    } else {
        JarCoverageStatus::Partial
    };

    JarAuditEntry {
        relative_path: jar.relative_path.clone(),
        midlet_name,
        class_count,
        parse_errors,
        incomplete_scan: class_count == 0 || parse_errors != 0,
        status,
        detected_apis: detected_apis.into_iter().collect(),
        missing_classes,
        error_note: first_parse_error,
    }
}

/// Strips array prefixes (`[[Ljava/lang/String;` -> `Some("java/lang/String")`),
/// returning `None` for primitive array descriptors (`[I`, `[[B`).
fn normalize_class_symbol(raw: &str) -> Option<&str> {
    if let Some(stripped) = raw.strip_prefix('[') {
        let rest = stripped.trim_start_matches('[');
        rest.strip_prefix('L')?.strip_suffix(';')
    } else if raw.is_empty() {
        None
    } else {
        Some(raw)
    }
}

fn package_of(internal_class: &str) -> String {
    match internal_class.rfind('/') {
        Some(idx) => format!("{}/", &internal_class[..idx]),
        None => "<default>".to_owned(),
    }
}

fn format_human_matrix(r: &CoverageMatrixReport, top: usize) -> String {
    let mut out = String::new();
    let incomplete = r.jars.iter().filter(|entry| entry.incomplete_scan).count();
    let _ = writeln!(out, "=== Kilox Static API Coverage Matrix ===");
    let _ = writeln!(
        out,
        "Target: {} | Scanned {} JARs in {}ms (Kilox inventory: {} classes)",
        r.target, r.total_jars, r.elapsed_ms, r.supported_class_count
    );
    let _ = writeln!(
        out,
        "Coverage: full={} ({:.1}%) | partial={} | parse_error={}",
        r.full_coverage_jars,
        if r.total_jars == 0 {
            0.0
        } else {
            (r.full_coverage_jars as f32 * 100.0) / r.total_jars as f32
        },
        r.partial_coverage_jars,
        r.parse_error_jars
    );
    let _ = writeln!(
        out,
        "Incomplete scans: {incomplete} (included in the coverage counts)"
    );
    let _ = writeln!(
        out,
        "Coverage compares external class symbols from parsed classes with the Kilox inventory."
    );
    let _ = writeln!(out, "A full match can include unreadable classes. Method support and runtime behavior are untested.");

    if !r.api_usage.is_empty() {
        let _ = writeln!(out, "\nDetected JSR / Vendor API Usage (top {}):", top);
        for row in r.api_usage.iter().take(top) {
            let _ = writeln!(
                out,
                "  - {:<24} {:>4} JARs ({:5.1}%)",
                row.api, row.jar_count, row.percent
            );
        }
    }

    if !r.missing_packages.is_empty() {
        let _ = writeln!(out, "\nTop Missing API Packages by Impact (top {}):", top);
        for row in r.missing_packages.iter().take(top) {
            let _ = writeln!(
                out,
                "  - {:<36} {:>4} JARs ({:5.1}%)  e.g. {}",
                row.package,
                row.jar_count,
                row.percent,
                row.example_classes.join(", ")
            );
        }
    }

    if !r.missing_classes.is_empty() {
        let _ = writeln!(out, "\nTop Missing External Classes (top {}):", top);
        for row in r.missing_classes.iter().take(top) {
            let _ = writeln!(
                out,
                "  - {:<48} {:>4} JARs ({:5.1}%)",
                row.class_name, row.jar_count, row.percent
            );
        }
    } else if r.total_jars > 0 && incomplete == 0 {
        let _ = writeln!(
            out,
            "\nAll scanned external class symbols appear in the Kilox inventory."
        );
    }

    out
}

fn next_value<I: Iterator<Item = String>>(iter: &mut I, flag: &str) -> Result<String, String> {
    iter.next()
        .ok_or_else(|| format!("missing value for {flag}"))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn fixture_path(name: &str) -> PathBuf {
        PathBuf::from(env!("CARGO_MANIFEST_DIR"))
            .join("..")
            .join("..")
            .join("tests")
            .join("fixtures")
            .join(name)
    }

    #[test]
    fn normalizes_array_and_class_symbols() {
        assert_eq!(
            normalize_class_symbol("java/lang/String"),
            Some("java/lang/String")
        );
        assert_eq!(
            normalize_class_symbol("[Ljava/lang/String;"),
            Some("java/lang/String")
        );
        assert_eq!(
            normalize_class_symbol("[[Ljavax/microedition/m3g/Node;"),
            Some("javax/microedition/m3g/Node")
        );
        assert_eq!(normalize_class_symbol("[I"), None);
        assert_eq!(normalize_class_symbol("[[B"), None);
    }

    #[test]
    fn audit_reports_full_coverage_for_supported_m3g_fixture() {
        let cfg = parse_audit_config([
            fixture_path("m3g-world.jar").to_string_lossy().into_owned(),
            "--top".to_owned(),
            "10".to_owned(),
        ])
        .expect("audit config should parse")
        .expect("not help");

        let report = run_audit(&cfg).expect("audit should succeed");
        assert_eq!(report.total_jars, 1);
        assert_eq!(report.full_coverage_jars, 1);
        assert_eq!(report.partial_coverage_jars, 0);
        let json = serde_json::to_value(&report).unwrap();
        assert_eq!(json["jars"][0]["incomplete_scan"], false);
        let human = format_human_matrix(&report, 10);
        assert!(human.contains("Incomplete scans: 0"));
        assert!(human.contains("All scanned external class symbols"));
        assert!(report.missing_classes.is_empty());
        assert!(report
            .api_usage
            .iter()
            .any(|row| row.api == "jsr184_m3g" && row.jar_count == 1));
    }

    #[test]
    fn audit_distinguishes_incomplete_scans_from_missing_symbols() {
        use std::io::Write;
        let mut jar = fs::read(fixture_path("m3g-world.jar")).unwrap();
        // Both classes are stored uncompressed. Damage their payloads one
        // at a time so discovery still sees both entries in the archive.
        let offsets: Vec<_> = jar
            .windows(4)
            .enumerate()
            .filter_map(|(i, bytes)| (bytes == [0xca, 0xfe, 0xba, 0xbe]).then_some(i))
            .collect();
        assert_eq!(offsets.len(), 2);
        let path = std::env::temp_dir().join(format!("kilox-audit-{}.jar", std::process::id()));
        let cfg = parse_audit_config([path.to_string_lossy().into_owned()])
            .unwrap()
            .unwrap();
        for (index, &offset) in offsets.iter().enumerate() {
            jar[offset] = 0;
            fs::File::create_new(&path)
                .unwrap()
                .write_all(&jar)
                .unwrap();
            let report = run_audit(&cfg);
            fs::remove_file(&path).unwrap();
            let report = report.unwrap();
            let entry = &report.jars[0];
            assert_eq!(entry.class_count, 2);
            assert_eq!(entry.parse_errors, index + 1);
            assert_eq!(
                entry.status,
                [JarCoverageStatus::Full, JarCoverageStatus::ParseError][index]
            );
            assert_eq!(report.full_coverage_jars, 1 - index);
            assert_eq!(report.parse_error_jars, index);
            let mut json = serde_json::to_value(&report).unwrap();
            assert_eq!(json["jars"][0]["incomplete_scan"], true);
            let human = format_human_matrix(&report, 10);
            assert!(human.contains("Incomplete scans: 1"));
            assert!(human.contains("class symbols"));
            assert!(!human.contains("All scanned external class symbols"));

            json["jars"][0]
                .as_object_mut()
                .unwrap()
                .remove("incomplete_scan");
            let old: CoverageMatrixReport = serde_json::from_value(json).unwrap();
            assert_eq!(old, report);
            assert!(format_human_matrix(&old, 10).contains("Incomplete scans: 1"));
        }
    }
}
