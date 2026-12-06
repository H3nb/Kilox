// SPDX-License-Identifier: GPL-3.0-only
//! Interactive RAM Watch, Cheat-Engine-style Value Scanner, and Heap Object Graph
//! Explorer panels for the Kilox Desktop Dev Workbench.

use std::time::{Duration, Instant};

use kilox::execution::{
    HeapObjectKind, HeapObjectSummary, InspectedValue, PrimitiveScanQuery, StaticFieldEntry,
    WatchAddress,
};
use kilox::session::MidletRuntime;

use crate::watch::{
    format_address, parse_primitive_like, ScanCondition, ScanTypeFilter, ValueScanner, WatchManager,
};

const MAX_DISPLAYED_SCAN_HITS: usize = 80;
const ARRAY_PAGE_SIZE: usize = 48;
const HEAP_LIST_REFRESH_INTERVAL: Duration = Duration::from_millis(250);

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum HeapSubView {
    Statics,
    Objects,
    InspectObject,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum HeapKindFilter {
    All,
    Instances,
    Arrays,
    Strings,
    Images,
}

impl HeapKindFilter {
    const fn label(self) -> &'static str {
        match self {
            Self::All => "All",
            Self::Instances => "Instances",
            Self::Arrays => "Arrays",
            Self::Strings => "Strings",
            Self::Images => "Images",
        }
    }

    fn matches(self, kind: HeapObjectKind) -> bool {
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
    scanner: ValueScanner,
    scan_type: ScanTypeFilter,
    scan_condition: ScanCondition,
    scan_value_text: String,
    scan_statics: bool,
    scan_instances: bool,
    scan_arrays: bool,
    scan_guest_only: bool,
    scan_status: Option<String>,
    watch_status: Option<String>,

    // Heap explorer state
    heap_view: HeapSubView,
    heap_guest_only: bool,
    heap_search: String,
    heap_kind: HeapKindFilter,
    inspected_id: Option<u64>,
    inspect_history: Vec<u64>,
    array_page_offset: usize,
    cached_statics: Option<(Instant, bool, Vec<StaticFieldEntry>)>,
    cached_objects: Option<(Instant, bool, Vec<HeapObjectSummary>)>,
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
        runtime: &mut MidletRuntime,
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
                let live = runtime.read_watch_value(entry.address);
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
                                            if let Err(err) =
                                                runtime.write_primitive(entry.address, parsed)
                                            {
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
                    runtime,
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
                match self
                    .scanner
                    .next_scan(runtime, self.scan_condition, &self.scan_value_text)
                {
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
                .refresh_visible(runtime, MAX_DISPLAYED_SCAN_HITS);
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

    pub(super) fn show_heap_tab(
        &mut self,
        ui: &mut egui::Ui,
        runtime: &MidletRuntime,
        watches: &mut WatchManager,
    ) {
        ui.horizontal(|ui| {
            ui.selectable_value(&mut self.heap_view, HeapSubView::Statics, "Statics");
            ui.selectable_value(&mut self.heap_view, HeapSubView::Objects, "Objects");
            let obj_label = match self.inspected_id {
                Some(id) => format!("#{id}"),
                None => "Object".to_owned(),
            };
            ui.selectable_value(&mut self.heap_view, HeapSubView::InspectObject, obj_label);
        });
        ui.separator();

        match self.heap_view {
            HeapSubView::Statics => self.show_statics_view(ui, runtime, watches),
            HeapSubView::Objects => self.show_objects_view(ui, runtime),
            HeapSubView::InspectObject => self.show_object_detail_view(ui, runtime, watches),
        }
    }

    fn show_statics_view(
        &mut self,
        ui: &mut egui::Ui,
        runtime: &MidletRuntime,
        watches: &mut WatchManager,
    ) {
        let mut force_refresh = false;
        ui.horizontal(|ui| {
            ui.add(
                egui::TextEdit::singleline(&mut self.heap_search)
                    .hint_text("Filter class / field...")
                    .desired_width(120.0),
            );
            ui.checkbox(&mut self.heap_guest_only, "Guest");
            if ui.small_button("Refresh").clicked() {
                force_refresh = true;
            }
        });
        ui.add_space(4.0);

        let now = Instant::now();
        let stale = force_refresh
            || self.cached_statics.as_ref().is_none_or(|(at, guest, _)| {
                *guest != self.heap_guest_only
                    || now.saturating_duration_since(*at) >= HEAP_LIST_REFRESH_INTERVAL
            });
        if stale {
            self.cached_statics = Some((
                now,
                self.heap_guest_only,
                runtime.inspect_static_fields(self.heap_guest_only),
            ));
        }
        let statics = self
            .cached_statics
            .as_ref()
            .map(|(_, _, list)| list.as_slice())
            .unwrap_or(&[]);
        let needle = self.heap_search.trim().to_ascii_lowercase();
        let mut jump: Option<u64> = None;

        for field in statics {
            if !needle.is_empty()
                && !field.owner_class.to_ascii_lowercase().contains(&needle)
                && !field.name.to_ascii_lowercase().contains(&needle)
            {
                continue;
            }
            ui.horizontal(|ui| {
                if let InspectedValue::Primitive(prim) = field.value {
                    if ui
                        .small_button("+")
                        .on_hover_text("Pin to RAM Watch")
                        .clicked()
                    {
                        watches.add_watch(
                            WatchAddress::StaticField {
                                field_index: field.field_index,
                            },
                            format!("{}.{}", short_class_name(&field.owner_class), field.name),
                            Some((
                                field.owner_class.clone(),
                                field.name.clone(),
                                field.descriptor.clone(),
                            )),
                            Some(prim),
                        );
                    }
                }
                ui.add(
                    egui::Label::new(
                        egui::RichText::new(format!(
                            "{}.{}",
                            short_class_name(&field.owner_class),
                            field.name
                        ))
                        .small(),
                    )
                    .truncate(),
                )
                .on_hover_text(format!(
                    "{}.{} : {}",
                    field.owner_class, field.name, field.descriptor
                ));
                ui.weak("=");
                render_inspected_value(ui, &field.value, &mut jump);
            });
        }
        if let Some(id) = jump {
            self.focus_object(id);
        }
    }

    fn show_objects_view(&mut self, ui: &mut egui::Ui, runtime: &MidletRuntime) {
        let mut force_refresh = false;
        ui.horizontal_wrapped(|ui| {
            ui.add(
                egui::TextEdit::singleline(&mut self.heap_search)
                    .hint_text("Filter class or #id...")
                    .desired_width(110.0),
            );
            egui::ComboBox::from_id_salt("heap_kind_combo")
                .width(74.0)
                .selected_text(self.heap_kind.label())
                .show_ui(ui, |ui| {
                    for kind in [
                        HeapKindFilter::All,
                        HeapKindFilter::Instances,
                        HeapKindFilter::Arrays,
                        HeapKindFilter::Strings,
                        HeapKindFilter::Images,
                    ] {
                        ui.selectable_value(&mut self.heap_kind, kind, kind.label());
                    }
                });
            ui.checkbox(&mut self.heap_guest_only, "Guest");
            if ui.small_button("Refresh").clicked() {
                force_refresh = true;
            }
        });
        ui.add_space(4.0);

        let now = Instant::now();
        let stale = force_refresh
            || self.cached_objects.as_ref().is_none_or(|(at, guest, _)| {
                *guest != self.heap_guest_only
                    || now.saturating_duration_since(*at) >= HEAP_LIST_REFRESH_INTERVAL
            });
        if stale {
            self.cached_objects = Some((
                now,
                self.heap_guest_only,
                runtime.inspect_heap_objects(self.heap_guest_only, 400),
            ));
        }
        let objects = self
            .cached_objects
            .as_ref()
            .map(|(_, _, list)| list.as_slice())
            .unwrap_or(&[]);
        let needle = self.heap_search.trim().to_ascii_lowercase();
        let mut jump: Option<u64> = None;

        for obj in objects {
            if !self.heap_kind.matches(obj.kind) {
                continue;
            }
            if !needle.is_empty()
                && !obj.class_name.to_ascii_lowercase().contains(&needle)
                && !format!("#{}", obj.object_id).contains(&needle)
                && !obj.summary.to_ascii_lowercase().contains(&needle)
            {
                continue;
            }
            ui.horizontal(|ui| {
                if ui.link(format!("#{}", obj.object_id)).clicked() {
                    jump = Some(obj.object_id);
                }
                ui.add(
                    egui::Label::new(
                        egui::RichText::new(short_class_name(&obj.class_name)).small(),
                    )
                    .truncate(),
                )
                .on_hover_text(&obj.class_name);
                ui.weak(&obj.summary);
            });
        }
        if let Some(id) = jump {
            self.focus_object(id);
        }
    }

    fn show_object_detail_view(
        &mut self,
        ui: &mut egui::Ui,
        runtime: &MidletRuntime,
        watches: &mut WatchManager,
    ) {
        let Some(oid) = self.inspected_id else {
            ui.weak("Click any #ID in Statics, Objects, or Watch to inspect it.");
            return;
        };
        ui.horizontal(|ui| {
            if !self.inspect_history.is_empty() && ui.small_button("<- Back").clicked() {
                self.inspected_id = self.inspect_history.pop();
                self.array_page_offset = 0;
                return;
            }
            ui.strong(format!("Object #{oid}"));
        });

        let Some(detail) = runtime.inspect_object(oid, self.array_page_offset, ARRAY_PAGE_SIZE)
        else {
            ui.colored_label(
                egui::Color32::from_rgb(255, 140, 140),
                "Object was garbage-collected or no longer exists.",
            );
            return;
        };

        ui.small(&detail.class_name);
        if let Some(text) = &detail.string_value {
            ui.monospace(format!("\"{text}\""));
        }
        ui.separator();

        let mut jump: Option<u64> = None;
        if !detail.fields.is_empty() {
            for field in &detail.fields {
                ui.horizontal(|ui| {
                    if let InspectedValue::Primitive(prim) = field.value {
                        if ui
                            .small_button("+")
                            .on_hover_text("Pin to RAM Watch")
                            .clicked()
                        {
                            watches.add_watch(
                                WatchAddress::InstanceField {
                                    object_id: oid,
                                    slot: field.slot,
                                },
                                format!(
                                    "{}#{oid}.{}",
                                    short_class_name(&detail.class_name),
                                    field.name
                                ),
                                None,
                                Some(prim),
                            );
                        }
                    }
                    ui.small(&field.name).on_hover_text(format!(
                        "{}.{} : {}",
                        field.owner_class, field.name, field.descriptor
                    ));
                    ui.weak("=");
                    render_inspected_value(ui, &field.value, &mut jump);
                });
            }
        }

        if detail.array_total_len > 0 {
            ui.horizontal(|ui| {
                ui.weak(format!(
                    "Elements {}..{} of {}",
                    self.array_page_offset,
                    (self.array_page_offset + detail.array_elements.len())
                        .min(detail.array_total_len),
                    detail.array_total_len
                ));
                if self.array_page_offset > 0 && ui.small_button("Prev").clicked() {
                    self.array_page_offset = self.array_page_offset.saturating_sub(ARRAY_PAGE_SIZE);
                }
                if self.array_page_offset + ARRAY_PAGE_SIZE < detail.array_total_len
                    && ui.small_button("Next").clicked()
                {
                    self.array_page_offset += ARRAY_PAGE_SIZE;
                }
            });
            for (index, val) in &detail.array_elements {
                ui.horizontal(|ui| {
                    if let InspectedValue::Primitive(prim) = *val {
                        if ui
                            .small_button("+")
                            .on_hover_text("Pin to RAM Watch")
                            .clicked()
                        {
                            watches.add_watch(
                                WatchAddress::ArrayElement {
                                    object_id: oid,
                                    index: *index,
                                },
                                format!("#{oid}[{index}]"),
                                None,
                                Some(prim),
                            );
                        }
                    }
                    ui.monospace(egui::RichText::new(format!("[{index}]")).weak().small());
                    render_inspected_value(ui, val, &mut jump);
                });
            }
        }

        if let Some(next_id) = jump {
            self.focus_object(next_id);
        }
    }
}

fn render_inspected_value(ui: &mut egui::Ui, value: &InspectedValue, jump_to: &mut Option<u64>) {
    match value {
        InspectedValue::Primitive(prim) => {
            ui.monospace(
                egui::RichText::new(prim.format_decimal())
                    .small()
                    .color(egui::Color32::from_rgb(155, 230, 175)),
            )
            .on_hover_text(format!("{} | {}", prim.type_label(), prim.format_hex()));
        }
        InspectedValue::Null => {
            ui.weak("null");
        }
        InspectedValue::ObjectRef {
            object_id,
            class_name,
            summary,
        } => {
            let label = match summary {
                Some(s) => format!("#{object_id} {} ({s})", short_class_name(class_name)),
                None => format!("#{object_id} {}", short_class_name(class_name)),
            };
            if ui.link(egui::RichText::new(label).small()).clicked() {
                *jump_to = Some(*object_id);
            }
        }
        _ => {
            ui.weak("?");
        }
    }
}

fn short_class_name(full: &str) -> &str {
    full.rsplit('/').next().unwrap_or(full)
}
