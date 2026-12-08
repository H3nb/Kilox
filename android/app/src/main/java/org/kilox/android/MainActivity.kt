// SPDX-License-Identifier: GPL-3.0-only
package org.kilox.android

import android.app.Activity
import android.app.AlertDialog
import android.content.ActivityNotFoundException
import android.content.Intent
import android.content.pm.ApplicationInfo
import android.content.res.Configuration
import android.net.Uri
import android.os.Bundle
import android.util.Log
import android.view.KeyEvent
import android.widget.Button
import android.widget.FrameLayout
import android.widget.LinearLayout
import android.widget.TextView
import java.util.concurrent.Executors

class MainActivity : Activity() {
    private val loader = Executors.newSingleThreadExecutor()
    private var emulation: Emulation? = null
    private var guestSurface: GuestSurface? = null
    private lateinit var gameArea: LinearLayout
    private lateinit var guestContainer: FrameLayout
    private lateinit var status: TextView
    private lateinit var keypad: GuestKeypad
    private lateinit var open: Button
    private lateinit var renderer: Button
    private lateinit var soundFont: Button
    private var source: JarSource = JarSource.Fixture(false)
    private var scale = 0
    private var mode: String? = null
    private var resumed = false

    override fun onCreate(savedInstanceState: Bundle?) {
        super.onCreate(savedInstanceState)
        val debug = applicationInfo.flags and ApplicationInfo.FLAG_DEBUGGABLE != 0
        mode = if (debug) intent.getStringExtra("kilox_probe") else null
        scale = savedInstanceState?.getInt("scale") ?: intent.getIntExtra("kilox_scale", 0)
        val privateJar = if (debug) intent.getStringExtra("kilox_jar") else null
        val document = savedInstanceState?.getString("document")
        source = when {
            document != null -> JarSource.Document(Uri.parse(document))
            privateJar != null -> JarSource.PrivateFile(privateJar)
            else -> JarSource.Fixture(intent.getStringExtra("kilox_fixture") == "mixed")
        }

        guestContainer = FrameLayout(this)
        status = TextView(this)
        keypad = GuestKeypad(this) { key, pressed -> emulation?.key(key, pressed) }
        if (savedInstanceState?.getBoolean("directional") == true) keypad.showDirections(true)
        gameArea = LinearLayout(this).apply {
            addView(guestContainer)
            addView(keypad)
        }
        arrangeGameArea(resources.configuration)
        open = Button(this).apply {
            text = "Open JAR"
            setOnClickListener { pickDocument(OPEN_JAR) }
        }
        renderer = Button(this).apply {
            setOnClickListener {
                val scales = intArrayOf(0, 1, 2, 3, 4, 6, 8, 12, 16)
                val labels = Array(scales.size) { i ->
                    val s = scales[i]
                    if (s == 0) "SW (1x)" else "GPU ${s}x"
                }
                AlertDialog.Builder(this@MainActivity).setTitle("Renderer & Scale")
                    .setItems(labels) { _, selected ->
                        switchGuest(source, scales[selected])
                    }.show()
            }
        }
        soundFont = Button(this).apply {
            text = "SoundFont"
            setOnClickListener {
                AlertDialog.Builder(this@MainActivity).setTitle("SoundFont")
                    .setItems(arrayOf("Choose .sf2", "Use default")) { _, selected ->
                        if (selected == 0) pickDocument(OPEN_SOUNDFONT) else changeSoundFont(null)
                    }.show()
            }
        }
        val toolbar = LinearLayout(this).apply {
            addView(open, LinearLayout.LayoutParams(0, -2, 1f))
            addView(renderer, LinearLayout.LayoutParams(0, -2, 1f))
            addView(soundFont, LinearLayout.LayoutParams(0, -2, 1f))
            addView(Button(this@MainActivity).apply {
                text = "Close"
                setOnClickListener { finish() }
            }, LinearLayout.LayoutParams(0, -2, 1f))
        }
        setContentView(LinearLayout(this).apply {
            orientation = LinearLayout.VERTICAL
            addView(toolbar)
            addView(status)
            addView(gameArea, LinearLayout.LayoutParams(-1, 0, 1f))
            setOnApplyWindowInsetsListener { view, insets ->
                @Suppress("DEPRECATION")
                view.setPadding(insets.systemWindowInsetLeft, insets.systemWindowInsetTop,
                    insets.systemWindowInsetRight, insets.systemWindowInsetBottom)
                insets
            }
        })
        switchGuest(source, scale)
    }

    @Suppress("DEPRECATION") // The platform result API needs no additional AndroidX dependency.
    private fun pickDocument(request: Int) {
        val picker = Intent(Intent.ACTION_OPEN_DOCUMENT).apply {
            addCategory(Intent.CATEGORY_OPENABLE)
            // Documents providers may classify JARs and SF2 files as generic binary data.
            type = "*/*"
        }
        try {
            startActivityForResult(picker, request)
        } catch (_: ActivityNotFoundException) {
            status.text = "No document picker is available"
        }
    }

    @Deprecated("Platform result callback for the document picker")
    override fun onActivityResult(requestCode: Int, resultCode: Int, data: Intent?) {
        @Suppress("DEPRECATION")
        super.onActivityResult(requestCode, resultCode, data)
        if (resultCode != RESULT_OK) return
        val document = data?.data ?: return
        when (requestCode) {
            OPEN_JAR -> switchGuest(JarSource.Document(document), scale)
            OPEN_SOUNDFONT -> changeSoundFont(document)
        }
    }

    private fun changeSoundFont(document: Uri?) {
        setControlsEnabled(false)
        status.text = "Preparing SoundFont…"
        val context = applicationContext
        load({ updateSoundFont(context, document) }) { result ->
            result.fold(onSuccess = { switchGuest(source, scale) }, onFailure = { failure ->
                Log.e(KILOX_LOG, "SoundFont import failed", failure)
                status.text = failure.message ?: "SoundFont could not be opened"
                setControlsEnabled(true)
            })
        }
    }

    private fun switchGuest(nextSource: JarSource, nextScale: Int) {
        setControlsEnabled(false)
        renderer.text = if (nextScale == 0) "SW" else "GPU ${nextScale}x"
        status.text = "Opening JAR…"
        val context = applicationContext
        val probe = when {
            mode == "benchmark" && (nextSource as? JarSource.Fixture)?.mixed != true -> null
            nextSource is JarSource.Fixture || mode == "playtest" -> mode
            else -> null
        }
        load({ nextSource.load(context, probe == "bad-jar") }) { result ->
            result.fold(onSuccess = { jar ->
                source = nextSource
                scale = nextScale
                closeGuest {
                    if (!isFinishing && !isDestroyed) {
                        startGuest(jar, probe)
                        setControlsEnabled(true)
                    }
                }
            }, onFailure = { failure ->
                Log.e(KILOX_LOG, "JAR open failed", failure)
                status.text = failure.message ?: "JAR could not be opened"
                setControlsEnabled(true)
            })
        }
    }

    private fun <T> load(read: () -> T, done: (Result<T>) -> Unit) {
        loader.execute {
            // A document provider can block. Keep the surface owner able to detach.
            val result = try {
                Result.success(read())
            } catch (failure: Exception) {
                Result.failure(failure)
            } catch (failure: LinkageError) {
                Result.failure(failure)
            }
            runOnUiThread { if (!isFinishing && !isDestroyed) done(result) }
        }
    }

    private fun setControlsEnabled(enabled: Boolean) {
        renderer.text = if (scale == 0) "SW" else "GPU ${scale}x"
        renderer.isEnabled = enabled
        open.isEnabled = enabled
        soundFont.isEnabled = enabled
    }

    private fun startGuest(jar: LoadedJar, probe: String?) {
        lateinit var owner: Emulation
        val view = GuestSurface(
            this, { x, y, action -> owner.pointer(x, y, action) },
            { surface, width, height -> owner.surfaceChanged(surface, width, height) },
            { owner.surfaceDestroyed() }
        )
        val selected = soundFontFile(this).takeIf { it.isFile }
        owner = Emulation(view, scale, jar, selected?.absolutePath, probe) { message ->
            runOnUiThread { if (emulation === owner) status.text = message }
        }
        emulation = owner
        guestSurface = view
        guestContainer.addView(view, FrameLayout.LayoutParams(-1, -1))
        if (resumed) owner.resume()
    }

    private fun releaseInput() {
        keypad.releaseAll()
        guestSurface?.cancelTouch()
    }

    private fun closeGuest(afterClose: () -> Unit = {}) {
        releaseInput()
        val previous = emulation
        emulation = null
        guestSurface = null
        // Recreate the producer surface when switching between Canvas and Vulkan.
        guestContainer.removeAllViews()
        if (previous == null) afterClose()
        else previous.shutdown { runOnUiThread { afterClose() } }
    }

    override fun onSaveInstanceState(outState: Bundle) {
        super.onSaveInstanceState(outState)
        outState.putInt("scale", scale)
        outState.putBoolean("directional", keypad.directional)
        (source as? JarSource.Document)?.let { outState.putString("document", it.uri.toString()) }
    }

    override fun onResume() {
        super.onResume()
        resumed = true
        emulation?.resume()
    }

    override fun onPause() {
        resumed = false
        releaseInput()
        emulation?.pause()
        super.onPause()
    }

    override fun onDestroy() {
        loader.shutdownNow()
        closeGuest()
        super.onDestroy()
    }

    override fun onWindowFocusChanged(hasFocus: Boolean) {
        super.onWindowFocusChanged(hasFocus)
        if (!hasFocus) releaseInput()
    }

    override fun onConfigurationChanged(newConfig: Configuration) {
        super.onConfigurationChanged(newConfig)
        releaseInput()
        arrangeGameArea(newConfig)
    }

    private fun arrangeGameArea(config: Configuration) {
        val landscape = config.orientation == Configuration.ORIENTATION_LANDSCAPE
        gameArea.orientation = if (landscape) LinearLayout.HORIZONTAL else LinearLayout.VERTICAL
        if (landscape) {
            guestContainer.layoutParams = LinearLayout.LayoutParams(0, -1, 1f)
            val keypadWidth = (280 * resources.displayMetrics.density).toInt()
            keypad.layoutParams = LinearLayout.LayoutParams(keypadWidth, -1)
        } else {
            guestContainer.layoutParams = LinearLayout.LayoutParams(-1, 0, 1f)
            keypad.layoutParams = LinearLayout.LayoutParams(-1, -2)
        }
    }

    override fun dispatchKeyEvent(event: KeyEvent): Boolean {
        val key = when (event.keyCode) {
            in KeyEvent.KEYCODE_0..KeyEvent.KEYCODE_9 -> '0'.code + event.keyCode - KeyEvent.KEYCODE_0
            in KeyEvent.KEYCODE_NUMPAD_0..KeyEvent.KEYCODE_NUMPAD_9 -> '0'.code + event.keyCode - KeyEvent.KEYCODE_NUMPAD_0
            KeyEvent.KEYCODE_STAR, KeyEvent.KEYCODE_NUMPAD_MULTIPLY -> '*'.code
            KeyEvent.KEYCODE_POUND -> '#'.code
            KeyEvent.KEYCODE_DPAD_UP -> -1
            KeyEvent.KEYCODE_DPAD_DOWN -> -2
            KeyEvent.KEYCODE_DPAD_LEFT -> -3
            KeyEvent.KEYCODE_DPAD_RIGHT -> -4
            KeyEvent.KEYCODE_DPAD_CENTER -> -5
            KeyEvent.KEYCODE_SOFT_LEFT, KeyEvent.KEYCODE_F1 -> -6
            KeyEvent.KEYCODE_SOFT_RIGHT, KeyEvent.KEYCODE_F2 -> -7
            else -> return super.dispatchKeyEvent(event)
        }
        when (event.action) {
            KeyEvent.ACTION_DOWN -> if (event.repeatCount == 0) keypad.hardware(key, true)
            KeyEvent.ACTION_UP -> keypad.hardware(key, false)
        }
        return true
    }

    private companion object {
        const val OPEN_JAR = 1
        const val OPEN_SOUNDFONT = 2
    }
}
