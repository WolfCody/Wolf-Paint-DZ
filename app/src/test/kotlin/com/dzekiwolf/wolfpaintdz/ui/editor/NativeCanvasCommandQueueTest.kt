package com.dzekiwolf.wolfpaintdz.ui.editor

import kotlinx.coroutines.runBlocking
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertNotSame
import org.junit.Assert.assertTrue
import org.junit.Test
import java.util.concurrent.atomic.AtomicReference

class NativeCanvasCommandQueueTest {

    @Test
    fun queuedCommandsRunInOrderOnTheWorkerAndDrainOnClose() = runBlocking {
        val callerThread = Thread.currentThread()
        val workerThread = AtomicReference<Thread?>()
        val received = mutableListOf<String>()
        val failures = mutableListOf<Exception>()
        var appliedCount = 0

        val queue = NativeCanvasCommandQueue(
            apply = { command ->
                workerThread.compareAndSet(null, Thread.currentThread())
                received += when (command) {
                    is CanvasInputCommand.StrokeBegin -> "begin"
                    is CanvasInputCommand.StrokePoints -> "points"
                    CanvasInputCommand.StrokeEnd -> "end"
                    CanvasInputCommand.StrokeCancel -> "cancel"
                    is CanvasInputCommand.ViewportUpdate -> "viewport"
                }
            },
            onApplied = { appliedCount += 1 },
            onFailure = failures::add,
        )

        assertTrue(queue.submit(CanvasInputCommand.StrokeBegin(1f, 2f, 0.5f)))
        assertTrue(queue.submit(CanvasInputCommand.StrokePoints(floatArrayOf(3f, 4f, 0.7f))))
        assertTrue(queue.submit(CanvasInputCommand.StrokeEnd))
        assertTrue(queue.submit(CanvasInputCommand.ViewportUpdate(2f, 3f, 1.2f, 0f, 4f, 5f)))
        queue.close()
        queue.awaitCompletion()

        assertEquals(listOf("begin", "points", "end", "viewport"), received)
        assertEquals(4, appliedCount)
        assertTrue(failures.isEmpty())
        assertNotSame(callerThread, workerThread.get())
        assertFalse(queue.submit(CanvasInputCommand.StrokeCancel))
    }
}
