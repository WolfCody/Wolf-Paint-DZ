package com.dzekiwolf.wolfpaintdz.ui.editor

import android.util.Log
import android.view.MotionEvent
import com.dzekiwolf.wolfpaintdz.core.DocumentHandle
import com.dzekiwolf.wolfpaintdz.core.NativeEngine
import kotlin.math.atan2
import kotlin.math.hypot

/**
 * Routes stylus input to the Rust brush engine and touch input to the viewport.
 *
 * Finger drawing is enabled by default, like common mobile painting apps. Turn it off
 * to make one-finger touches pan the canvas; two fingers always pan/zoom/rotate.
 * A stylus takes priority over fingers so an accidental palm contact cannot interrupt
 * or redirect the active pen stroke.
 */
class InputDispatcher(
    private val engine: NativeEngine,
    private val handle: DocumentHandle,
    private val onCanvasChanged: () -> Unit,
    touchDrawingEnabled: Boolean = true,
    private val onInputError: (Throwable) -> Unit = {},
) {
    var touchDrawingEnabled: Boolean = touchDrawingEnabled

    /**
     * False while the Rust image-import preview owns the canvas. Finger navigation
     * remains available; stylus/finger drawing is paused until the preview is cancelled.
     */
    var drawingEnabled: Boolean = true
        set(value) {
            if (field == value) return
            field = value
            if (!value) cancelAll()
        }

    private var disposed = false

    private val commandQueue = NativeCanvasCommandQueue(
        apply = ::applyNativeCommand,
        onApplied = onCanvasChanged,
        onFailure = { error ->
            Log.e(TAG, "Native canvas input command failed", error)
            // A failed memory-budget command rolls the preview back in Rust.
            // Schedule a redraw even though onApplied is skipped for this command.
            onCanvasChanged()
            onInputError(error)
        },
    )

    private fun submit(command: CanvasInputCommand) {
        if (!commandQueue.submit(command)) {
            Log.w(TAG, "Ignoring canvas input after the native command queue was closed")
        }
    }

    /** Enqueue history actions behind all pointer samples already submitted by this dispatcher. */
    fun undo() = submit(CanvasInputCommand.Undo)

    fun redo() = submit(CanvasInputCommand.Redo)

    /** Preserve FIFO ordering between the active input stream and layer edit locks. */
    fun setLayerLocked(layerId: Long, locked: Boolean, onApplied: () -> Unit) {
        submit(CanvasInputCommand.SetLayerLocked(layerId, locked, onApplied))
    }

    /**
     * Stops the active stroke, then creates the Rust preview behind all previously
     * accepted pointer commands. Returns false only when the queue is already closed.
     */
    fun beginImageImport(
        width: Int,
        height: Int,
        rgba: java.nio.ByteBuffer,
        onComplete: (Throwable?) -> Unit,
    ): Boolean {
        drawingEnabled = false
        val accepted = commandQueue.submit(
            CanvasInputCommand.BeginImageImport(width, height, rgba, onComplete),
        )
        if (!accepted) drawingEnabled = true
        return accepted
    }

    /** Cancels the preview in the same command stream as strokes and viewport input. */
    fun cancelImageImport(onComplete: (Throwable?) -> Unit): Boolean =
        commandQueue.submit(CanvasInputCommand.CancelImageImport(onComplete))

    private fun applyNativeCommand(command: CanvasInputCommand) {
        when (command) {
            is CanvasInputCommand.StrokeBegin ->
                engine.strokeBegin(handle, command.x, command.y, command.pressure)
            is CanvasInputCommand.StrokePoints ->
                engine.strokePoints(handle, command.points)
            CanvasInputCommand.StrokeEnd -> engine.strokeEnd(handle)
            CanvasInputCommand.StrokeCancel -> engine.strokeCancel(handle)
            is CanvasInputCommand.BeginImageImport -> {
                try {
                    engine.beginImageImport(handle, command.width, command.height, command.rgba)
                    command.onComplete(null)
                } catch (error: Exception) {
                    command.onComplete(error)
                    throw error
                }
            }
            is CanvasInputCommand.CancelImageImport -> {
                try {
                    engine.cancelImageImport(handle)
                    command.onComplete(null)
                } catch (error: Exception) {
                    command.onComplete(error)
                    throw error
                }
            }
            CanvasInputCommand.Undo -> engine.undo(handle)
            CanvasInputCommand.Redo -> engine.redo(handle)
            is CanvasInputCommand.SetLayerLocked -> {
                engine.setLayerLocked(handle, command.layerId, command.locked)
                command.onApplied()
            }
            is CanvasInputCommand.ViewportUpdate -> engine.viewportUpdate(
                handle = handle,
                panX = command.panX,
                panY = command.panY,
                zoom = command.zoom,
                rotDeg = command.rotationDegrees,
                pivotX = command.pivotX,
                pivotY = command.pivotY,
                screenW = 0,
                screenH = 0,
            )
        }
    }

    /** Stops accepting new input and drains already queued commands in order. */
    fun close() {
        if (disposed) return
        if (drawingPointerId != null) submit(CanvasInputCommand.StrokeCancel)
        drawingPointerId = null
        drawingToolType = null
        singleFingerPan = null
        gesturePointerIds = null
        disposed = true
        commandQueue.close()
    }

    private companion object {
        const val TAG = "DZP.InputDispatcher"
    }

    private var drawingPointerId: Int? = null
    private var drawingToolType: Int? = null
    private var singleFingerPan: Pair<Float, Float>? = null
    private var gesturePointerIds: Pair<Int, Int>? = null
    private var lastMidX = 0f
    private var lastMidY = 0f
    private var lastDistance = 1f
    private var lastAngle = 0f

    fun dispatch(event: MotionEvent): Boolean {
        if (disposed) return false
        return when (event.actionMasked) {
            MotionEvent.ACTION_DOWN -> handlePointerDown(event, 0)
            MotionEvent.ACTION_POINTER_DOWN -> handlePointerDown(event, event.actionIndex)
            MotionEvent.ACTION_MOVE -> handleMove(event)
            MotionEvent.ACTION_UP -> handlePointerUp(event, event.actionIndex)
            MotionEvent.ACTION_POINTER_UP -> handlePointerUp(event, event.actionIndex)
            MotionEvent.ACTION_CANCEL -> {
                cancelAll()
                true
            }
            else -> false
        }
    }

    private fun isStylus(event: MotionEvent, index: Int): Boolean {
        return when (event.getToolType(index)) {
            MotionEvent.TOOL_TYPE_STYLUS, MotionEvent.TOOL_TYPE_ERASER -> true
            else -> false
        }
    }

    private fun beginDrawing(event: MotionEvent, index: Int, pointerId: Int) {
        drawingPointerId = pointerId
        drawingToolType = event.getToolType(index)
        singleFingerPan = null
        gesturePointerIds = null
        submit(
            CanvasInputCommand.StrokeBegin(
                x = event.getX(index),
                y = event.getY(index),
                pressure = event.getPressure(index).coerceIn(0.01f, 1.0f),
            ),
        )
    }

    private fun handlePointerDown(event: MotionEvent, index: Int): Boolean {
        val pointerId = event.getPointerId(index)
        val stylus = isStylus(event, index)

        if (stylus) {
            // A temporary image preview owns the canvas until Cancel.
            if (!drawingEnabled) return true
            // If a finger stroke was underway, the pen takes over immediately.
            if (drawingPointerId != null) submit(CanvasInputCommand.StrokeCancel)
            beginDrawing(event, index, pointerId)
            return true
        }

        if (drawingPointerId != null) {
            if (drawingToolType == MotionEvent.TOOL_TYPE_STYLUS ||
                drawingToolType == MotionEvent.TOOL_TYPE_ERASER
            ) {
                // Ignore palm/finger contacts while a stylus owns the drawing stream.
                return true
            }

            // A second finger changes a finger stroke into a navigation gesture.
            submit(CanvasInputCommand.StrokeCancel)
            drawingPointerId = null
            drawingToolType = null
        }

        if (event.pointerCount == 1 && touchDrawingEnabled && drawingEnabled) {
            beginDrawing(event, index, pointerId)
        } else {
            setNavigationBaseline(event, (0 until event.pointerCount).toList())
        }
        return true
    }

    private fun handleMove(event: MotionEvent): Boolean {
        val activeDrawingId = drawingPointerId
        if (activeDrawingId != null) {
            val index = event.findPointerIndex(activeDrawingId)
            if (index >= 0) {
                val points = buildBatch(event, index)
                if (points.isNotEmpty()) submit(CanvasInputCommand.StrokePoints(points))
            }
            return true
        }

        if (event.pointerCount >= 2) {
            handleGestureMove(event)
        } else if (event.pointerCount == 1) {
            handleSingleFingerPan(event, 0)
        }
        return true
    }

    private fun handlePointerUp(event: MotionEvent, liftedIndex: Int): Boolean {
        val liftedId = event.getPointerId(liftedIndex)
        if (drawingPointerId == liftedId) {
            submit(CanvasInputCommand.StrokeEnd)
            drawingPointerId = null
            drawingToolType = null
        }

        // If a pen is still down, a lifted finger must not alter its input stream.
        if (drawingPointerId != null) return true

        val remaining = (0 until event.pointerCount).filter { it != liftedIndex }
        setNavigationBaseline(event, remaining)
        return true
    }

    private fun cancelAll() {
        if (drawingPointerId != null) submit(CanvasInputCommand.StrokeCancel)
        drawingPointerId = null
        drawingToolType = null
        singleFingerPan = null
        gesturePointerIds = null
    }

    private fun buildBatch(event: MotionEvent, pointerIndex: Int): FloatArray {
        val sampleCount = event.historySize + 1
        val points = FloatArray(sampleCount * 3)
        for (historyIndex in 0 until event.historySize) {
            val base = historyIndex * 3
            points[base] = event.getHistoricalX(pointerIndex, historyIndex)
            points[base + 1] = event.getHistoricalY(pointerIndex, historyIndex)
            points[base + 2] = event.getHistoricalPressure(pointerIndex, historyIndex)
                .coerceIn(0.01f, 1.0f)
        }
        val last = event.historySize * 3
        points[last] = event.getX(pointerIndex)
        points[last + 1] = event.getY(pointerIndex)
        points[last + 2] = event.getPressure(pointerIndex).coerceIn(0.01f, 1.0f)
        return points
    }

    private fun setNavigationBaseline(event: MotionEvent, remainingIndices: List<Int>) {
        val fingers = remainingIndices.filter {
            event.getToolType(it) == MotionEvent.TOOL_TYPE_FINGER
        }
        when {
            fingers.size >= 2 -> {
                val first = fingers[0]
                val second = fingers[1]
                gesturePointerIds = event.getPointerId(first) to event.getPointerId(second)
                singleFingerPan = null
                updateGestureBaseline(event)
            }
            fingers.size == 1 -> {
                gesturePointerIds = null
                val index = fingers[0]
                singleFingerPan = event.getX(index) to event.getY(index)
            }
            else -> {
                gesturePointerIds = null
                singleFingerPan = null
            }
        }
    }

    private fun handleSingleFingerPan(event: MotionEvent, pointerIndex: Int) {
        if (event.getToolType(pointerIndex) != MotionEvent.TOOL_TYPE_FINGER) return
        val current = event.getX(pointerIndex) to event.getY(pointerIndex)
        val previous = singleFingerPan
        if (previous != null) {
            val dx = current.first - previous.first
            val dy = current.second - previous.second
            if (dx != 0f || dy != 0f) {
                submit(
                    CanvasInputCommand.ViewportUpdate(
                        panX = dx,
                        panY = dy,
                        zoom = 1f,
                        rotationDegrees = 0f,
                        pivotX = current.first,
                        pivotY = current.second,
                    ),
                )
            }
        }
        singleFingerPan = current
    }

    private fun updateGestureBaseline(event: MotionEvent) {
        val ids = gesturePointerIds ?: return
        val firstIndex = event.findPointerIndex(ids.first)
        val secondIndex = event.findPointerIndex(ids.second)
        if (firstIndex < 0 || secondIndex < 0) {
            gesturePointerIds = null
            return
        }
        val first = event.getX(firstIndex) to event.getY(firstIndex)
        val second = event.getX(secondIndex) to event.getY(secondIndex)
        lastMidX = (first.first + second.first) * 0.5f
        lastMidY = (first.second + second.second) * 0.5f
        lastDistance = distance(first, second)
        lastAngle = angle(first, second)
    }

    private fun handleGestureMove(event: MotionEvent) {
        val ids = gesturePointerIds
        if (ids == null) {
            setNavigationBaseline(event, (0 until event.pointerCount).toList())
            return
        }
        val firstIndex = event.findPointerIndex(ids.first)
        val secondIndex = event.findPointerIndex(ids.second)
        if (firstIndex < 0 || secondIndex < 0) {
            setNavigationBaseline(event, (0 until event.pointerCount).toList())
            return
        }

        val first = event.getX(firstIndex) to event.getY(firstIndex)
        val second = event.getX(secondIndex) to event.getY(secondIndex)
        val midX = (first.first + second.first) * 0.5f
        val midY = (first.second + second.second) * 0.5f
        val currentDistance = distance(first, second)
        val currentAngle = angle(first, second)
        val rotationDelta = ((currentAngle - lastAngle + 540f) % 360f) - 180f

        submit(
            CanvasInputCommand.ViewportUpdate(
                panX = midX - lastMidX,
                panY = midY - lastMidY,
                zoom = currentDistance / lastDistance.coerceAtLeast(1f),
                rotationDegrees = rotationDelta,
                pivotX = midX,
                pivotY = midY,
            ),
        )
        lastMidX = midX
        lastMidY = midY
        lastDistance = currentDistance
        lastAngle = currentAngle
    }

    private fun distance(first: Pair<Float, Float>, second: Pair<Float, Float>): Float {
        return hypot(first.first - second.first, first.second - second.second).coerceAtLeast(1f)
    }

    private fun angle(first: Pair<Float, Float>, second: Pair<Float, Float>): Float {
        return Math.toDegrees(
            atan2(
                (second.second - first.second).toDouble(),
                (second.first - first.first).toDouble(),
            ),
        ).toFloat()
    }
}
