// SPDX-License-Identifier: GPL-3.0-only
package org.kilox.android

import android.content.Context
import android.view.Gravity
import android.view.MotionEvent
import android.view.View
import android.widget.Button
import android.widget.LinearLayout
import android.widget.Space

internal class GuestKeypad(context: Context, private val send: (Int, Boolean) -> Unit) :
    LinearLayout(context) {
    private val touchKeys = mutableSetOf<Int>()
    private val hardwareKeys = mutableSetOf<Int>()
    private val buttons = mutableListOf<KeyButton>()
    var directional = false
        private set

    init {
        orientation = VERTICAL
        gravity = Gravity.CENTER_VERTICAL
        showDirections(false)
    }

    fun showDirections(value: Boolean) {
        for (button in buttons) button.release()
        buttons.clear()
        removeAllViews()
        directional = value
        val toggle = Button(context).apply {
            text = if (directional) "Use numbers" else "Use D-pad"
            setOnClickListener { showDirections(!directional) }
        }
        row(KeyButton("L", -6, "Left Softkey"), toggle, KeyButton("R", -7, "Right Softkey"))
        if (directional) {
            row(null, KeyButton("↑", -1, "Up"), null)
            row(KeyButton("←", -3, "Left"), KeyButton("OK", -5, "Fire"), KeyButton("→", -4, "Right"))
            row(null, KeyButton("↓", -2, "Down"), null)
        } else {
            row(digit('1'), digit('2'), digit('3'))
            row(digit('4'), digit('5'), digit('6'))
            row(digit('7'), digit('8'), digit('9'))
            row(digit('*'), digit('0'), digit('#'))
        }
    }

    fun releaseAll() {
        for (button in buttons) button.release()
        for (key in hardwareKeys) send(key, false)
        hardwareKeys.clear()
    }

    fun hardware(key: Int, pressed: Boolean) = transition(hardwareKeys, touchKeys, key, pressed)

    private fun transition(keys: MutableSet<Int>, other: Set<Int>, key: Int, pressed: Boolean) {
        val changed = if (pressed) keys.add(key) else keys.remove(key)
        if (changed && key !in other) send(key, pressed)
    }

    private fun digit(label: Char) = KeyButton(label.toString(), label.code)

    private fun row(vararg keys: View?) {
        addView(LinearLayout(context).apply {
            for (button in keys) {
                if (button is KeyButton) buttons.add(button)
                addView(button ?: Space(context), LayoutParams(0, -2, 1f))
            }
        })
    }

    private inner class KeyButton(label: String, private val key: Int, description: String? = null) :
        Button(this@GuestKeypad.context) {
        private var pointer = -1

        init {
            text = label
            contentDescription = description
            setOnClickListener {
                // Accessibility click actions have no touch gesture to deliver the transitions.
                if (pointer == -1) {
                    transition(touchKeys, hardwareKeys, key, true)
                    transition(touchKeys, hardwareKeys, key, false)
                }
            }
            setOnTouchListener { _, event ->
                when (event.actionMasked) {
                    MotionEvent.ACTION_DOWN -> {
                        pointer = event.getPointerId(0)
                        isPressed = true
                        transition(touchKeys, hardwareKeys, key, true)
                    }
                    MotionEvent.ACTION_UP, MotionEvent.ACTION_POINTER_UP -> {
                        if (event.getPointerId(event.actionIndex) == pointer) {
                            performClick()
                            release()
                        }
                    }
                    MotionEvent.ACTION_CANCEL -> release()
                }
                true
            }
        }

        fun release() {
            if (pointer == -1) return
            pointer = -1
            isPressed = false
            transition(touchKeys, hardwareKeys, key, false)
        }
    }
}
