// SPDX-License-Identifier: GPL-3.0-only
//! Frontend RAM Watch list, Cheat-Engine-style primitive value scanner,
//! per-frame freeze application, and static-watch JSON persistence.

use std::fs;
use std::path::PathBuf;

use kilox::execution::{InspectedValue, PrimitiveScanQuery, PrimitiveValue, WatchAddress};
use kilox::session::MidletRuntime;
use serde::{Deserialize, Serialize};

use crate::save::data_root_dir;

const MAX_SCAN_RESULTS: usize = 20_000;

/// Target primitive family for value scanning.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ScanTypeFilter {
    AnyInt,
    Int32,
    Short16,
    Byte8,
    Boolean,
    Long64,
    Float,
    Double,
}

impl ScanTypeFilter {
    pub const ALL: &[Self] = &[
        Self::AnyInt,
        Self::Int32,
        Self::Short16,
        Self::Byte8,
        Self::Boolean,
        Self::Long64,
        Self::Float,
        Self::Double,
    ];

    pub const fn label(self) -> &'static str {
        match self {
            Self::AnyInt => "Any Int",
            Self::Int32 => "int (32-bit)",
            Self::Short16 => "short (16-bit)",
            Self::Byte8 => "byte (8-bit)",
            Self::Boolean => "boolean",
            Self::Long64 => "long (64-bit)",
            Self::Float => "float",
            Self::Double => "double",
        }
    }

    pub fn matches_value(self, value: PrimitiveValue) -> bool {
        match self {
            Self::AnyInt => matches!(
                value,
                PrimitiveValue::Byte(_)
                    | PrimitiveValue::Short(_)
                    | PrimitiveValue::Char(_)
                    | PrimitiveValue::Int(_)
                    | PrimitiveValue::Long(_)
            ),
            Self::Int32 => matches!(value, PrimitiveValue::Int(_)),
            Self::Short16 => matches!(value, PrimitiveValue::Short(_)),
            Self::Byte8 => matches!(value, PrimitiveValue::Byte(_)),
            Self::Boolean => matches!(value, PrimitiveValue::Boolean(_)),
            Self::Long64 => matches!(value, PrimitiveValue::Long(_)),
            Self::Float => matches!(value, PrimitiveValue::FloatBits(_)),
            Self::Double => matches!(value, PrimitiveValue::DoubleBits(_)),
        }
    }
}

/// Comparison rule for First Scan / Next Scan refinement.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ScanCondition {
    Exact,
    NotEqual,
    GreaterThan,
    LessThan,
    UnknownInitial,
    Changed,
    Unchanged,
    Increased,
    Decreased,
}

impl ScanCondition {
    pub const FIRST_SCAN: &[Self] = &[
        Self::Exact,
        Self::UnknownInitial,
        Self::GreaterThan,
        Self::LessThan,
        Self::NotEqual,
    ];

    pub const NEXT_SCAN: &[Self] = &[
        Self::Exact,
        Self::Changed,
        Self::Unchanged,
        Self::Increased,
        Self::Decreased,
        Self::GreaterThan,
        Self::LessThan,
        Self::NotEqual,
    ];

    pub const fn label(self) -> &'static str {
        match self {
            Self::Exact => "Exact Value",
            Self::NotEqual => "Not Equal",
            Self::GreaterThan => "Greater Than",
            Self::LessThan => "Less Than",
            Self::UnknownInitial => "Unknown Initial",
            Self::Changed => "Changed",
            Self::Unchanged => "Unchanged",
            Self::Increased => "Increased",
            Self::Decreased => "Decreased",
        }
    }

    pub const fn needs_target_input(self) -> bool {
        matches!(
            self,
            Self::Exact | Self::NotEqual | Self::GreaterThan | Self::LessThan
        )
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ScanCandidate {
    pub address: WatchAddress,
    pub label: String,
    pub previous: PrimitiveValue,
    pub current: PrimitiveValue,
}

/// Interactive multi-pass primitive scanner (First Scan -> Next Scan refinement).
#[derive(Debug, Default)]
pub struct ValueScanner {
    pub candidates: Vec<ScanCandidate>,
    pub scan_count: u32,
}

impl ValueScanner {
    pub fn reset(&mut self) {
        self.candidates.clear();
        self.scan_count = 0;
    }

    pub fn first_scan(
        &mut self,
        runtime: &MidletRuntime,
        mut query: PrimitiveScanQuery,
        type_filter: ScanTypeFilter,
        condition: ScanCondition,
        target_text: &str,
    ) -> Result<usize, String> {
        query.max_results = query.max_results.clamp(1, MAX_SCAN_RESULTS);
        let parsed_target = if condition.needs_target_input() {
            Some(parse_scan_target(target_text)?)
        } else {
            None
        };

        let hits = runtime.scan_primitives(query, |value| {
            if !type_filter.matches_value(value) {
                return false;
            }
            match (condition, parsed_target) {
                (ScanCondition::UnknownInitial, _) => true,
                (cond, Some(target)) => compare_against_target(value, cond, target),
                _ => false,
            }
        });

        self.candidates = hits
            .into_iter()
            .map(|hit| ScanCandidate {
                address: hit.address,
                label: hit.label,
                previous: hit.value,
                current: hit.value,
            })
            .collect();
        self.scan_count = 1;
        Ok(self.candidates.len())
    }

    pub fn next_scan(
        &mut self,
        runtime: &MidletRuntime,
        condition: ScanCondition,
        target_text: &str,
    ) -> Result<usize, String> {
        let parsed_target = if condition.needs_target_input() {
            Some(parse_scan_target(target_text)?)
        } else {
            None
        };

        let mut kept = Vec::with_capacity(self.candidates.len());
        for cand in self.candidates.drain(..) {
            let Ok(InspectedValue::Primitive(live)) = runtime.read_watch_value(cand.address) else {
                continue;
            };
            let matches = match condition {
                ScanCondition::Changed => live != cand.current,
                ScanCondition::Unchanged => live == cand.current,
                ScanCondition::Increased => compare_values(live, cand.current)
                    .is_some_and(|ord| ord == std::cmp::Ordering::Greater),
                ScanCondition::Decreased => compare_values(live, cand.current)
                    .is_some_and(|ord| ord == std::cmp::Ordering::Less),
                ScanCondition::UnknownInitial => true,
                cond => {
                    parsed_target.is_some_and(|target| compare_against_target(live, cond, target))
                }
            };
            if matches {
                kept.push(ScanCandidate {
                    address: cand.address,
                    label: cand.label,
                    previous: cand.current,
                    current: live,
                });
            }
        }
        self.candidates = kept;
        self.scan_count = self.scan_count.saturating_add(1);
        Ok(self.candidates.len())
    }

    /// Updates `current` values for the first `limit` candidates so the UI shows live changes.
    pub fn refresh_visible(&mut self, runtime: &MidletRuntime, limit: usize) {
        for cand in self.candidates.iter_mut().take(limit) {
            if let Ok(InspectedValue::Primitive(live)) = runtime.read_watch_value(cand.address) {
                cand.current = live;
            }
        }
    }
}

/// One pinned RAM Watch entry.
#[derive(Debug, Clone)]
pub struct WatchEntry {
    pub label: String,
    pub address: WatchAddress,
    /// Stable `(owner_class, name, descriptor)` for persisting static field watches across runs.
    pub static_identity: Option<(String, String, String)>,
    pub frozen: bool,
    pub frozen_value: Option<PrimitiveValue>,
    pub show_on_hud: bool,
    pub edit_buffer: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
struct PersistedStaticWatch {
    label: String,
    owner_class: String,
    field_name: String,
    descriptor: String,
    show_on_hud: bool,
}

/// Manages pinned RAM Watch entries, per-frame frozen values, HUD overlay text,
/// and per-game static-watch persistence.
#[derive(Debug, Default)]
pub struct WatchManager {
    pub epoch: u64,
    pub entries: Vec<WatchEntry>,
    pub hud_enabled: bool,
}

impl WatchManager {
    pub fn add_watch(
        &mut self,
        address: WatchAddress,
        label: String,
        static_identity: Option<(String, String, String)>,
        initial_value: Option<PrimitiveValue>,
    ) {
        if self.entries.iter().any(|e| e.address == address) {
            return;
        }
        let edit_buffer = initial_value
            .map(PrimitiveValue::format_decimal)
            .unwrap_or_default();
        self.entries.push(WatchEntry {
            label,
            address,
            static_identity,
            frozen: false,
            frozen_value: initial_value,
            show_on_hud: true,
            edit_buffer,
        });
    }

    pub fn remove(&mut self, index: usize) {
        if index < self.entries.len() {
            self.entries.remove(index);
        }
    }

    /// Re-applies every frozen primitive value before advancing a VM frame.
    pub fn after_restore(&mut self, engine: &kilox_ffi::KiloxEngine) {
        self.epoch = engine.watch_epoch();
        self.entries.retain(|entry| {
            matches!(entry.address, WatchAddress::StaticField { .. })
                && matches!(
                    engine.inspection().read_watch_value(entry.address),
                    Ok(InspectedValue::Primitive(_))
                )
        });
    }

    pub fn apply_frozen_values(&mut self, engine: &mut kilox_ffi::KiloxEngine) {
        if self.epoch != engine.watch_epoch() {
            self.after_restore(engine);
        }
        for entry in &self.entries {
            if entry.frozen {
                if let Some(val) = entry.frozen_value {
                    let _ = engine.edit_watch(self.epoch, entry.address, val);
                }
            }
        }
    }

    /// Formats live HUD overlay lines for all watches flagged `show_on_hud`.
    pub fn hud_lines(&self, runtime: &MidletRuntime) -> Vec<String> {
        if !self.hud_enabled {
            return Vec::new();
        }
        let mut lines = Vec::new();
        for entry in &self.entries {
            if !entry.show_on_hud {
                continue;
            }
            let val_str = match runtime.read_watch_value(entry.address) {
                Ok(InspectedValue::Primitive(p)) => p.format_decimal(),
                Ok(InspectedValue::Null) => "null".to_owned(),
                Ok(InspectedValue::ObjectRef {
                    object_id,
                    class_name,
                    ..
                }) => format!("#{object_id} ({class_name})"),
                Ok(_) => "?".to_owned(),
                Err(_) => "<stale>".to_owned(),
            };
            let lock = if entry.frozen { " [F]" } else { "" };
            lines.push(format!("{}: {val_str}{lock}", entry.label));
        }
        lines
    }

    pub fn save_static_watches(&self, digest_hex: &str) -> Result<usize, String> {
        let Some(path) = watch_file_path(digest_hex) else {
            return Err("could not determine user data directory".to_owned());
        };
        if let Some(parent) = path.parent() {
            fs::create_dir_all(parent)
                .map_err(|err| format!("failed to create watches dir: {err}"))?;
        }
        let persisted: Vec<PersistedStaticWatch> = self
            .entries
            .iter()
            .filter_map(|e| {
                let (owner_class, field_name, descriptor) = e.static_identity.as_ref()?;
                Some(PersistedStaticWatch {
                    label: e.label.clone(),
                    owner_class: owner_class.clone(),
                    field_name: field_name.clone(),
                    descriptor: descriptor.clone(),
                    show_on_hud: e.show_on_hud,
                })
            })
            .collect();
        let count = persisted.len();
        let json = serde_json::to_string_pretty(&persisted)
            .map_err(|err| format!("failed to serialize watches: {err}"))?;
        fs::write(&path, json).map_err(|err| format!("failed to write watches: {err}"))?;
        Ok(count)
    }

    pub fn load_static_watches(&mut self, digest_hex: &str, runtime: &MidletRuntime) {
        let Some(path) = watch_file_path(digest_hex) else {
            return;
        };
        let Ok(raw) = fs::read_to_string(&path) else {
            return;
        };
        let Ok(persisted): Result<Vec<PersistedStaticWatch>, _> = serde_json::from_str(&raw) else {
            return;
        };
        for item in persisted {
            let Some(field_index) = runtime.find_static_field_index(
                &item.owner_class,
                &item.field_name,
                &item.descriptor,
            ) else {
                continue;
            };
            let addr = WatchAddress::StaticField { field_index };
            let initial = match runtime.read_watch_value(addr) {
                Ok(InspectedValue::Primitive(p)) => Some(p),
                _ => None,
            };
            self.add_watch(
                addr,
                item.label,
                Some((item.owner_class, item.field_name, item.descriptor)),
                initial,
            );
            if let Some(last) = self.entries.last_mut() {
                last.show_on_hud = item.show_on_hud;
            }
        }
    }
}

fn watch_file_path(digest_hex: &str) -> Option<PathBuf> {
    data_root_dir().map(|root| root.join("watches").join(format!("{digest_hex}.json")))
}

/// Formats a compact human-readable tag for a `WatchAddress`.
pub fn format_address(address: WatchAddress) -> String {
    match address {
        WatchAddress::StaticField { field_index } => format!("static[{field_index}]"),
        WatchAddress::InstanceField { object_id, slot } => format!("#{object_id}.f{slot}"),
        WatchAddress::ArrayElement { object_id, index } => format!("#{object_id}[{index}]"),
        _ => "?".to_owned(),
    }
}

/// Parses user text (decimal or `0x` hex) into the exact `PrimitiveValue` variant of `template`.
pub fn parse_primitive_like(template: PrimitiveValue, raw: &str) -> Result<PrimitiveValue, String> {
    let s = raw.trim();
    match template {
        PrimitiveValue::Boolean(_) => match s.to_ascii_lowercase().as_str() {
            "true" | "1" => Ok(PrimitiveValue::Boolean(true)),
            "false" | "0" => Ok(PrimitiveValue::Boolean(false)),
            _ => Err(format!("expected true/false or 0/1, got '{s}'")),
        },
        PrimitiveValue::Byte(_) => {
            let v = parse_signed_i64(s)?;
            i8::try_from(v)
                .map(PrimitiveValue::Byte)
                .map_err(|_| format!("'{s}' out of byte range (-128..=127)"))
        }
        PrimitiveValue::Short(_) => {
            let v = parse_signed_i64(s)?;
            i16::try_from(v)
                .map(PrimitiveValue::Short)
                .map_err(|_| format!("'{s}' out of short range"))
        }
        PrimitiveValue::Char(_) => {
            let v = parse_unsigned_u64(s)?;
            u16::try_from(v)
                .map(PrimitiveValue::Char)
                .map_err(|_| format!("'{s}' out of char range (0..=65535)"))
        }
        PrimitiveValue::Int(_) => {
            let v = parse_signed_i64(s)?;
            i32::try_from(v)
                .map(PrimitiveValue::Int)
                .map_err(|_| format!("'{s}' out of int range"))
        }
        PrimitiveValue::Long(_) => parse_signed_i64(s).map(PrimitiveValue::Long),
        PrimitiveValue::FloatBits(_) => s
            .parse::<f32>()
            .map(|f| PrimitiveValue::FloatBits(f.to_bits()))
            .map_err(|_| format!("invalid float '{s}'")),
        PrimitiveValue::DoubleBits(_) => s
            .parse::<f64>()
            .map(|f| PrimitiveValue::DoubleBits(f.to_bits()))
            .map_err(|_| format!("invalid double '{s}'")),
        _ => Err("unsupported primitive type".to_owned()),
    }
}

#[derive(Debug, Clone, Copy)]
enum ScanTarget {
    Int(i64),
    Float(f64),
}

fn parse_scan_target(raw: &str) -> Result<ScanTarget, String> {
    let s = raw.trim();
    if s.is_empty() {
        return Err("enter a value to scan for".to_owned());
    }
    if s.eq_ignore_ascii_case("true") {
        return Ok(ScanTarget::Int(1));
    }
    if s.eq_ignore_ascii_case("false") {
        return Ok(ScanTarget::Int(0));
    }
    if let Ok(v) = parse_signed_i64(s) {
        return Ok(ScanTarget::Int(v));
    }
    s.parse::<f64>()
        .map(ScanTarget::Float)
        .map_err(|_| format!("invalid numeric value '{s}'"))
}

fn parse_signed_i64(s: &str) -> Result<i64, String> {
    if let Some(hex) = s.strip_prefix("0x").or_else(|| s.strip_prefix("0X")) {
        i64::from_str_radix(hex, 16).map_err(|_| format!("invalid hex integer '{s}'"))
    } else if let Some(hex) = s.strip_prefix("-0x").or_else(|| s.strip_prefix("-0X")) {
        i64::from_str_radix(hex, 16)
            .ok()
            .and_then(i64::checked_neg)
            .ok_or_else(|| format!("invalid hex integer '{s}'"))
    } else {
        s.parse::<i64>()
            .map_err(|_| format!("invalid integer '{s}'"))
    }
}

fn parse_unsigned_u64(s: &str) -> Result<u64, String> {
    if let Some(hex) = s.strip_prefix("0x").or_else(|| s.strip_prefix("0X")) {
        u64::from_str_radix(hex, 16).map_err(|_| format!("invalid hex integer '{s}'"))
    } else {
        s.parse::<u64>()
            .map_err(|_| format!("invalid unsigned integer '{s}'"))
    }
}

fn compare_against_target(value: PrimitiveValue, cond: ScanCondition, target: ScanTarget) -> bool {
    let ord = match (value.as_i64(), target) {
        (Some(v), ScanTarget::Int(t)) => Some(v.cmp(&t)),
        (_, ScanTarget::Int(t)) => value.as_f64().partial_cmp(&(t as f64)),
        (_, ScanTarget::Float(t)) => value.as_f64().partial_cmp(&t),
    };
    let Some(ord) = ord else {
        return false;
    };
    match cond {
        ScanCondition::Exact => ord == std::cmp::Ordering::Equal,
        ScanCondition::NotEqual => ord != std::cmp::Ordering::Equal,
        ScanCondition::GreaterThan => ord == std::cmp::Ordering::Greater,
        ScanCondition::LessThan => ord == std::cmp::Ordering::Less,
        _ => false,
    }
}

fn compare_values(a: PrimitiveValue, b: PrimitiveValue) -> Option<std::cmp::Ordering> {
    match (a.as_i64(), b.as_i64()) {
        (Some(va), Some(vb)) => Some(va.cmp(&vb)),
        _ => a.as_f64().partial_cmp(&b.as_f64()),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::session::{open_runtime, OpenRuntimeParams};
    use kilox::session::{DeviceProfile, MidletLimits};

    #[test]
    fn parses_decimal_hex_boolean_and_float_watch_edits() {
        assert_eq!(
            parse_primitive_like(PrimitiveValue::Int(0), "0x2A").unwrap(),
            PrimitiveValue::Int(42)
        );
        assert_eq!(
            parse_primitive_like(PrimitiveValue::Byte(0), "-12").unwrap(),
            PrimitiveValue::Byte(-12)
        );
        assert_eq!(
            parse_primitive_like(PrimitiveValue::Boolean(false), "true").unwrap(),
            PrimitiveValue::Boolean(true)
        );
        assert_eq!(
            parse_primitive_like(PrimitiveValue::FloatBits(0), "1.5").unwrap(),
            PrimitiveValue::FloatBits(1.5_f32.to_bits())
        );
        assert!(parse_primitive_like(PrimitiveValue::Byte(0), "999").is_err());
    }

    #[test]
    fn scanner_refines_increased_value_and_freeze_locks_primitive() {
        let jar_path = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
            .join("..")
            .join("..")
            .join("tests")
            .join("fixtures")
            .join("android-embedding.jar");
        let jar_bytes = fs::read(&jar_path).expect("fixture jar should exist");
        let runtime = open_runtime(&OpenRuntimeParams {
            jar_bytes: &jar_bytes,
            jad_bytes: None,
            jar_display_name: "android-embedding.jar",
            midlet_number: 1,
            main_class: None,
            width: 240,
            height: 320,
            limits: MidletLimits::frontend_defaults(),
            device_profile: DeviceProfile::SonyEricssonK800i,
        })
        .expect("runtime should open");
        let mut engine = kilox_ffi::KiloxEngine::from_workbench_runtime(runtime, false);
        engine.advance(0).expect("fixture should boot");
        let runtime = engine.inspection();

        let mut scanner = ValueScanner::default();
        let query = PrimitiveScanQuery {
            guest_classes_only: false,
            ..PrimitiveScanQuery::default()
        };
        let initial_count = scanner
            .first_scan(
                runtime,
                query,
                ScanTypeFilter::Int32,
                ScanCondition::UnknownInitial,
                "",
            )
            .expect("initial scan should succeed");
        assert!(initial_count > 0);

        let target = scanner.candidates[0].address;
        let before = scanner.candidates[0].current.as_i64().unwrap() as i32;
        engine
            .edit_watch(
                engine.watch_epoch(),
                target,
                PrimitiveValue::Int(before.wrapping_add(77)),
            )
            .expect("edit target int");

        let narrowed = scanner
            .next_scan(engine.inspection(), ScanCondition::Increased, "")
            .expect("next scan should succeed");
        assert!(narrowed >= 1);
        assert!(scanner.candidates.iter().any(|c| c.address == target));

        // Verify WatchManager freeze reapplies the locked value.
        let mut watches = WatchManager {
            epoch: engine.watch_epoch(),
            entries: Vec::new(),
            hud_enabled: true,
        };
        watches.add_watch(
            target,
            "HP".to_owned(),
            None,
            Some(PrimitiveValue::Int(999)),
        );
        watches.entries[0].frozen = true;
        watches.entries[0].frozen_value = Some(PrimitiveValue::Int(999));

        watches.apply_frozen_values(&mut engine);
        let runtime = engine.inspection();
        assert_eq!(
            runtime.read_watch_value(target),
            Ok(InspectedValue::Primitive(PrimitiveValue::Int(999)))
        );
        let hud = watches.hud_lines(runtime);
        assert_eq!(hud, vec!["HP: 999 [F]".to_owned()]);
    }
}
