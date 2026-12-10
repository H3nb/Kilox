// SPDX-License-Identifier: GPL-3.0-only

use kilox_vm::execution::profile_native::NativeId;

pub(super) fn resolve(owner: &[u8], name: &[u8], descriptor: &[u8]) -> Option<NativeId> {
    const DIRECT_IMPL: &[u8] = b"com/nokia/mid/ui/DirectGraphicsImpl";
    const DEVICE_CONTROL: &[u8] = b"com/nokia/mid/ui/DeviceControl";
    const M3G_G3D: &[u8] = b"javax/microedition/m3g/Graphics3D";
    const EGL: &[u8] = b"javax/microedition/khronos/egl/KiloxEGL";
    const GLES: &[u8] = b"javax/microedition/khronos/opengles/KiloxGL";
    const MASCOT: &[u8] = b"com/mascotcapsule/micro3d/v3/Graphics3D";
    const MASCOT_TEXTURE: &[u8] = b"com/mascotcapsule/micro3d/v3/Texture";
    const MASCOT_FIGURE: &[u8] = b"com/mascotcapsule/micro3d/v3/Figure";
    const MASCOT_ACTION: &[u8] = b"com/mascotcapsule/micro3d/v3/ActionTable";
    match (owner, name, descriptor) {
        (
            b"com/nokia/mid/ui/DirectUtils",
            b"nativeCreateImage",
            b"(III)Ljavax/microedition/lcdui/Image;",
        ) => Some(NativeId::NokiaCreateImage),
        (DIRECT_IMPL, b"nativeSetARGBColor", b"(Ljavax/microedition/lcdui/Graphics;I)V") => {
            Some(NativeId::NokiaSetArgbColor)
        }
        (DIRECT_IMPL, b"nativeGetAlphaComponent", b"(Ljavax/microedition/lcdui/Graphics;)I") => {
            Some(NativeId::NokiaGetAlphaComponent)
        }
        (
            DIRECT_IMPL,
            b"nativeDrawImage",
            b"(Ljavax/microedition/lcdui/Graphics;Ljavax/microedition/lcdui/Image;IIII)V",
        ) => Some(NativeId::NokiaDrawImage),
        (DIRECT_IMPL, b"nativeDrawTriangle", b"(Ljavax/microedition/lcdui/Graphics;IIIIIIIZ)V") => {
            Some(NativeId::NokiaDrawTriangle)
        }
        (DIRECT_IMPL, b"nativeFillPolygon", b"(Ljavax/microedition/lcdui/Graphics;[II[IIII)V") => {
            Some(NativeId::NokiaFillPolygon)
        }
        (
            DIRECT_IMPL,
            b"nativeDrawIntPixels",
            b"(Ljavax/microedition/lcdui/Graphics;[IZIIIIIIII)V",
        ) => Some(NativeId::NokiaDrawIntPixels),
        (
            DIRECT_IMPL,
            b"nativeDrawShortPixels",
            b"(Ljavax/microedition/lcdui/Graphics;[SZIIIIIIII)V",
        ) => Some(NativeId::NokiaDrawShortPixels),
        (
            DIRECT_IMPL,
            b"nativeGetIntPixels",
            b"(Ljavax/microedition/lcdui/Graphics;[IIIIIIII)V",
        ) => Some(NativeId::NokiaGetIntPixels),
        (
            DIRECT_IMPL,
            b"nativeGetShortPixels",
            b"(Ljavax/microedition/lcdui/Graphics;[SIIIIIII)V",
        ) => Some(NativeId::NokiaGetShortPixels),
        (DEVICE_CONTROL, b"setLights", b"(II)V") => Some(NativeId::NokiaDeviceSetLights),
        (DEVICE_CONTROL, b"startVibra", b"(IJ)V") => Some(NativeId::NokiaDeviceStartVibra),
        (DEVICE_CONTROL, b"stopVibra", b"()V") => Some(NativeId::NokiaDeviceStopVibra),
        (DEVICE_CONTROL, b"flashLights", b"(J)V") => Some(NativeId::NokiaDeviceFlashLights),
        (DEVICE_CONTROL, b"getUserInactivityTime", b"()I") => {
            Some(NativeId::NokiaDeviceGetUserInactivityTime)
        }
        (DEVICE_CONTROL, b"resetUserInactivityTime", b"()V") => {
            Some(NativeId::NokiaDeviceResetUserInactivityTime)
        }
        (b"com/nokia/mid/ui/Clipboard", b"copyToClipboard", b"(Ljava/lang/String;)V") => {
            Some(NativeId::NokiaClipboardCopy)
        }
        (b"com/nokia/mid/ui/NokiaTouchDispatcher", b"nativeIsMultitouchSupported", b"()Z") => {
            Some(NativeId::NokiaTouchIsSupported)
        }
        (M3G_G3D, b"nativeBindTarget", b"(Ljavax/microedition/lcdui/Graphics;III[BZI[I)V") => {
            Some(NativeId::M3gBindTarget)
        }
        (M3G_G3D, b"nativeReleaseTarget", b"(Ljavax/microedition/lcdui/Graphics;I[B)V") => {
            Some(NativeId::M3gReleaseTarget)
        }
        (M3G_G3D, b"nativeClear", b"(IIIIZIZIII[BIIIIII)V") => Some(NativeId::M3gClear),
        (M3G_G3D, b"nativeDrawBatch", b"([I[F[B[S[B[S[B[B[S[B[S[I[B[B)V") => {
            Some(NativeId::M3gDrawBatch)
        }
        (b"javax/microedition/m3g/Loader", b"nativeZlibInflate", b"([BIII)[B") => {
            Some(NativeId::M3gZlibInflate)
        }
        (EGL, b"nativeTargetInfo", b"(Ljavax/microedition/lcdui/Graphics;[I)I") => {
            Some(NativeId::GlesTargetInfo)
        }
        (EGL, b"nativeMaxPixels", b"()I") => Some(NativeId::GlesMaxPixels),
        (EGL, b"nativeSameTarget", b"(Ljava/lang/Object;Ljavax/microedition/lcdui/Graphics;)Z") => {
            Some(NativeId::GlesSameTarget)
        }
        (EGL, b"nativeCanDraw", b"(Ljava/lang/Object;)Z") => Some(NativeId::GlesCanDraw),
        (EGL, b"nativeCopy", b"(Ljava/lang/Object;Ljava/lang/Object;II)Z") => {
            Some(NativeId::GlesCopy)
        }
        (GLES, b"nativeClear", b"(Ljava/lang/Object;[F[IIIF)Z") => Some(NativeId::GlesClear),
        (GLES, b"nativeDraw", b"(Ljava/lang/Object;[F[I[F[FII[F[F[B[SI[[Ljava/lang/Object;)Z") => {
            Some(NativeId::GlesDraw)
        }
        (GLES, b"downsample", b"([B[BIII)V") => Some(NativeId::GlesDownsample),
        (GLES, b"nativeRead", b"(Ljava/lang/Object;IIII[I)Z") => Some(NativeId::GlesRead),
        (MASCOT, b"targetPixels", b"(Ljavax/microedition/lcdui/Graphics;)I") => {
            Some(NativeId::MascotTargetPixels)
        }
        (MASCOT_TEXTURE, b"validBitmap", b"([B)Z") => Some(NativeId::MascotValidBitmap),
        (MASCOT_FIGURE, b"load", b"([B)[I") => Some(NativeId::MascotLoadFigure),
        (MASCOT_ACTION, b"load", b"([B)[I") => Some(NativeId::MascotLoadActionTable),
        (
            MASCOT,
            b"drawModel",
            b"(Ljavax/microedition/lcdui/Graphics;[F[I[I[IIILjava/lang/Object;[BZ)Z",
        ) => Some(NativeId::MascotDrawFigure),
        (MASCOT, b"drawBatch", b"(Ljavax/microedition/lcdui/Graphics;[F[I[I[I[I[I[B[BZ)Z") => {
            Some(NativeId::MascotDraw)
        }
        _ => super::vfs::resolve(owner, name, descriptor),
    }
}
