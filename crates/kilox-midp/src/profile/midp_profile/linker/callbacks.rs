// SPDX-License-Identifier: GPL-3.0-only

use super::*;
#[allow(unused_imports)]
use crate::profile::extensions::*;

pub(super) fn prepare_bundle_callbacks(
    queue: &mut BundleMethodQueue<'_, '_>,
    allow_session_services: bool,
) -> Result<Option<Box<dyn DeferredBundleMethods>>, PrepareError> {
    let canvas_classes = queue
        .environment
        .users
        .iter()
        .filter(|c| {
            !c.is_abstract
                && !c.is_interface
                && queue
                    .environment
                    .is_assignable(c.id, queue.environment.midp_id(MidpClass::Canvas))
        })
        .map(|c| c.id)
        .collect::<Vec<_>>();
    for &class in &canvas_classes {
        for &(name, descriptor) in ui::CALLBACKS {
            let (owner, index) =
                select_class_implementation(queue.environment, class, name, descriptor)
                    .ok_or_else(|| error(0, PrepareErrorKind::UnresolvedMethod))?;
            enqueue_bundle_method(owner, index, queue, 0)?;
        }
    }
    let command_listener = queue.environment.midp_id(MidpClass::CommandListener);
    let item_listener = queue.environment.midp_id(MidpClass::ItemStateListener);
    ui::prepare_listeners(queue, command_listener, command::ACTION)?;
    ui::prepare_listeners(queue, item_listener, form_binding::ITEM_STATE_CHANGED)?;
    form_items::prepare_custom_item_callbacks(queue)?;
    if ui::references_call_serially(queue.class_files) {
        ui::prepare_listeners(queue, ClassId::Runnable, (b"run", b"()V"))?;
    }
    let pointer_canvases = allow_session_services.then_some(canvas_classes);
    let media_listeners = media::uses_listeners(queue.environment);
    let media_cleanup = queue
        .environment
        .class(queue.environment.midp_id(MidpClass::MediaManager))
        .is_some();
    let nokia_touch_prepared = false;
    Ok(Some(Box::new(MidpDeferredMethods {
        pointer_canvases,
        media_listeners,
        media_cleanup,
        nokia_touch_prepared,
    })))
}

struct MidpDeferredMethods {
    pointer_canvases: Option<Vec<ClassId>>,
    media_listeners: bool,
    media_cleanup: bool,
    nokia_touch_prepared: bool,
}

impl DeferredBundleMethods for MidpDeferredMethods {
    fn enqueue_next(
        &mut self,
        queue: &mut BundleMethodQueue<'_, '_>,
    ) -> Result<bool, PrepareError> {
        if let Some(canvases) = self.pointer_canvases.take() {
            ui::prepare_pointer_callbacks(queue, &canvases)?;
        } else if !self.nokia_touch_prepared {
            self.nokia_touch_prepared = true;
            nokia_touch::prepare_dispatcher(queue)?;
            nokia_ui::prepare_dispatcher(queue)?;
        } else if std::mem::take(&mut self.media_listeners) {
            let listener = queue.environment.midp_id(MidpClass::PlayerListener);
            ui::prepare_listeners(queue, listener, media::UPDATE)?;
        } else if std::mem::take(&mut self.media_cleanup) {
            media::prepare_stream_cleanup(queue)?;
        } else {
            return Ok(false);
        }
        Ok(true)
    }
}
