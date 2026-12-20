// SPDX-License-Identifier: GPL-3.0-only
use super::ActivePlayer;
use kilox::execution::midp::*;

impl ActivePlayer {
    pub(super) fn text_editor(&mut self, ui: &mut egui::Ui) {
        let runtime = self.session.runtime();
        if self.replayer.is_some()
            || self
                .editor
                .as_ref()
                .is_some_and(|(t, _)| runtime.text_input(t.slot).as_ref() != Some(t))
        {
            self.editor = None;
            return;
        }
        let Some((target, draft)) = &mut self.editor else {
            let s = runtime.session().scheduler();
            if !self.paused
                && (s.visible_text_box().is_some() || s.visible_text_fields().next().is_some())
            {
                ui.menu_button("Edit text", |ui| {
                    for slot in 0.. {
                        let Some(t) = runtime.text_input(slot) else {
                            break;
                        };
                        if t.editable() && ui.button(t.label.as_deref().unwrap_or("Text")).clicked()
                        {
                            let value = t.initial_text.clone().unwrap_or_default();
                            self.editor = Some((t, value));
                            ui.close();
                            break;
                        }
                    }
                });
            }
            return;
        };
        let mut close = false;
        ui.horizontal(|ui| {
            ui.add(
                egui::TextEdit::singleline(draft)
                    .password(target.sensitive())
                    .char_limit(target.max_size),
            );
            if ui
                .add_enabled(!self.paused, egui::Button::new("Apply"))
                .clicked()
            {
                match crate::replay::commit_editor(
                    &mut self.session,
                    self.recorder.as_mut(),
                    target,
                    draft,
                ) {
                    Ok(()) => {
                        close = true;
                        if target.sensitive() && self.recorder.is_some() {
                            self.status_toast = Some(
                                "Sensitive text omitted. Recording cannot be replayed.".into(),
                            );
                        }
                    }
                    Err(_) => {
                        self.status_toast = Some(
                            "Text rejected. Check field limits or retry after input settles."
                                .into(),
                        )
                    }
                }
            }
            close |= ui.button("Cancel").clicked();
        });
        if close {
            self.editor = None;
        }
    }
}
