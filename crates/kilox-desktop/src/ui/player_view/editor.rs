// SPDX-License-Identifier: GPL-3.0-only
use super::ActivePlayer;
use kilox_ffi::HostEvent;

impl ActivePlayer {
    pub(super) fn text_editor(&mut self, ui: &mut egui::Ui) {
        let engine = &mut self.session.engine;
        // Desktop opts into editor events only. Restore invalidates every draft.
        let mut events = Vec::new();
        engine.drain_events(&mut events);
        for event in events {
            match event {
                HostEvent::Restored => self.editor = None,
                HostEvent::TextInputOpened { request_id, input } => {
                    let draft = input.initial_text.clone().unwrap_or_default();
                    self.editor = Some((request_id, input, draft));
                }
                HostEvent::TextInputClosed { request_id }
                    if self
                        .editor
                        .as_ref()
                        .is_some_and(|(id, _, _)| *id == request_id) =>
                {
                    self.editor = None
                }
                _ => {}
            }
        }
        if self.replayer.is_some() {
            if let Some((id, _, _)) = self.editor.take() {
                let _ = engine.submit_text_input(id, None);
            }
            return;
        }
        let Some((id, target, draft)) = &mut self.editor else {
            if !self.paused && engine.text_input(0).is_some() {
                ui.menu_button("Edit text", |ui| {
                    for slot in 0.. {
                        let Some(t) = engine.text_input(slot) else {
                            break;
                        };
                        if t.editable() && ui.button(t.label.as_deref().unwrap_or("Text")).clicked()
                        {
                            if engine.open_text_input(&t).is_some() {
                                ui.ctx().request_repaint();
                            }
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
                    *id,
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
            if ui.button("Cancel").clicked() {
                let _ = self.session.engine.submit_text_input(*id, None);
                close = true;
            }
        });
        if close {
            self.editor = None;
        }
    }
}
