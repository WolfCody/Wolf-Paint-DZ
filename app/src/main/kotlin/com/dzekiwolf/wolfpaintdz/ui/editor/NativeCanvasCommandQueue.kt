package com.dzekiwolf.wolfpaintdz.ui.editor

import java.nio.ByteBuffer
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.Job
import kotlinx.coroutines.SupervisorJob
import kotlinx.coroutines.cancel
import kotlinx.coroutines.channels.Channel
import kotlinx.coroutines.launch

/**
 * Ordered off-UI-thread bridge for high-frequency stylus and gesture commands.
 *
 * A single consumer keeps stroke begin / samples / end in FIFO order while the
 * calling touch listener only copies sample values and enqueues a small command.
 */
internal class NativeCanvasCommandQueue(
    private val apply: (CanvasInputCommand) -> Unit,
    private val onApplied: () -> Unit,
    private val onFailure: (Exception) -> Unit,
) {
    private val channel = Channel<CanvasInputCommand>(Channel.UNLIMITED)
    private val scope = CoroutineScope(SupervisorJob() + Dispatchers.Default)
    private val worker: Job = scope.launch {
        var pending: CanvasInputCommand? = null
        while (true) {
            val next = pending ?: channel.receiveCatching().getOrNull() ?: break
            pending = null

            // MotionEvent history often arrives as several adjacent point packets.
            // Combine only consecutive StrokePoints commands; every control command
            // remains an ordering barrier (begin/end/cancel/viewport are never crossed).
            val command = if (next is CanvasInputCommand.UpdateImageImportQuadFromScreen) {
                // Quad updates are absolute, so only the latest adjacent pointer position
                // matters. Coalesce them without crossing strokes, Cancel or any other command.
                var latest = next
                while (true) {
                    val queued = channel.tryReceive().getOrNull() ?: break
                    if (queued is CanvasInputCommand.UpdateImageImportQuadFromScreen) {
                        latest = queued
                    } else {
                        pending = queued
                        break
                    }
                }
                latest
            } else if (next is CanvasInputCommand.StrokePoints) {
                val parts = ArrayList<FloatArray>()
                var totalFloats = next.points.size
                var merged: CanvasInputCommand = next

                while (totalFloats < MAX_COALESCED_STROKE_FLOATS) {
                    val queued = channel.tryReceive().getOrNull() ?: break
                    if (queued !is CanvasInputCommand.StrokePoints) {
                        pending = queued
                        break
                    }

                    // Keep a single unusually large packet intact, and cap only the
                    // amount combined into one JNI call. The remainder stays queued.
                    if (queued.points.size > MAX_COALESCED_STROKE_FLOATS - totalFloats) {
                        pending = queued
                        break
                    }

                    if (parts.isEmpty()) parts.add(next.points)
                    parts.add(queued.points)
                    totalFloats += queued.points.size
                }

                if (parts.isEmpty()) {
                    next
                } else {
                    val combined = FloatArray(totalFloats)
                    var offset = 0
                    for (part in parts) {
                        part.copyInto(combined, destinationOffset = offset)
                        offset += part.size
                    }
                    CanvasInputCommand.StrokePoints(combined)
                }
            } else {
                next
            }

            try {
                apply(command)
                onApplied()
            } catch (error: Exception) {
                onFailure(error)
            }
        }
    }

    fun submit(command: CanvasInputCommand): Boolean = channel.trySend(command).isSuccess

    /** Stop accepting work. Buffered commands are processed before the worker exits. */
    fun close() {
        channel.close()
    }

    suspend fun awaitCompletion() {
        worker.join()
        scope.cancel()
    }

    private companion object {
        // 4096 floats ≈ 1,365 (x, y, pressure) samples per JNI call.
        const val MAX_COALESCED_STROKE_FLOATS = 4096
    }
}

internal sealed interface CanvasInputCommand {
    data class StrokeBegin(val x: Float, val y: Float, val pressure: Float) : CanvasInputCommand
    data class StrokePoints(val points: FloatArray) : CanvasInputCommand
    data object StrokeEnd : CanvasInputCommand
    data object StrokeCancel : CanvasInputCommand
    data class BeginImageImport(
        val width: Int,
        val height: Int,
        val rgba: ByteBuffer,
        val onComplete: (Throwable?) -> Unit,
    ) : CanvasInputCommand
    data class CancelImageImport(
        val onComplete: (Throwable?) -> Unit,
    ) : CanvasInputCommand
    data class LoadImageImportQuad(
        val onComplete: (FloatArray?, Throwable?) -> Unit,
    ) : CanvasInputCommand
    data class UpdateImageImportQuadFromScreen(val screenPoints: FloatArray) : CanvasInputCommand
    data object Undo : CanvasInputCommand
    data object Redo : CanvasInputCommand
    data class SetLayerLocked(
        val layerId: Long,
        val locked: Boolean,
        val onApplied: () -> Unit,
    ) : CanvasInputCommand
    data class ViewportUpdate(
        val panX: Float,
        val panY: Float,
        val zoom: Float,
        val rotationDegrees: Float,
        val pivotX: Float,
        val pivotY: Float,
    ) : CanvasInputCommand
}
