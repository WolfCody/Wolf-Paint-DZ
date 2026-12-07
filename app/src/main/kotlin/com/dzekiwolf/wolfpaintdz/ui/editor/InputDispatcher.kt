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
    private val imageImportHandleHitRadiusPx: Float = 28f,
) {
    var touchDrawingEnabled: Boolean = touchDrawingEnabled

    @Volatile private var imageImportTransformEnabled = false
    @Volatile private var imageImportScreenQuad: FloatArray? = null
    private var imagePointerId: Int? = null
    private var imageSelectedCorner: Int? = null
    private var imageLastPoint = 0f to 0f
    private var imageGesturePointerIds: Pair<Int, Int>? = null
    private var imageGestureStartQuad: FloatArray? = null
    private var imageGestureStartMid = 0f to 0f
    private var imageGestureStartDistance = 1f
    private var imageGestureStartAngle = 0f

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

    /** Load the current Rust-mapped quad before enabling pointer transforms. */
    fun enableImageImportTransform(onReady: (Throwable?) -> Unit = {}): Boolean {
        imageImportTransformEnabled = true
        imageImportScreenQuad = null
        resetImageTransformPointers()
        val accepted = commandQueue.submit(
            CanvasInputCommand.LoadImageImportQuad { points, error ->
                if (error == null && points?.size == 8) {
                    imageImportScreenQuad = points.copyOf()
                    onReady(null)
                } else {
                    imageImportTransformEnabled = false
                    onReady(error ?: IllegalStateException("Invalid image-import quad returned by Rust"))
                }
            },
        )
        if (!accepted) {
            imageImportTransformEnabled = false
            onReady(IllegalStateException("Canvas input queue is closed"))
        }
        return accepted
    }

    fun disableImageImportTransform() {
        imageImportTransformEnabled = false
        imageImportScreenQuad = null
        resetImageTransformPointers()
    }

    /** Cancels the preview in the same command stream as strokes and viewport input. */
    fun cancelImageImport(onComplete: (Throwable?) -> Unit): Boolean {
        // Stop accepting transform gestures immediately; native Cancel remains an
        // ordering barrier behind any transform update already accepted by the queue.
        disableImageImportTransform()
        return commandQueue.submit(CanvasInputCommand.CancelImageImport(onComplete))
    }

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
                    disableImageImportTransform()
                    command.onComplete(null)
                } catch (error: Exception) {
                    command.onComplete(error)
                    throw error
                }
            }
            is CanvasInputCommand.LoadImageImportQuad -> {
                try {
                    command.onComplete(engine.imageImportQuadScreen(handle), null)
                } catch (error: Exception) {
                    command.onComplete(null, error)
                    throw error
                }
            }
            is CanvasInputCommand.UpdateImageImportQuadFromScreen -> {
                try {
                    engine.updateImageImportQuadFromScreen(handle, command.screenPoints)
                } catch (error: Exception) {
                    imageImportScreenQuad = runCatching { engine.imageImportQuadScreen(handle) }.getOrNull()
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
        disableImageImportTransform()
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
        if (imageImportTransformEnabled) return dispatchImageImportTransform(event)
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

    private fun resetImageTransformPointers() {
        imagePointerId = null
        imageSelectedCorner = null
        imageGesturePointerIds = null
        imageGestureStartQuad = null
    }

    private fun submitImageQuad(points: FloatArray) {
        if (points.size != 8) return
        val snapshot = points.copyOf()
        imageImportScreenQuad = snapshot
        if (!commandQueue.submit(CanvasInputCommand.UpdateImageImportQuadFromScreen(snapshot))) {
            Log.w(TAG, "Ignoring image transform after the native command queue was closed")
        }
    }

    private fun nearestImageCorner(x: Float, y: Float, quad: FloatArray): Int? {
        var nearest: Int? = null
        var nearestDistanceSquared = imageImportHandleHitRadiusPx * imageImportHandleHitRadiusPx
        for (corner in 0 until 4) {
            val dx = x - quad[corner * 2]
            val dy = y - quad[corner * 2 + 1]
            val distanceSquared = dx * dx + dy * dy
            if (distanceSquared <= nearestDistanceSquared) {
                nearestDistanceSquared = distanceSquared
                nearest = corner
            }
        }
        return nearest
    }

    private fun dispatchImageImportTransform(event: MotionEvent): Boolean {
        when (event.actionMasked) {
            MotionEvent.ACTION_DOWN -> {
                val quad = imageImportScreenQuad ?: return true
                val x = event.getX(0)
                val y = event.getY(0)
                imagePointerId = event.getPointerId(0)
                imageSelectedCorner = nearestImageCorner(x, y, quad)
                imageLastPoint = x to y
                imageGesturePointerIds = null
                imageGestureStartQuad = null
                return true
            }
            MotionEvent.ACTION_POINTER_DOWN -> {
                if (event.pointerCount >= 2) {
                    val firstIndex = 0
                    val secondIndex = event.actionIndex
                    val quad = imageImportScreenQuad ?: return true
                    val first = event.getX(firstIndex) to event.getY(firstIndex)
                    val second = event.getX(secondIndex) to event.getY(secondIndex)
                    imagePointerId = null
                    imageSelectedCorner = null
                    imageGesturePointerIds =
                        event.getPointerId(firstIndex) to event.getPointerId(secondIndex)
                    imageGestureStartQuad = quad.copyOf()
                    imageGestureStartMid = midpoint(first, second)
                    imageGestureStartDistance = distance(first, second)
                    imageGestureStartAngle = angle(first, second)
                }
                return true
            }
            MotionEvent.ACTION_MOVE -> {
                val gestureIds = imageGesturePointerIds
                if (gestureIds != null && event.pointerCount >= 2) {
                    val firstIndex = event.findPointerIndex(gestureIds.first)
                    val secondIndex = event.findPointerIndex(gestureIds.second)
                    val startQuad = imageGestureStartQuad
                    if (firstIndex >= 0 && secondIndex >= 0 && startQuad != null) {
                        val first = event.getX(firstIndex) to event.getY(firstIndex)
                        val second = event.getX(secondIndex) to event.getY(secondIndex)
                        val currentMid = midpoint(first, second)
                        val scale = (distance(first, second) / imageGestureStartDistance)
                            .coerceIn(0.05f, 20f)
                        val deltaAngle = Math.toRadians(
                            (angle(first, second) - imageGestureStartAngle).toDouble(),
                        )
                        val cos = kotlin.math.cos(deltaAngle).toFloat()
                        val sin = kotlin.math.sin(deltaAngle).toFloat()
                        val transformed = startQuad.copyOf()
                        for (corner in 0 until 4) {
                            val dx = startQuad[corner * 2] - imageGestureStartMid.first
                            val dy = startQuad[corner * 2 + 1] - imageGestureStartMid.second
                            transformed[corner * 2] =
                                currentMid.first + (dx * cos - dy * sin) * scale
                            transformed[corner * 2 + 1] =
                                currentMid.second + (dx * sin + dy * cos) * scale
                        }
                        submitImageQuad(transformed)
                    }
                    return true
                }

                val pointerId = imagePointerId ?: return true
                val index = event.findPointerIndex(pointerId)
                if (index < 0) return true
                val x = event.getX(index)
                val y = event.getY(index)
                val dx = x - imageLastPoint.first
                val dy = y - imageLastPoint.second
                if (dx != 0f || dy != 0f) {
                    val quad = imageImportScreenQuad?.copyOf() ?: return true
                    val selectedCorner = imageSelectedCorner
                    if (selectedCorner != null) {
                        quad[selectedCorner * 2] += dx
                        quad[selectedCorner * 2 + 1] += dy
                    } else {
                        for (corner in 0 until 4) {
                            quad[corner * 2] += dx
                            quad[corner * 2 + 1] += dy
                        }
                    }
                    submitImageQuad(quad)
                }
                imageLastPoint = x to y
                return true
            }
            MotionEvent.ACTION_POINTER_UP -> {
                val ids = imageGesturePointerIds
                if (ids != null) {
                    val liftedId = event.getPointerId(event.actionIndex)
                    val remainingId = if (ids.first == liftedId) ids.second else ids.first
                    imageGesturePointerIds = null
                    imageGestureStartQuad = null
                    val remainingIndex = event.findPointerIndex(remainingId)
                    if (remainingIndex >= 0) {
                        imagePointerId = remainingId
                        imageSelectedCorner = nearestImageCorner(
                            event.getX(remainingIndex),
                            event.getY(remainingIndex),
                            imageImportScreenQuad ?: return true,
                        )
                        imageLastPoint = event.getX(remainingIndex) to event.getY(remainingIndex)
                    }
                }
                return true
            }
            MotionEvent.ACTION_UP, MotionEvent.ACTION_CANCEL -> {
                resetImageTransformPointers()
                return true
            }
            else -> return true
        }
    }

    private fun midpoint(first: Pair<Float, Float>, second: Pair<Float, Float>) =
        ((first.first + second.first) * 0.5f) to ((first.second + second.second) * 0.5f)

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
