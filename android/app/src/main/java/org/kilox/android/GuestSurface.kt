// SPDX-License-Identifier: GPL-3.0-only
package org.kilox.android

import android.content.Context
import android.graphics.Bitmap
import android.graphics.Color
import android.graphics.Rect
import android.view.MotionEvent
import android.view.SurfaceHolder
import android.view.SurfaceView

internal const val LOGICAL_WIDTH = 240
internal const val LOGICAL_HEIGHT = 320

internal class GuestSurface(context: Context, private val pointer: (Int, Int, Int) -> Unit) :
    SurfaceView(context), SurfaceHolder.Callback {
    private val drawing = Any()
    private var available = false
    private val drawBounds = Rect()
    private val touchBounds = Rect()
    private var pointerId = -1
    private var touchX = 0
    private var touchY = 0

    init {
        contentDescription = "MIDlet display"
        holder.addCallback(this)
    }

    override fun surfaceCreated(holder: SurfaceHolder) {
        synchronized(drawing) { available = true }
    }

    override fun surfaceChanged(holder: SurfaceHolder, format: Int, width: Int, height: Int) = Unit

    override fun surfaceDestroyed(holder: SurfaceHolder) {
        synchronized(drawing) { available = false }
    }

    // Only hardware-independent Canvas work here. surfaceDestroyed waits for
    // an in-progress post to finish, independently of guest or audio progress.
    fun present(bitmap: Bitmap): Boolean = synchronized(drawing) {
        if (!available) return@synchronized false
        val canvas = holder.lockCanvas() ?: return@synchronized false
        try {
            fit(drawBounds, canvas.width, canvas.height)
            canvas.drawColor(Color.BLACK)
            canvas.drawBitmap(bitmap, null, drawBounds, null)
        } finally {
            holder.unlockCanvasAndPost(canvas)
        }
        true
    }

    override fun onTouchEvent(event: MotionEvent): Boolean {
        fit(touchBounds, width, height)
        if (touchBounds.isEmpty) return false
        when (event.actionMasked) {
            MotionEvent.ACTION_DOWN -> {
                val x = event.x
                val y = event.y
                if (x < touchBounds.left || x >= touchBounds.right ||
                    y < touchBounds.top || y >= touchBounds.bottom) return false
                pointerId = event.getPointerId(0)
                send(event, 0, NativeEngine.PRESS)
                return true
            }
            MotionEvent.ACTION_MOVE -> {
                val index = event.findPointerIndex(pointerId)
                if (index >= 0) send(event, index, NativeEngine.DRAG)
            }
            MotionEvent.ACTION_UP, MotionEvent.ACTION_POINTER_UP -> {
                val index = event.actionIndex
                if (event.getPointerId(index) == pointerId) {
                    send(event, index, NativeEngine.RELEASE)
                    pointerId = -1
                    performClick()
                }
            }
            MotionEvent.ACTION_CANCEL -> cancelTouch()
        }
        return true
    }

    override fun performClick(): Boolean = super.performClick()

    fun cancelTouch() {
        if (pointerId != -1) {
            pointerId = -1
            pointer(touchX, touchY, NativeEngine.RELEASE)
        }
    }

    private fun send(event: MotionEvent, index: Int, action: Int) {
        touchX = ((event.getX(index) - touchBounds.left) * LOGICAL_WIDTH / touchBounds.width())
            .toInt().coerceIn(0, LOGICAL_WIDTH - 1)
        touchY = ((event.getY(index) - touchBounds.top) * LOGICAL_HEIGHT / touchBounds.height())
            .toInt().coerceIn(0, LOGICAL_HEIGHT - 1)
        pointer(touchX, touchY, action)
    }

    private fun fit(out: Rect, width: Int, height: Int) {
        val fittedWidth = minOf(width, height * LOGICAL_WIDTH / LOGICAL_HEIGHT)
        val fittedHeight = minOf(height, width * LOGICAL_HEIGHT / LOGICAL_WIDTH)
        val left = (width - fittedWidth) / 2
        val top = (height - fittedHeight) / 2
        out.set(left, top, left + fittedWidth, top + fittedHeight)
    }
}
