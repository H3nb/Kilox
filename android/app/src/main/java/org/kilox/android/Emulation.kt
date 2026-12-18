// SPDX-License-Identifier: GPL-3.0-only
package org.kilox.android

import android.graphics.Bitmap
import android.os.Handler
import android.os.HandlerThread
import android.util.Log
import android.view.Surface
import java.util.concurrent.CountDownLatch

internal const val KILOX_LOG = "KiloxAndroid"
private const val FRAME_NS = 1_000_000_000L / FRAME_HZ

internal class Emulation(
    private val surface: GuestSurface,
    private val scale: Int,
    jar: LoadedJar,
    private val soundFontPath: String?,
    private val mode: String?,
    private val reportStatus: (String) -> Unit
) {
    private val thread = HandlerThread("Kilox VM").apply { start() }
    private val worker = Handler(thread.looper)

    // Everything from here down, including the token and staging buffers, is
    // accessed on the owner thread. Activity callbacks only post work.
    private var pendingJar: LoadedJar? = jar
    private var handle = 0L
    private var ready = false
    private var guestState = 0
    private var advanceStart = false
    private var foreground = false
    private var closed = false
    private var useGpu = false
    private var window: Surface? = null
    private var windowWidth = 0
    private var windowHeight = 0
    private var gpuFrameReported = false
    private var lastWarningPoll = 0L
    private var previous = 0L
    private var deadline = 0L
    private var bitmap: Bitmap? = null
    private val pixels = IntArray(LOGICAL_WIDTH * LOGICAL_HEIGHT)
    private var audio: PcmOutput? = null
    private var lastProof = -1
    private var rendererStatus = ""
    private val benchmark = if (mode == "benchmark") FrameBenchmark() else null
    private val playtestWork = if (mode == "playtest") FrameBenchmark() else null
    private val playtestCadence = if (mode == "playtest") FrameBenchmark() else null
    private var lastPosted = 0L
    private val tick = Runnable { guarded { frame() } }

    fun resume() = dispatch {
        if (foreground) return@dispatch
        foreground = true
        if (handle == 0L) {
            openIfReady()
        } else {
            NativeEngine.setPaused(handle, false)
            Log.i(KILOX_LOG, "Host resumed")
            startTicks()
        }
    }

    private fun startTicks() {
        audio?.resume()
        previous = System.nanoTime()
        deadline = previous
        lastPosted = 0L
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

    fun surfaceChanged(newWindow: Surface, width: Int, height: Int) = dispatch {
        window = newWindow
        windowWidth = width
        windowHeight = height
        if (handle != 0L && useGpu) {
            NativeEngine.setSurface(handle, newWindow, width, height)
            gpuFrameReported = false
        } else if (handle == 0L) {
            openIfReady()
        }
        Log.i(KILOX_LOG, "Surface changed: ${width}x${height}")
    }

    fun surfaceDestroyed() {
        // Android may destroy the producer as soon as this callback returns.
        // Detach on the owner after any in-progress presentation, with no UI
        // drawing lock held and no dependency on a callback to the main thread.
        val detached = CountDownLatch(1)
        if (worker.post {
            try {
                guarded {
                    window = null
                    windowWidth = 0
                    windowHeight = 0
                    if (handle != 0L && useGpu) NativeEngine.setSurface(handle, null, 0, 0)
                }
            } finally {
                detached.countDown()
            }
        }) {
            var interrupted = false
            while (true) {
                try {
                    detached.await()
                    break
                } catch (_: InterruptedException) {
                    interrupted = true
                }
            }
            if (interrupted) Thread.currentThread().interrupt()
        }
    }

    fun key(code: Int, pressed: Boolean) = dispatch {
        if (foreground && ready) {
            NativeEngine.sendKey(handle, code, pressed)
            if (mode == "proof" || mode == "playtest") {
                Log.i(KILOX_LOG, "Key dispatched: code=$code pressed=$pressed")
            }
        }
    }

    fun pointer(x: Int, y: Int, action: Int) = dispatch {
        if (foreground && ready) {
            NativeEngine.sendPointer(handle, x, y, action)
            if (mode == "playtest" && action != NativeEngine.DRAG) {
                Log.i(KILOX_LOG, "Pointer dispatched: x=$x y=$y action=$action")
            }
        }
    }

    fun shutdown(afterClose: () -> Unit) {
        if (!worker.post {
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
                try {
                    release()
                } finally {
                    afterClose()
                }
            }
        }) afterClose()
    }

    private fun dispatch(action: () -> Unit) {
        worker.post { guarded(action) }
    }

    private fun guarded(action: () -> Unit) {
        if (closed) return
        try {
            action()
        } catch (failure: Exception) {
            Log.e(KILOX_LOG, "Host error", failure)
            reportStatus(failure.message ?: failure.javaClass.simpleName)
            release()
        } catch (failure: LinkageError) {
            Log.e(KILOX_LOG, "Native library unavailable", failure)
            reportStatus(failure.message ?: failure.javaClass.simpleName)
            release()
        }
    }

    private fun openIfReady() {
        val initialWindow = window ?: return
        if (!foreground || windowWidth <= 0 || windowHeight <= 0 || !initialWindow.isValid) return
        val jar = checkNotNull(pendingJar)
        pendingJar = null
        handle = NativeEngine.create(
            jar.bytes, jar.storagePath, LOGICAL_WIDTH, LOGICAL_HEIGHT, AUDIO_RATE,
            initialWindow, windowWidth, windowHeight, scale, soundFontPath
        )
        val info = NativeEngine.rendererInfo(handle)
        Log.i(KILOX_LOG, info)
        if (soundFontPath != null) Log.i(KILOX_LOG, "SoundFont loaded")
        useGpu = info.startsWith("GPU ready:")
        rendererStatus = when {
            useGpu -> "Running · GPU ${scale}x"
            info.startsWith("Software fallback:") -> info
            else -> "Running · SW"
        }
        if (mode == "bad-input") NativeEngine.sendPointer(handle, 0, 0, -1)
        if (!useGpu) bitmap = Bitmap.createBitmap(LOGICAL_WIDTH, LOGICAL_HEIGHT, Bitmap.Config.ARGB_8888)
        audio = PcmOutput(mode == "proof" || mode == "playtest")
        startTicks()
    }

    private fun frame() {
        if (!foreground) return
        val now = System.nanoTime()
        val elapsed = now - previous
        previous = now
        if (!ready && NativeEngine.boot(handle, elapsed)) {
            ready = true
            Log.i(KILOX_LOG, "MIDlet booted")
            reportStatus(if (soundFontPath == null) rendererStatus else "$rendererStatus · SoundFont")
        }
        if (ready) {
            if (advanceStart && guestState == NativeEngine.PAUSED) {
                NativeEngine.requestLifecycle(handle, NativeEngine.START)
                advanceStart = false
            }
            // Boot already drove the first tick. Present and pump without
            // advancing the virtual clock twice.
            val frameElapsed = if (guestState == 0) 0 else elapsed
            val measure = benchmark != null && window != null && !benchmark.finished
            if (measure) {
                // The mixed fixture repaints on pointer input. Never send x=120,
                // which intentionally exercises a different guest readback path.
                val x = 8 + benchmark.index % 12
                NativeEngine.sendPointer(handle, x, 12, NativeEngine.PRESS)
                NativeEngine.sendPointer(handle, x, 12, NativeEngine.RELEASE)
            }
            guestState = NativeEngine.stepFrame(handle, frameElapsed, if (useGpu) null else pixels)
            if (guestState == NativeEngine.DESTROYED) {
                Log.i(KILOX_LOG, "MIDlet exited")
                reportStatus("MIDlet exited")
                release()
                return
            }
            val posted = if (useGpu) {
                val presented = NativeEngine.drawGpu(handle)
                if (lastWarningPoll == 0L || now - lastWarningPoll >= 1_000_000_000L) {
                    lastWarningPoll = now
                    NativeEngine.takeGpuWarning(handle)?.let { message ->
                        Log.w(KILOX_LOG, message)
                        reportStatus(message)
                    }
                }
                if (presented && !gpuFrameReported) {
                    Log.i(KILOX_LOG, "GPU frame posted: ${NativeEngine.gpuStats(handle)}")
                    gpuFrameReported = true
                    if (mode == "device-loss") NativeEngine.destroyGpuForTest(handle)
                }
                presented
            } else {
                val image = checkNotNull(bitmap)
                image.setPixels(pixels, 0, LOGICAL_WIDTH, 0, 0, LOGICAL_WIDTH, LOGICAL_HEIGHT)
                val presented = surface.present(image)
                if (presented && mode == "proof") frameProof()
                presented
            }
            audio?.pump(handle)
            if (measure && posted) {
                benchmark?.add(System.nanoTime() - now)?.let { summary ->
                    Log.i(KILOX_LOG, "Frame benchmark: $summary ${NativeEngine.gpuStats(handle)}")
                }
            }
            if (posted && playtestWork != null) {
                val postedAt = System.nanoTime()
                playtestWork.add(postedAt - now)?.let {
                    Log.i(KILOX_LOG, "Playtest frame work: $it ${NativeEngine.gpuStats(handle)}")
                    playtestWork.reset()
                }
                playtestCadence?.add(if (lastPosted == 0L) 0 else postedAt - lastPosted)?.let {
                    Log.i(KILOX_LOG, "Playtest frame interval: $it")
                    playtestCadence.reset()
                }
                lastPosted = postedAt
            }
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
        if (closed) return
        closed = true
        foreground = false
        pendingJar = null
        worker.removeCallbacks(tick)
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

private class FrameBenchmark {
    private val samples = LongArray(90)
    var index = 0
        private set
    val finished get() = index == samples.size + 20

    fun reset() {
        index = 0
    }

    fun add(nanos: Long): String? {
        if (index >= 20) samples[index - 20] = nanos
        index++
        if (!finished) return null
        samples.sort()
        return "n=${samples.size} medianNs=${samples[samples.size / 2]} p95Ns=${samples[85]}"
    }
}
