// SPDX-License-Identifier: GPL-3.0-only
use std::time::{Duration, Instant};

use kilox::execution::{InspectedValue, WatchAddress};
use kilox::session::MidletRuntime;

use super::watch_panel::{HeapKindFilter, HeapSubView, WatchAndHeapPanelState};
use crate::watch::WatchManager;

const ARRAY_PAGE_SIZE: usize = 48;
const HEAP_LIST_REFRESH_INTERVAL: Duration = Duration::from_millis(250);

impl WatchAndHeapPanelState {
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
