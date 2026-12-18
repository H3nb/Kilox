// SPDX-License-Identifier: GPL-3.0-only
package org.kilox.android

import android.view.Surface

internal object NativeEngine {
    const val ACTIVE = 1
    const val PAUSED = 2
    const val DESTROYED = 3

    const val START = 0
    const val PAUSE = 1
    const val DESTROY = 2

    const val PRESS = 0
    const val DRAG = 1
    const val RELEASE = 2

    init {
        System.loadLibrary("kilox_android")
    }

    @JvmStatic external fun archiveLimit(): Int
    @JvmStatic external fun soundFontLimit(): Long
    @JvmStatic external fun validateSoundFont(path: String)
    @JvmStatic external fun create(
        jar: ByteArray, storagePath: String, width: Int, height: Int, sampleRate: Int,
        surface: Surface, surfaceWidth: Int, surfaceHeight: Int, scale: Int, soundFontPath: String?
    ): Long
    @JvmStatic external fun rendererInfo(handle: Long): String
    @JvmStatic external fun setSurface(handle: Long, surface: Surface?, width: Int, height: Int)
    @JvmStatic external fun drawGpu(handle: Long): Boolean
    @JvmStatic external fun takeGpuWarning(handle: Long): String?
    @JvmStatic external fun gpuStats(handle: Long): String
    @JvmStatic external fun destroyGpuForTest(handle: Long)
    @JvmStatic external fun boot(handle: Long, elapsedNs: Long): Boolean
    @JvmStatic external fun stepFrame(handle: Long, elapsedNs: Long, pixels: IntArray?): Int
    @JvmStatic external fun sendKey(handle: Long, key: Int, pressed: Boolean)
    @JvmStatic external fun sendPointer(handle: Long, x: Int, y: Int, action: Int)
    @JvmStatic external fun setPaused(handle: Long, paused: Boolean)
    @JvmStatic external fun requestLifecycle(handle: Long, command: Int)
    @JvmStatic external fun pullAudioPcm(handle: Long, output: ShortArray)
    @JvmStatic external fun close(handle: Long)
}
