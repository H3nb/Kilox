// SPDX-License-Identifier: GPL-3.0-only
//! Interactive RAM Watch, Cheat-Engine-style Value Scanner, and Heap Object Graph
//! Explorer panels for the Kilox Desktop Dev Workbench.

use std::time::Instant;

use kilox::execution::{
    HeapObjectKind, HeapObjectSummary, InspectedValue, PrimitiveScanQuery, StaticFieldEntry,
};
use kilox_ffi::KiloxEngine;

use crate::watch::{
    format_address, parse_primitive_like, ScanCondition, ScanTypeFilter, ValueScanner, WatchManager,
};

const MAX_DISPLAYED_SCAN_HITS: usize = 80;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum HeapSubView {
    Statics,
    Objects,
    InspectObject,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum HeapKindFilter {
    All,
    Instances,
    Arrays,
    Strings,
    Images,
}

impl HeapKindFilter {
    pub(super) const fn label(self) -> &'static str {
        match self {
            Self::All => "All",
            Self::Instances => "Instances",
            Self::Arrays => "Arrays",
            Self::Strings => "Strings",
            Self::Images => "Images",
        }
    }

    pub(super) fn matches(self, kind: HeapObjectKind) -> bool {
        match self {
            Self::All => true,
            Self::Instances => matches!(kind, HeapObjectKind::Instance { .. }),
            Self::Arrays => matches!(
                kind,
                HeapObjectKind::PrimitiveArray { .. } | HeapObjectKind::ReferenceArray { .. }
            ),
            Self::Strings => matches!(kind, HeapObjectKind::String { .. }),
            Self::Images => matches!(kind, HeapObjectKind::Image { .. }),
        }
    }
}

/// UI state for the `Watch` (RAM Watch + Scanner) and `Heap` (Explorer) Dev Workbench tabs.
pub(super) struct WatchAndHeapPanelState {
    // Scanner state
    pub(super) scanner: ValueScanner,
    pub(super) scan_type: ScanTypeFilter,
    pub(super) scan_condition: ScanCondition,
    pub(super) scan_value_text: String,
    pub(super) scan_statics: bool,
    pub(super) scan_instances: bool,
    pub(super) scan_arrays: bool,
    pub(super) scan_guest_only: bool,
    pub(super) scan_status: Option<String>,
    pub(super) watch_status: Option<String>,

    // Heap explorer state
    pub(super) heap_view: HeapSubView,
    pub(super) heap_guest_only: bool,
    pub(super) heap_search: String,
    pub(super) heap_kind: HeapKindFilter,
    pub(super) inspected_id: Option<u64>,
    pub(super) inspect_history: Vec<u64>,
    pub(super) array_page_offset: usize,
    pub(super) cached_statics: Option<(Instant, bool, Vec<StaticFieldEntry>)>,
    pub(super) cached_objects: Option<(Instant, bool, Vec<HeapObjectSummary>)>,
}

impl Default for WatchAndHeapPanelState {
    fn default() -> Self {
        Self {
            scanner: ValueScanner::default(),
            scan_type: ScanTypeFilter::AnyInt,
            scan_condition: ScanCondition::Exact,
            scan_value_text: String::new(),
            scan_statics: true,
            scan_instances: true,
            scan_arrays: true,
            scan_guest_only: true,
            scan_status: None,
            watch_status: None,
            heap_view: HeapSubView::Statics,
            heap_guest_only: true,
            heap_search: String::new(),
            heap_kind: HeapKindFilter::All,
            inspected_id: None,
            inspect_history: Vec::new(),
            array_page_offset: 0,
            cached_statics: None,
            cached_objects: None,
        }
    }
}

impl WatchAndHeapPanelState {
    pub(super) fn reset_for_new_session(&mut self) {
        self.scanner.reset();
        self.scan_status = None;
        self.watch_status = None;
        self.inspected_id = None;
        self.inspect_history.clear();
        self.array_page_offset = 0;
        self.cached_statics = None;
        self.cached_objects = None;
    }

    pub(super) fn show_watch_tab(
        &mut self,
        ui: &mut egui::Ui,
        engine: &mut KiloxEngine,
        watches: &mut WatchManager,
        digest_hex: &str,
    ) -> Option<u64> {
        let mut jump_to_object: Option<u64> = None;

        // Watch list header
        ui.horizontal_wrapped(|ui| {
            ui.strong(format!("RAM Watch ({})", watches.entries.len()));
            ui.checkbox(&mut watches.hud_enabled, "HUD");
            if ui
                .small_button("Save")
                .on_hover_text("Save static-field watches for this game")
                .clicked()
            {
                match watches.save_static_watches(digest_hex) {
                    Ok(n) => {
                        self.watch_status = Some(format!("Saved {n} static watch(es)"));
                    }
                    Err(err) => self.watch_status = Some(err),
                }
            }
            if !watches.entries.is_empty() && ui.small_button("Clear").clicked() {
                watches.entries.clear();
            }
        });
        if let Some(msg) = &self.watch_status {
            ui.small(msg);
        }

        if watches.entries.is_empty() {
            ui.weak("Pin any value from the Scanner below or from the Heap tab.");
        } else {
            let mut remove_idx: Option<usize> = None;
            for (idx, entry) in watches.entries.iter_mut().enumerate() {
                let live = engine.inspection().read_watch_value(entry.address);
                egui::Frame::group(ui.style())
                    .fill(egui::Color32::from_rgb(24, 27, 34))
                    .inner_margin(egui::Margin::symmetric(6, 4))
                    .show(ui, |ui| {
                        ui.horizontal(|ui| {
                            ui.add(
                                egui::TextEdit::singleline(&mut entry.label).desired_width(110.0),
                            );
                            ui.weak(format_address(entry.address));
                            ui.with_layout(
                                egui::Layout::right_to_left(egui::Align::Center),
                                |ui| {
                                    if ui.small_button("x").clicked() {
                                        remove_idx = Some(idx);
                                    }
                                    ui.checkbox(&mut entry.show_on_hud, "HUD");
                                },
                            );
                        });
                        ui.horizontal(|ui| match &live {
                            Ok(InspectedValue::Primitive(prim)) => {
                                ui.monospace(
                                    egui::RichText::new(prim.format_decimal())
                                        .strong()
                                        .color(egui::Color32::from_rgb(140, 230, 170)),
                                )
                                .on_hover_text(format!(
                                    "{} | {}",
                                    prim.type_label(),
                                    prim.format_hex()
                                ));
                                ui.add(
                                    egui::TextEdit::singleline(&mut entry.edit_buffer)
                                        .desired_width(68.0)
                                        .hint_text("val / 0x"),
                                );
                                if ui.small_button("Set").clicked() {
                                    match parse_primitive_like(*prim, &entry.edit_buffer) {
                                        Ok(parsed) => {
                                            if let Err(err) = engine.edit_watch(
                                                watches.epoch,
                                                entry.address,
                                                parsed,
                                            ) {
                                                self.watch_status = Some(err.to_string());
                                            } else {
                                                entry.frozen_value = Some(parsed);
                                                self.watch_status = None;
                                            }
                                        }
                                        Err(err) => self.watch_status = Some(err),
                                    }
                                }
                                let prev_frozen = entry.frozen;
                                ui.checkbox(&mut entry.frozen, "Freeze");
                                if entry.frozen && !prev_frozen {
                                    entry.frozen_value =
                                        parse_primitive_like(*prim, &entry.edit_buffer)
                                            .ok()
                                            .or(Some(*prim));
                                }
                            }
                            Ok(InspectedValue::ObjectRef {
                                object_id,
                                class_name,
                                ..
                            }) => {
                                if ui.link(format!("#{object_id} ({class_name})")).clicked() {
                                    jump_to_object = Some(*object_id);
                                }
                            }
                            Ok(InspectedValue::Null) => {
                                ui.weak("null");
                            }
                            Ok(_) => {
                                ui.weak("?");
                            }
                            Err(_) => {
                                ui.colored_label(
                                    egui::Color32::from_rgb(255, 140, 140),
                                    "<collected / invalid>",
                                );
                            }
                        });
                    });
            }
            if let Some(idx) = remove_idx {
                watches.remove(idx);
            }
        }

        ui.separator();

        // Value Scanner section
        ui.strong(format!(
            "Value Scanner ({} hits, pass #{})",
            self.scanner.candidates.len(),
            self.scanner.scan_count
        ));

        ui.horizontal_wrapped(|ui| {
            egui::ComboBox::from_id_salt("scan_type_combo")
                .width(96.0)
                .selected_text(self.scan_type.label())
                .show_ui(ui, |ui| {
                    for &kind in ScanTypeFilter::ALL {
                        ui.selectable_value(&mut self.scan_type, kind, kind.label());
                    }
                });

            let conditions = if self.scanner.scan_count == 0 {
                ScanCondition::FIRST_SCAN
            } else {
                ScanCondition::NEXT_SCAN
            };
            if !conditions.contains(&self.scan_condition) {
                self.scan_condition = conditions[0];
            }
            egui::ComboBox::from_id_salt("scan_cond_combo")
                .width(110.0)
                .selected_text(self.scan_condition.label())
                .show_ui(ui, |ui| {
                    for &cond in conditions {
                        ui.selectable_value(&mut self.scan_condition, cond, cond.label());
                    }
                });
        });

        ui.horizontal(|ui| {
            ui.add_enabled(
                self.scan_condition.needs_target_input(),
                egui::TextEdit::singleline(&mut self.scan_value_text)
                    .hint_text("Value (dec or 0x...)")
                    .desired_width(130.0),
            );
            if ui.button("First Scan").clicked() {
                let query = PrimitiveScanQuery {
                    include_static_fields: self.scan_statics,
                    include_instance_fields: self.scan_instances,
                    include_primitive_arrays: self.scan_arrays,
                    guest_classes_only: self.scan_guest_only,
                    max_results: 20_000,
                };
                let cond = if ScanCondition::FIRST_SCAN.contains(&self.scan_condition) {
                    self.scan_condition
                } else {
                    ScanCondition::Exact
                };
                match self.scanner.first_scan(
                    engine.inspection(),
                    query,
                    self.scan_type,
                    cond,
                    &self.scan_value_text,
                ) {
                    Ok(n) => self.scan_status = Some(format!("Found {n} matches")),
                    Err(err) => self.scan_status = Some(err),
                }
            }
            if ui
                .add_enabled(
                    self.scanner.scan_count > 0 && !self.scanner.candidates.is_empty(),
                    egui::Button::new("Next Scan"),
                )
                .clicked()
            {
                match self.scanner.next_scan(
                    engine.inspection(),
                    self.scan_condition,
                    &self.scan_value_text,
                ) {
                    Ok(n) => self.scan_status = Some(format!("Narrowed to {n} matches")),
                    Err(err) => self.scan_status = Some(err),
                }
            }
            if self.scanner.scan_count > 0 && ui.small_button("Reset").clicked() {
                self.scanner.reset();
                self.scan_status = None;
            }
        });

        ui.horizontal_wrapped(|ui| {
            ui.checkbox(&mut self.scan_statics, "Statics");
            ui.checkbox(&mut self.scan_instances, "Instances");
            ui.checkbox(&mut self.scan_arrays, "Arrays");
            ui.checkbox(&mut self.scan_guest_only, "Guest only");
        });

        if let Some(status) = &self.scan_status {
            ui.small(status);
        }

        if !self.scanner.candidates.is_empty() {
            self.scanner
                .refresh_visible(engine.inspection(), MAX_DISPLAYED_SCAN_HITS);
            ui.add_space(4.0);
            for cand in self.scanner.candidates.iter().take(MAX_DISPLAYED_SCAN_HITS) {
                ui.horizontal(|ui| {
                    if ui
                        .small_button("+")
                        .on_hover_text("Add to RAM Watch")
                        .clicked()
                    {
                        watches.add_watch(
                            cand.address,
                            cand.label.clone(),
                            None,
                            Some(cand.current),
                        );
                    }
                    let val_color = if cand.current != cand.previous {
                        egui::Color32::from_rgb(255, 215, 110)
                    } else {
                        egui::Color32::from_rgb(185, 225, 200)
                    };
                    ui.monospace(
                        egui::RichText::new(cand.current.format_decimal())
                            .color(val_color)
                            .small(),
                    );
                    ui.add(
                        egui::Label::new(egui::RichText::new(&cand.label).small().weak())
                            .truncate(),
                    );
                });
            }
            if self.scanner.candidates.len() > MAX_DISPLAYED_SCAN_HITS {
                ui.weak(format!(
                    "...and {} more (use Next Scan to narrow)",
                    self.scanner.candidates.len() - MAX_DISPLAYED_SCAN_HITS
                ));
            }
        }

        jump_to_object
    }

    pub(super) fn focus_object(&mut self, object_id: u64) {
        if let Some(prev) = self.inspected_id {
            if prev != object_id {
                self.inspect_history.push(prev);
            }
        }
        self.inspected_id = Some(object_id);
        self.array_page_offset = 0;
        self.heap_view = HeapSubView::InspectObject;
    }
}
