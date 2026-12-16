// SPDX-License-Identifier: GPL-3.0-only

mod budget;
pub(crate) mod gles;
pub(crate) mod https;
mod id;
pub(crate) mod m3g;
pub(crate) mod mascot;
pub(crate) mod nokia;
pub(crate) mod platform;
pub(crate) mod registry;
pub(crate) mod socket;
pub(crate) mod vfs;

pub(crate) use super::native_api::Renderer3dSlot;
pub(crate) use id::NativeId;
pub(crate) use nokia::{device_backlight_level, record_user_activity};

use kilox_vm::execution::profile_native::NativeBindings;

pub(super) const BINDINGS: NativeBindings = NativeBindings {
    resolve: |owner, name, desc| registry::resolve(owner, name, desc).map(NativeId::index),
    result: |index, environment| {
        NativeId::from_index(index).and_then(|id| registry::result(id, environment))
    },
    dispatch: |index, machine, frame, services| {
        let id = NativeId::from_index(index)
            .ok_or(crate::execution::ExecutionError::UnsupportedClassOperation)?;
        let feedback = services.as_deref();
        match id {
            NativeId::NokiaCreateImage => nokia::create_image(machine, frame),
            NativeId::NokiaCreateImageFromBytes => nokia::create_image_from_bytes(machine, frame),
            NativeId::NokiaDirectUtilsGetFont => nokia::get_font(machine, frame),
            NativeId::NokiaSetArgbColor => nokia::set_argb_color(machine, frame),
            NativeId::NokiaGetAlphaComponent => nokia::get_alpha_component(machine, frame),
            NativeId::NokiaDrawImage => nokia::draw_image(machine, frame),
            NativeId::NokiaDrawTriangle => nokia::draw_triangle(machine, frame),
            NativeId::NokiaDrawPolygon => nokia::draw_polygon(machine, frame),
            NativeId::NokiaFillPolygon => nokia::fill_polygon(machine, frame),
            NativeId::NokiaDrawIntPixels => nokia::draw_int_pixels(machine, frame),
            NativeId::NokiaDrawShortPixels => nokia::draw_short_pixels(machine, frame),
            NativeId::NokiaDrawBytePixels => nokia::draw_byte_pixels(machine, frame),
            NativeId::NokiaGetIntPixels => nokia::get_int_pixels(machine, frame),
            NativeId::NokiaGetShortPixels => nokia::get_short_pixels(machine, frame),
            NativeId::NokiaGetBytePixels => nokia::get_byte_pixels(machine, frame),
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
            NativeId::NokiaTouchScheduleGestureTimer => {
                nokia::schedule_gesture_timer(machine, frame)
            }
            NativeId::NokiaLcduiIsDisplayActive => nokia::lcdui_is_display_active(machine, frame),
            NativeId::NokiaLcduiIsForegroundAvailable => {
                nokia::lcdui_is_foreground_available(machine, frame)
            }
            NativeId::NokiaOrientationGetDisplay => nokia::orientation_get_display(machine),
            NativeId::NokiaOrientationSetApp => nokia::orientation_set_app(machine, frame),
            NativeId::NokiaFrameAnimatorNowMillis => nokia::frame_animator_now_millis(feedback),
            NativeId::NokiaFrameAnimatorScheduleTick => {
                nokia::frame_animator_schedule_tick(machine, frame)
            }
            NativeId::NokiaOverlaySetActive => nokia::overlay_set_active(machine, frame),
            NativeId::NokiaOverlayRequestRepaint => nokia::overlay_request_repaint(machine, frame),
            NativeId::NokiaOverlayIsParentShown => nokia::overlay_is_parent_shown(machine, frame),
            NativeId::NokiaOverlayGetParentViewport => {
                nokia::overlay_get_parent_viewport(machine, frame)
            }
            NativeId::NokiaOverlayGetScreenSize => nokia::overlay_get_screen_size(machine),
            NativeId::NokiaTactileIsSupported => nokia::tactile_is_supported(feedback),
            NativeId::NokiaTactileDirectFeedback => {
                nokia::tactile_direct_feedback(machine, frame, feedback)
            }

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
            NativeId::HttpOutputWriteByte
            | NativeId::HttpOutputWriteBytes
            | NativeId::HttpOutputFlush
            | NativeId::HttpOutputClose => {
                crate::profile::midp_net_rms::http_connection::output::invoke_native(
                    id, machine, frame, services,
                )
            }
            NativeId::SocketOpen
            | NativeId::SocketPollOpen
            | NativeId::SocketRead
            | NativeId::SocketWrite
            | NativeId::SocketFlush
            | NativeId::SocketAvailable
            | NativeId::SocketShutdownInput
            | NativeId::SocketShutdownOutput
            | NativeId::SocketClose
            | NativeId::SocketSetOption
            | NativeId::SocketGetOption
            | NativeId::SocketGetAddress
            | NativeId::SocketGetPort
            | NativeId::SocketGetLocalAddress
            | NativeId::SocketGetLocalPort
            | NativeId::SocketGetSecurityInfo => socket::invoke(id, machine, frame, services),
            NativeId::HttpsCheckOpen
            | NativeId::HttpsPerform
            | NativeId::HttpsStart
            | NativeId::HttpsPoll
            | NativeId::HttpsCancel => https::invoke(id, machine, frame, services),
            _ => platform::invoke(id, machine, frame, feedback),
        }
    },
    budget: |index, machine, stack, frame, services| {
        NativeId::from_index(index)
            .and_then(|id| budget::allocation_need(id, machine, stack, frame, services))
    },
};
