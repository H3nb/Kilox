// SPDX-License-Identifier: GPL-3.0-only
//! Extension methods used by the MIDP profile.

#[allow(unused_imports)]
pub(crate) use crate::profile::midp_arena::ProfileObjectsExt;
#[allow(unused_imports)]
pub(crate) use crate::profile::midp_media::controls::MediaControlsExt;
#[allow(unused_imports)]
pub(crate) use crate::profile::midp_media::create::MediaCreationExt;
#[allow(unused_imports)]
pub(crate) use crate::profile::midp_media::dispatch::MediaDispatchExt;
#[allow(unused_imports)]
pub(crate) use crate::profile::midp_media::events::pump::MediaEventsExt;
#[allow(unused_imports)]
pub use crate::profile::midp_media::playback_failure::AudioPlaybackFailureExt;
#[allow(unused_imports)]
pub(crate) use crate::profile::midp_media::playback_failure::MediaCleanupExt;
#[allow(unused_imports)]
pub use crate::profile::midp_media::playing::AudioPlaybackExt;
#[allow(unused_imports)]
pub(crate) use crate::profile::midp_media::stream::MediaStreamExt;
#[allow(unused_imports)]
pub(crate) use crate::profile::midp_media::MediaErrorsExt;
#[allow(unused_imports)]
pub use crate::profile::midp_net_rms::rms::native::RecordStoreExt;
#[allow(unused_imports)]
pub(crate) use crate::profile::midp_net_rms::rms::ops::RecordStoreDispatchExt;
#[allow(unused_imports)]
pub(crate) use crate::profile::midp_profile::access::MidpStateExt;
#[allow(unused_imports)]
pub use crate::profile::midp_profile::access::{
    MidletLifecycleExt, MidletProgramExt, RendererExt, SchedulerImagesExt,
};
#[allow(unused_imports)]
pub(crate) use crate::profile::midp_profile::calls::dispatch::{
    LcduiStepExt, ProfileCallDispatchExt,
};
#[allow(unused_imports)]
pub(crate) use crate::profile::midp_profile::classes::{
    LcduiClassRegistrationExt, MidpClassLookupExt, MidpClassRegistrationExt, MidpClassRegistryExt,
};
#[allow(unused_imports)]
pub(crate) use crate::profile::midp_ui::choice::ChoiceSelectionExt;
#[allow(unused_imports)]
pub(crate) use crate::profile::midp_ui::command::{CommandDataExt, CommandDispatchExt};
#[allow(unused_imports)]
pub(crate) use crate::profile::midp_ui::font::FontDispatchExt;
#[allow(unused_imports)]
pub(crate) use crate::profile::midp_ui::form::{FormDispatchExt, ItemStateEventsExt};
#[allow(unused_imports)]
pub(crate) use crate::profile::midp_ui::form_items::custom_item::CustomItemEventsExt;
#[allow(unused_imports)]
pub use crate::profile::midp_ui::form_items::custom_item::FormItemEditExt;
#[allow(unused_imports)]
pub(crate) use crate::profile::midp_ui::game_canvas::GameCanvasDispatchExt;
#[allow(unused_imports)]
pub(crate) use crate::profile::midp_ui::image_stream::ImageStreamDispatchExt;
#[allow(unused_imports)]
pub(crate) use crate::profile::midp_ui::lcdui::dispatch::LcduiDispatchExt;
#[allow(unused_imports)]
pub use crate::profile::midp_ui::lcdui::dispatch::MachineImagesExt;
#[allow(unused_imports)]
pub(crate) use crate::profile::midp_ui::lcdui::dispatch_draw::GraphicsDrawingExt;
#[allow(unused_imports)]
pub(crate) use crate::profile::midp_ui::nokia_touch::TouchEventsExt;
#[allow(unused_imports)]
pub(crate) use crate::profile::midp_ui::nokia_ui::NokiaUiEventsExt;
#[allow(unused_imports)]
pub(crate) use crate::profile::midp_ui::screen_raster::offscreen_hd::HdImageExt;
#[allow(unused_imports)]
pub use crate::profile::midp_ui::screen_raster::PresentationExt;
#[allow(unused_imports)]
pub(crate) use crate::profile::midp_ui::screen_raster::ScreenSyncExt;
#[allow(unused_imports)]
pub(crate) use crate::profile::midp_ui::ui::binding::DisplayClassRegistrationExt;
#[allow(unused_imports)]
pub(crate) use crate::profile::midp_ui::ui::dispatch::{DisplayDispatchExt, ScreenGraphicsExt};
#[allow(unused_imports)]
pub use crate::profile::midp_ui::ui::input::CanvasInputExt;
#[allow(unused_imports)]
pub(crate) use crate::profile::midp_ui::ui::input::DisplayTimingExt;
#[allow(unused_imports)]
pub use crate::profile::midp_ui::ui::inspect::DisplayInspectionExt;
#[allow(unused_imports)]
pub(crate) use crate::profile::midp_ui::ui::inspect::VisibleDisplayExt;
#[allow(unused_imports)]
pub(crate) use crate::profile::midp_ui::ui::pump::DisplayEventsExt;
