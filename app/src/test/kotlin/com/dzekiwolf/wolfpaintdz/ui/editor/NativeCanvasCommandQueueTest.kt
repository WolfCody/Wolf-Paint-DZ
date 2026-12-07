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
                    is CanvasInputCommand.BeginImageImport -> {
                        command.onComplete(null)
                        "begin-import"
                    }
                    is CanvasInputCommand.CancelImageImport -> {
                        command.onComplete(null)
                        "cancel-import"
                    }
                    CanvasInputCommand.Undo -> "undo"
                    CanvasInputCommand.Redo -> "redo"
                    is CanvasInputCommand.SetLayerLocked -> "layer-lock"
                    is CanvasInputCommand.ViewportUpdate -> "viewport"
                    is CanvasInputCommand.LoadImageImportQuad -> "load-image-quad"
                    is CanvasInputCommand.UpdateImageImportQuadFromScreen -> "update-image-quad"
                }
            },
            onApplied = { appliedCount += 1 },
            onFailure = failures::add,
        )

        assertTrue(queue.submit(CanvasInputCommand.StrokeBegin(1f, 2f, 0.5f)))
        assertTrue(queue.submit(CanvasInputCommand.StrokePoints(floatArrayOf(3f, 4f, 0.7f))))
        assertTrue(queue.submit(CanvasInputCommand.StrokeEnd))
        assertTrue(queue.submit(CanvasInputCommand.Undo))
        assertTrue(queue.submit(CanvasInputCommand.Redo))
        assertTrue(queue.submit(CanvasInputCommand.ViewportUpdate(2f, 3f, 1.2f, 0f, 4f, 5f)))
        queue.close()
        queue.awaitCompletion()

        assertEquals(listOf("begin", "points", "end", "undo", "redo", "viewport"), received)
        assertEquals(6, appliedCount)
        assertTrue(failures.isEmpty())
        assertNotSame(callerThread, workerThread.get())
        assertFalse(queue.submit(CanvasInputCommand.StrokeCancel))
    }
    @Test
    fun imageImportBeginAndCancelRemainFifoBarriersBehindAcceptedStrokeInput() = runBlocking {
        val received = mutableListOf<String>()
        val callbacks = mutableListOf<String>()
        val queue = NativeCanvasCommandQueue(
            apply = { command ->
                when (command) {
                    is CanvasInputCommand.StrokeBegin -> received += "begin"
                    is CanvasInputCommand.StrokePoints -> received += "points"
                    CanvasInputCommand.StrokeEnd -> received += "stroke-end"
                    CanvasInputCommand.StrokeCancel -> received += "stroke-cancel"
                    is CanvasInputCommand.BeginImageImport -> {
                        received += "image-begin"
                        command.onComplete(null)
                    }
                    is CanvasInputCommand.CancelImageImport -> {
                        received += "image-cancel"
                        command.onComplete(null)
                    }
                    CanvasInputCommand.Undo -> received += "undo"
                    CanvasInputCommand.Redo -> received += "redo"
                    is CanvasInputCommand.SetLayerLocked -> received += "layer-lock"
                    is CanvasInputCommand.ViewportUpdate -> received += "viewport"
                    is CanvasInputCommand.LoadImageImportQuad -> {
                        received += "load-quad"
                        command.onComplete(null, null)
                    }
                    is CanvasInputCommand.UpdateImageImportQuadFromScreen -> received += "update-quad"
                }
            },
            onApplied = {},
            onFailure = { throw AssertionError("queue command failed", it) },
        )

        val source = java.nio.ByteBuffer.allocateDirect(4)
        assertTrue(queue.submit(CanvasInputCommand.StrokeBegin(0f, 0f, 1f)))
        assertTrue(queue.submit(CanvasInputCommand.StrokePoints(floatArrayOf(1f, 2f, 1f))))
        assertTrue(queue.submit(CanvasInputCommand.StrokeEnd))
        assertTrue(queue.submit(CanvasInputCommand.BeginImageImport(1, 1, source) {
            callbacks += "begin:${it == null}"
        }))
        assertTrue(queue.submit(CanvasInputCommand.CancelImageImport {
            callbacks += "cancel:${it == null}"
        }))
        queue.close()
        queue.awaitCompletion()

        assertEquals(
            listOf("begin", "points", "stroke-end", "image-begin", "image-cancel"),
            received,
        )
        assertEquals(listOf("begin:true", "cancel:true"), callbacks)
    }

    @Test
    fun adjacentStrokePointPacketsAreMergedWithoutDroppingOrReorderingSamples() = runBlocking {
        val beginEntered = java.util.concurrent.CountDownLatch(1)
        val releaseBegin = java.util.concurrent.CountDownLatch(1)
        val received = mutableListOf<String>()

        val queue = NativeCanvasCommandQueue(
            apply = { command ->
                when (command) {
                    CanvasInputCommand.StrokeBegin(0f, 0f, 1f) -> {
                        beginEntered.countDown()
                        check(releaseBegin.await(5, java.util.concurrent.TimeUnit.SECONDS))
                        received += "begin"
                    }
                    is CanvasInputCommand.StrokePoints -> {
                        received += "points:" + command.points.joinToString(",")
                    }
                    CanvasInputCommand.StrokeEnd -> received += "end"
                    CanvasInputCommand.StrokeCancel -> received += "cancel"
                    is CanvasInputCommand.BeginImageImport -> {
                        received += "begin-import"
                        command.onComplete(null)
                    }
                    is CanvasInputCommand.CancelImageImport -> {
                        received += "cancel-import"
                        command.onComplete(null)
                    }
                    CanvasInputCommand.Undo -> received += "undo"
                    CanvasInputCommand.Redo -> received += "redo"
                    is CanvasInputCommand.SetLayerLocked -> received += "layer-lock"
                    is CanvasInputCommand.ViewportUpdate -> received += "viewport"
                    else -> error("unexpected command: $command")
                }
            },
            onApplied = {},
            onFailure = { throw AssertionError("queue command failed", it) },
        )

        assertTrue(queue.submit(CanvasInputCommand.StrokeBegin(0f, 0f, 1f)))
        assertTrue(beginEntered.await(5, java.util.concurrent.TimeUnit.SECONDS))

        assertTrue(queue.submit(CanvasInputCommand.StrokePoints(floatArrayOf(1f, 2f, 0.2f))))
        assertTrue(queue.submit(CanvasInputCommand.StrokePoints(floatArrayOf(3f, 4f, 0.4f))))
        assertTrue(queue.submit(CanvasInputCommand.StrokePoints(floatArrayOf(5f, 6f, 0.8f))))
        assertTrue(queue.submit(CanvasInputCommand.StrokeEnd))

        releaseBegin.countDown()
        queue.close()
        queue.awaitCompletion()

        assertEquals(
            listOf(
                "begin",
                "points:1.0,2.0,0.2,3.0,4.0,0.4,5.0,6.0,0.8",
                "end",
            ),
            received,
        )
    }

    @Test
    fun layerLockIsAnOrderingBarrierBetweenAcceptedStrokeSamples() = runBlocking {
        val beginEntered = java.util.concurrent.CountDownLatch(1)
        val releaseBegin = java.util.concurrent.CountDownLatch(1)
        val received = mutableListOf<String>()
        var lockCallbackRan = false

        val queue = NativeCanvasCommandQueue(
            apply = { command ->
                when (command) {
                    is CanvasInputCommand.StrokeBegin -> {
                        beginEntered.countDown()
                        check(releaseBegin.await(5, java.util.concurrent.TimeUnit.SECONDS))
                        received += "begin"
                    }
                    is CanvasInputCommand.StrokePoints -> received += "points:" + command.points.first()
                    CanvasInputCommand.StrokeEnd -> received += "end"
                    CanvasInputCommand.StrokeCancel -> received += "cancel"
                    is CanvasInputCommand.BeginImageImport -> {
                        received += "begin-import"
                        command.onComplete(null)
                    }
                    is CanvasInputCommand.CancelImageImport -> {
                        received += "cancel-import"
                        command.onComplete(null)
                    }
                    CanvasInputCommand.Undo -> received += "undo"
                    CanvasInputCommand.Redo -> received += "redo"
                    is CanvasInputCommand.SetLayerLocked -> {
                        received += "lock:${command.layerId}:${command.locked}"
                        command.onApplied()
                    }
                    is CanvasInputCommand.ViewportUpdate -> received += "viewport"
                    is CanvasInputCommand.LoadImageImportQuad -> {
                        received += "load-quad"
                        command.onComplete(null, null)
                    }
                    is CanvasInputCommand.UpdateImageImportQuadFromScreen -> received += "update-quad"
                }
            },
            onApplied = {},
            onFailure = { throw AssertionError("queue command failed", it) },
        )

        assertTrue(queue.submit(CanvasInputCommand.StrokeBegin(0f, 0f, 1f)))
        assertTrue(beginEntered.await(5, java.util.concurrent.TimeUnit.SECONDS))
        assertTrue(queue.submit(CanvasInputCommand.StrokePoints(floatArrayOf(1f, 2f, 1f))))
        assertTrue(queue.submit(CanvasInputCommand.SetLayerLocked(7L, true) { lockCallbackRan = true }))
        assertTrue(queue.submit(CanvasInputCommand.StrokePoints(floatArrayOf(3f, 4f, 1f))))
        assertTrue(queue.submit(CanvasInputCommand.StrokeEnd))

        releaseBegin.countDown()
        queue.close()
        queue.awaitCompletion()

        assertEquals(listOf("begin", "points:1.0", "lock:7:true", "points:3.0", "end"), received)
        assertTrue("the view model callback runs only after native lock succeeds", lockCallbackRan)
    }

    @Test
    fun adjacentImageQuadUpdatesCoalesceToTheLatestAbsoluteTransform() = runBlocking {
        val beginEntered = java.util.concurrent.CountDownLatch(1)
        val releaseBegin = java.util.concurrent.CountDownLatch(1)
        val applied = mutableListOf<FloatArray>()
        val queue = NativeCanvasCommandQueue(
            apply = { command ->
                when (command) {
                    is CanvasInputCommand.StrokeBegin -> {
                        beginEntered.countDown()
                        check(releaseBegin.await(5, java.util.concurrent.TimeUnit.SECONDS))
                    }
                    is CanvasInputCommand.UpdateImageImportQuadFromScreen -> applied += command.screenPoints
                    is CanvasInputCommand.StrokePoints -> error("unexpected stroke packet")
                    CanvasInputCommand.StrokeEnd -> error("unexpected stroke end")
                    CanvasInputCommand.StrokeCancel -> error("unexpected stroke cancel")
                    is CanvasInputCommand.BeginImageImport -> error("unexpected import begin")
                    is CanvasInputCommand.CancelImageImport -> error("unexpected import cancel")
                    is CanvasInputCommand.LoadImageImportQuad -> error("unexpected quad load")
                    CanvasInputCommand.Undo -> error("unexpected undo")
                    CanvasInputCommand.Redo -> error("unexpected redo")
                    is CanvasInputCommand.SetLayerLocked -> error("unexpected layer lock")
                    is CanvasInputCommand.ViewportUpdate -> error("unexpected viewport update")
                }
            },
            onApplied = {},
            onFailure = { throw AssertionError("queue command failed", it) },
        )

        assertTrue(queue.submit(CanvasInputCommand.StrokeBegin(0f, 0f, 1f)))
        assertTrue(beginEntered.await(5, java.util.concurrent.TimeUnit.SECONDS))
        assertTrue(queue.submit(CanvasInputCommand.UpdateImageImportQuadFromScreen(FloatArray(8) { 1f })))
        assertTrue(queue.submit(CanvasInputCommand.UpdateImageImportQuadFromScreen(FloatArray(8) { 2f })))
        assertTrue(queue.submit(CanvasInputCommand.UpdateImageImportQuadFromScreen(FloatArray(8) { 3f })))
        releaseBegin.countDown()
        queue.close()
        queue.awaitCompletion()

        assertEquals(1, applied.size)
        assertTrue(applied.single().all { it == 3f })
    }

    @Test
    fun pointPacketCoalescingNeverCrossesControlCommands() = runBlocking {
        val beginEntered = java.util.concurrent.CountDownLatch(1)
        val releaseBegin = java.util.concurrent.CountDownLatch(1)
        val received = mutableListOf<String>()

        val queue = NativeCanvasCommandQueue(
            apply = { command ->
                when (command) {
                    is CanvasInputCommand.StrokeBegin -> {
                        beginEntered.countDown()
                        check(releaseBegin.await(5, java.util.concurrent.TimeUnit.SECONDS))
                        received += "begin"
                    }
                    is CanvasInputCommand.StrokePoints -> received += "points"
                    CanvasInputCommand.StrokeEnd -> received += "end"
                    CanvasInputCommand.StrokeCancel -> received += "cancel"
                    is CanvasInputCommand.BeginImageImport -> {
                        received += "begin-import"
                        command.onComplete(null)
                    }
                    is CanvasInputCommand.CancelImageImport -> {
                        received += "cancel-import"
                        command.onComplete(null)
                    }
                    CanvasInputCommand.Undo -> received += "undo"
                    CanvasInputCommand.Redo -> received += "redo"
                    is CanvasInputCommand.SetLayerLocked -> {
                        received += "layer-lock"
                        command.onApplied()
                    }
                    is CanvasInputCommand.ViewportUpdate -> received += "viewport"
                    is CanvasInputCommand.LoadImageImportQuad -> {
                        received += "load-quad"
                        command.onComplete(null, null)
                    }
                    is CanvasInputCommand.UpdateImageImportQuadFromScreen -> received += "update-quad"
                }
            },
            onApplied = {},
            onFailure = { throw AssertionError("queue command failed", it) },
        )

        assertTrue(queue.submit(CanvasInputCommand.StrokeBegin(0f, 0f, 1f)))
        assertTrue(beginEntered.await(5, java.util.concurrent.TimeUnit.SECONDS))
        assertTrue(queue.submit(CanvasInputCommand.StrokePoints(floatArrayOf(1f, 2f, 1f))))
        assertTrue(queue.submit(CanvasInputCommand.Undo))
        assertTrue(queue.submit(CanvasInputCommand.StrokePoints(floatArrayOf(3f, 4f, 1f))))
        assertTrue(queue.submit(CanvasInputCommand.StrokeEnd))

        releaseBegin.countDown()
        queue.close()
        queue.awaitCompletion()

        assertEquals(listOf("begin", "points", "undo", "points", "end"), received)
    }

}
