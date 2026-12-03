// SPDX-License-Identifier: GPL-3.0-only
package org.kilox.android

import android.content.Context
import android.graphics.Bitmap
import android.os.Handler
import android.os.HandlerThread
import android.util.Log
import java.io.File

internal const val KILOX_LOG = "KiloxAndroid"
private const val FRAME_NS = 1_000_000_000L / FRAME_HZ

internal class Emulation(
    private val context: Context,
    private val surface: GuestSurface,
    private val proof: Boolean,
    private val mode: String?,
    private val reportError: (String) -> Unit
) {
    private val thread = HandlerThread("Kilox VM").apply { start() }
    private val worker = Handler(thread.looper)

    // Everything from here down, including the token and staging buffers, is
    // accessed on the owner thread. Activity callbacks only post work.
    private var handle = 0L
    private var ready = false
    private var guestState = 0
    private var advanceStart = false
    private var foreground = false
    private var previous = 0L
    private var deadline = 0L
    private var bitmap: Bitmap? = null
    private val pixels = IntArray(LOGICAL_WIDTH * LOGICAL_HEIGHT)
    private var audio: PcmOutput? = null
    private var lastProof = -1
    private val tick = Runnable { guarded { frame() } }

    fun resume() = dispatch {
        if (foreground) return@dispatch
        if (handle == 0L) open() else {
            NativeEngine.setPaused(handle, false)
            Log.i(KILOX_LOG, "Host resumed")
        }
        foreground = true
        audio?.resume()
        previous = System.nanoTime()
        deadline = previous
        worker.post(tick)
    }

    fun pause() = dispatch {
        if (!foreground) return@dispatch
        foreground = false
        worker.removeCallbacks(tick)
        audio?.pause()
        if (ready && guestState == NativeEngine.ACTIVE) {
            NativeEngine.requestLifecycle(handle, NativeEngine.PAUSE)
            guestState = NativeEngine.stepFrame(handle, 0, null)
            advanceStart = true
        }
        if (handle != 0L) NativeEngine.setPaused(handle, true)
        Log.i(KILOX_LOG, "Host paused (guest=$guestState)")
    }

    fun key(code: Int, pressed: Boolean) = dispatch {
        if (foreground && ready) NativeEngine.sendKey(handle, code, pressed)
    }

    fun pointer(x: Int, y: Int, action: Int) = dispatch {
        if (foreground && ready) NativeEngine.sendPointer(handle, x, y, action)
    }

    fun shutdown() {
        worker.post {
            try {
                if (ready && handle != 0L && guestState != NativeEngine.DESTROYED) {
                    NativeEngine.setPaused(handle, false)
                    NativeEngine.requestLifecycle(handle, NativeEngine.DESTROY)
                    guestState = NativeEngine.stepFrame(handle, 0, null)
                    if (guestState == NativeEngine.DESTROYED) {
                        Log.i(KILOX_LOG, "MIDlet destroyed")
                    } else {
                        Log.w(KILOX_LOG, "MIDlet destroy did not finish in the shutdown slice")
                    }
                }
            } catch (failure: RuntimeException) {
                Log.e(KILOX_LOG, "MIDlet shutdown failed", failure)
            } finally {
                release()
            }
        }
    }

    private fun dispatch(action: () -> Unit) {
        worker.post { guarded(action) }
    }

    private fun guarded(action: () -> Unit) {
        try {
            action()
        } catch (failure: Exception) {
            Log.e(KILOX_LOG, "Host error", failure)
            reportError(failure.message ?: failure.javaClass.simpleName)
            release()
        } catch (failure: LinkageError) {
            Log.e(KILOX_LOG, "Native library unavailable", failure)
            reportError(failure.message ?: failure.javaClass.simpleName)
            release()
        }
    }

    private fun open() {
        val jar = if (mode == "bad-jar") byteArrayOf(1, 2, 3) else
            context.assets.open("android-embedding.jar").use { it.readBytes() }
        val directory = File(context.filesDir, "embedding-rms")
        handle = NativeEngine.create(jar, directory.absolutePath, LOGICAL_WIDTH, LOGICAL_HEIGHT, AUDIO_RATE)
        if (mode == "bad-input") NativeEngine.sendPointer(handle, 0, 0, -1)
        bitmap = Bitmap.createBitmap(LOGICAL_WIDTH, LOGICAL_HEIGHT, Bitmap.Config.ARGB_8888)
        audio = PcmOutput(proof)
    }

    private fun frame() {
        if (!foreground) return
        val now = System.nanoTime()
        val elapsed = now - previous
        previous = now
        if (!ready && NativeEngine.boot(handle, elapsed)) {
            ready = true
            Log.i(KILOX_LOG, "MIDlet booted")
        }
        if (ready) {
            if (advanceStart && guestState == NativeEngine.PAUSED) {
                NativeEngine.requestLifecycle(handle, NativeEngine.START)
                advanceStart = false
            }
            // Boot already drove the first tick. Present and pump without
            // advancing the virtual clock twice.
            val frameElapsed = if (guestState == 0) 0 else elapsed
            guestState = NativeEngine.stepFrame(handle, frameElapsed, pixels)
            if (guestState == NativeEngine.DESTROYED) {
                Log.i(KILOX_LOG, "MIDlet exited")
                release()
                return
            }
            bitmap?.let {
                it.setPixels(pixels, 0, LOGICAL_WIDTH, 0, 0, LOGICAL_WIDTH, LOGICAL_HEIGHT)
                if (surface.present(it) && proof) frameProof()
            }
            audio?.pump(handle)
        }
        val after = System.nanoTime()
        deadline = maxOf(deadline + FRAME_NS, after)
        worker.postDelayed(tick, (deadline - after + 999_999) / 1_000_000)
    }

    private fun frameProof() {
        fun rgb(x: Int, y: Int) = pixels[y * LOGICAL_WIDTH + x] and 0xffffff
        if (rgb(32, 32) != 0x41baf2) return
        val rms = rgb(144, 32)
        if (rms and 0xffff00 != 0x902000) return
        val launches = rms and 255
        val keypad = rgb(32, 112) == 0xeabe33
        val touch = rgb(144, 112) == 0x43c780
        val resumed = rgb(32, 192) == 0xc760cb
        val state = launches * 8 + (if (keypad) 4 else 0) + (if (touch) 2 else 0) + (if (resumed) 1 else 0)
        if (state != lastProof) {
            lastProof = state
            Log.i(KILOX_LOG, "Frame posted: 240x320 rms=$launches keypad=$keypad touch=$touch resumed=$resumed")
        }
    }

    private fun release() {
        foreground = false
        worker.removeCallbacksAndMessages(null)
        try {
            audio?.close()
        } finally {
            try {
                if (handle != 0L) {
                    val token = handle
                    handle = 0
                    NativeEngine.close(token)
                    Log.i(KILOX_LOG, "Native handle closed")
                }
            } finally {
                bitmap?.recycle()
                thread.quitSafely()
            }
        }
    }
}
