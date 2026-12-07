package com.dzekiwolf.wolfpaintdz.ui.editor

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
        for (command in channel) {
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
}

internal sealed interface CanvasInputCommand {
    data class StrokeBegin(val x: Float, val y: Float, val pressure: Float) : CanvasInputCommand
    data class StrokePoints(val points: FloatArray) : CanvasInputCommand
    data object StrokeEnd : CanvasInputCommand
    data object StrokeCancel : CanvasInputCommand
    data class ViewportUpdate(
        val panX: Float,
        val panY: Float,
        val zoom: Float,
        val rotationDegrees: Float,
        val pivotX: Float,
        val pivotY: Float,
    ) : CanvasInputCommand
}
