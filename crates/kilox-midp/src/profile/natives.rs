// SPDX-License-Identifier: GPL-3.0-only

pub(crate) mod gles;
pub(crate) mod m3g;
pub(crate) mod mascot;
pub(crate) mod nokia;
pub(crate) mod platform;
pub(crate) mod registry;
pub(crate) mod vfs;

pub(crate) use super::native_api::Renderer3dSlot;
pub(crate) use kilox_vm::execution::natives::{device_backlight_level, record_user_activity};

use kilox_vm::execution::profile_native::NativeBindings;
pub(crate) use kilox_vm::execution::profile_native::NativeId;

pub(super) const BINDINGS: NativeBindings = NativeBindings {
    resolve: registry::resolve,
    dispatch: |id, machine, frame, services| {
        let feedback = services.as_deref();
        match id {
            NativeId::NokiaCreateImage => nokia::create_image(machine, frame),
            NativeId::NokiaSetArgbColor => nokia::set_argb_color(machine, frame),
            NativeId::NokiaGetAlphaComponent => nokia::get_alpha_component(machine, frame),
            NativeId::NokiaDrawImage => nokia::draw_image(machine, frame),
            NativeId::NokiaDrawTriangle => nokia::draw_triangle(machine, frame),
            NativeId::NokiaFillPolygon => nokia::fill_polygon(machine, frame),
            NativeId::NokiaDrawIntPixels => nokia::draw_int_pixels(machine, frame),
            NativeId::NokiaDrawShortPixels => nokia::draw_short_pixels(machine, frame),
            NativeId::NokiaGetIntPixels => nokia::get_int_pixels(machine, frame),
            NativeId::NokiaGetShortPixels => nokia::get_short_pixels(machine, frame),
            NativeId::NokiaDeviceSetLights => nokia::device_set_lights(machine, frame, feedback),
            NativeId::NokiaDeviceStartVibra => nokia::device_start_vibra(machine, frame, feedback),
            NativeId::NokiaDeviceStopVibra => nokia::device_stop_vibra(feedback),
            NativeId::NokiaDeviceFlashLights => {
                nokia::device_flash_lights(machine, frame, feedback)
            }
            NativeId::NokiaDeviceGetUserInactivityTime => {
                nokia::device_get_user_inactivity_time(machine, feedback)
            }
            NativeId::NokiaDeviceResetUserInactivityTime => {
                nokia::device_reset_user_inactivity_time(machine, feedback)
            }
            NativeId::NokiaClipboardCopy => nokia::clipboard_copy(machine, frame, feedback),
            NativeId::NokiaTouchIsSupported => nokia::multitouch_supported(feedback),

            NativeId::M3gBindTarget => m3g::bind_target(machine, frame),
            NativeId::M3gReleaseTarget => m3g::release_target(machine, frame),
            NativeId::M3gClear => m3g::clear(machine, frame),
            NativeId::M3gDrawBatch => m3g::draw_batch(machine, frame),
            NativeId::M3gZlibInflate => m3g::zlib_inflate(machine, frame),
            NativeId::GlesTargetInfo
            | NativeId::GlesMaxPixels
            | NativeId::GlesSameTarget
            | NativeId::GlesCanDraw
            | NativeId::GlesCopy
            | NativeId::GlesClear
            | NativeId::GlesDraw
            | NativeId::GlesRead
            | NativeId::GlesDownsample => gles::invoke(id, machine, frame),
            NativeId::MascotTargetPixels
            | NativeId::MascotValidBitmap
            | NativeId::MascotDraw
            | NativeId::MascotLoadFigure
            | NativeId::MascotLoadActionTable
            | NativeId::MascotDrawFigure => mascot::invoke(id, machine, frame),
            NativeId::VfsIsSupported
            | NativeId::VfsListRoots
            | NativeId::VfsOpenCheck
            | NativeId::VfsValidateStream
            | NativeId::VfsStatLong
            | NativeId::VfsDirectorySize
            | NativeId::VfsList
            | NativeId::VfsCreateFile
            | NativeId::VfsMkdir
            | NativeId::VfsDelete
            | NativeId::VfsRename
            | NativeId::VfsTruncate
            | NativeId::VfsSetAttr
            | NativeId::VfsSetFileConnection
            | NativeId::VfsPathPart
            | NativeId::VfsReadAt
            | NativeId::VfsWriteAt
            | NativeId::VfsSync => vfs::invoke(id, machine, frame, services),
            _ => platform::invoke(id, machine, frame, feedback),
        }
    },
    budget: |id, machine, frame, services| match id {
        NativeId::VfsListRoots | NativeId::VfsList => {
            Some(vfs::list_allocation_need(id, machine, frame, services))
        }
        NativeId::VfsOpenCheck
        | NativeId::VfsRename
        | NativeId::VfsSetFileConnection
        | NativeId::VfsPathPart => Some(vfs::string_allocation_need()),
        _ => mascot::allocation_need(id, machine, frame)
            .or_else(|| platform::allocation_need(id, machine, frame, services)),
    },
    renderer: || Box::new(kilox_3d::SoftwareRenderer3d::new()),
    backlight_level: nokia::device_backlight_level,
    record_activity: nokia::record_user_activity,
};
