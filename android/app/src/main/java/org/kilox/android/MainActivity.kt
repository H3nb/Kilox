// SPDX-License-Identifier: GPL-3.0-only
package org.kilox.android

import android.app.Activity
import android.content.pm.ApplicationInfo
import android.os.Bundle
import android.view.KeyEvent
import android.widget.Button
import android.widget.LinearLayout
import android.widget.TextView

class MainActivity : Activity() {
    private lateinit var emulation: Emulation
    private lateinit var guestSurface: GuestSurface
    private lateinit var status: TextView

    override fun onCreate(savedInstanceState: Bundle?) {
        super.onCreate(savedInstanceState)
        val debug = applicationInfo.flags and ApplicationInfo.FLAG_DEBUGGABLE != 0
        val mode = if (debug) intent.getStringExtra("kilox_probe") else null
        val scale = intent.getIntExtra("kilox_scale", 0)
        val mixed = intent.getStringExtra("kilox_fixture") == "mixed"
        guestSurface = GuestSurface(
            this, { x, y, action -> emulation.pointer(x, y, action) },
            { surface, width, height -> emulation.surfaceChanged(surface, width, height) },
            { emulation.surfaceDestroyed() }
        )
        status = TextView(this).apply { text = "Kilox MIDlet" }
        val buttons = LinearLayout(this).apply {
            orientation = LinearLayout.HORIZONTAL
            keypad("2", '2'.code)
            keypad("4", '4'.code)
            keypad("5", '5'.code)
            keypad("6", '6'.code)
            keypad("8", '8'.code)
            addView(Button(this@MainActivity).apply {
                text = "Close"
                setOnClickListener { finish() }
            })
        }
        setContentView(LinearLayout(this).apply {
            orientation = LinearLayout.VERTICAL
            addView(status)
            addView(guestSurface, LinearLayout.LayoutParams(-1, 0, 1f))
            addView(buttons)
            // Target 36 opts into edge-to-edge. Keep controls clear of system bars.
            setOnApplyWindowInsetsListener { view, insets ->
                @Suppress("DEPRECATION")
                view.setPadding(insets.systemWindowInsetLeft, insets.systemWindowInsetTop,
                    insets.systemWindowInsetRight, insets.systemWindowInsetBottom)
                insets
            }
        })
        emulation = Emulation(applicationContext, guestSurface, scale, mixed, mode) { message ->
            runOnUiThread { status.text = message }
        }
    }

    private fun LinearLayout.keypad(label: String, key: Int) {
        addView(Button(this@MainActivity).apply {
            text = label
            minWidth = 0
            minimumWidth = 0
            setOnClickListener {
                emulation.key(key, true)
                emulation.key(key, false)
            }
        }, LinearLayout.LayoutParams(0, -2, 1f))
    }

    override fun onResume() {
        super.onResume()
        emulation.resume()
    }

    override fun onPause() {
        guestSurface.cancelTouch()
        emulation.pause()
        super.onPause()
    }

    override fun onDestroy() {
        emulation.shutdown()
        super.onDestroy()
    }

    override fun dispatchKeyEvent(event: KeyEvent): Boolean {
        val key = when (event.keyCode) {
            in KeyEvent.KEYCODE_0..KeyEvent.KEYCODE_9 -> '0'.code + event.keyCode - KeyEvent.KEYCODE_0
            KeyEvent.KEYCODE_DPAD_UP -> -1
            KeyEvent.KEYCODE_DPAD_DOWN -> -2
            KeyEvent.KEYCODE_DPAD_LEFT -> -3
            KeyEvent.KEYCODE_DPAD_RIGHT -> -4
            KeyEvent.KEYCODE_DPAD_CENTER -> -5
            else -> return super.dispatchKeyEvent(event)
        }
        when (event.action) {
            KeyEvent.ACTION_DOWN -> if (event.repeatCount == 0) emulation.key(key, true)
            KeyEvent.ACTION_UP -> emulation.key(key, false)
        }
        return true
    }
}
