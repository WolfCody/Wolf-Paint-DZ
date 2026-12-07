package com.dzekiwolf.wolfpaintdz.core

import androidx.test.platform.app.InstrumentationRegistry
import java.io.File
import java.nio.ByteBuffer
import org.junit.Assert.assertEquals
import org.junit.Assert.assertTrue
import org.junit.Assert.assertThrows
import org.junit.BeforeClass
import org.junit.Test

/** Runs against the real librpx_core.so on a device or emulator. */
class RustBridgeInstrumentedTest {

    companion object {
        private lateinit var engine: RustEngine

        @BeforeClass
        @JvmStatic
        fun startEngine() {
            val context = InstrumentationRegistry.getInstrumentation().targetContext
            engine = RustEngine.create(File(context.filesDir, "engine-test"))
        }
    }

    @Test
    fun versionIsReported() {
        assertTrue(engine.version, engine.version.isNotBlank())
    }

    @Test
    fun largeRasterDocumentAllocatesNoTiles() {
        val handle = engine.createDocument("Large", DocumentMode.RASTER, 8000, 8000)
        try {
            val info = engine.documentInfo(handle)
            assertEquals(8000, info.width)
            assertEquals(1024L, info.tilesTotal)
            assertEquals(0L, info.tilesAllocated)
            assertEquals(256_000_000L, info.denseRgbaBytes)
            assertEquals("Large", engine.documentName(handle))
            assertTrue(handle in engine.openDocuments())
        } finally {
            engine.closeDocument(handle)
        }
        assertTrue(handle !in engine.openDocuments())
    }

    @Test
    fun layersCanBeRenamedAndReorderedThroughJni() {
        val handle = engine.createDocument("Layer operations", DocumentMode.RASTER, 64, 64)
        try {
            val bottom = engine.addLayer(handle, "Sketch")
            val top = engine.addLayer(handle, "Ink")

            engine.renameLayer(handle, bottom, "Rough sketch")
            engine.moveLayer(handle, bottom, 1)

            assertThrows(RpxNativeException.InvalidArgument::class.java) {
                engine.renameLayer(handle, bottom, "   ")
            }
            assertThrows(RpxNativeException.InvalidArgument::class.java) {
                engine.moveLayer(handle, top, 2)
            }
            assertThrows(RpxNativeException.InvalidArgument::class.java) {
                engine.moveLayer(handle, top, -1)
            }
        } finally {
            engine.closeDocument(handle)
        }
    }

    @Test
    fun lockedLayerCancelsLiveStrokeRejectsPaintingAndCanBeUnlockedThroughJni() {
        val handle = engine.createDocument("Layer lock", DocumentMode.RASTER, 64, 64)
        val layer = engine.addLayer(handle, "Protected")
        val width = 64
        val height = 64
        val buffer = ByteBuffer.allocateDirect(width * height * 4)

        fun alphaAt(x: Int, y: Int): Int {
            engine.renderToBuffer(handle, width, height, buffer)
            return buffer.get((y * width + x) * 4 + 3).toInt() and 0xFF
        }

        try {
            engine.setActiveLayer(handle, layer)
            // Initialize the session viewport before sending screen-space stroke samples.
            engine.renderToBuffer(handle, width, height, buffer)
            engine.brushSet(handle, 12f, 1f, 1f, 1f, 230, 40, 70, false)

            engine.strokeBegin(handle, 18f, 18f, 1f)
            assertTrue("live stroke preview should be visible before locking", alphaAt(18, 18) > 0)

            // Locking the currently edited layer must cancel and roll back its live preview.
            engine.setLayerLocked(handle, layer, true)
            assertEquals(0, alphaAt(18, 18))

            assertThrows(RpxNativeException.InvalidArgument::class.java) {
                engine.strokeBegin(handle, 42f, 42f, 1f)
            }
            assertEquals(0, alphaAt(42, 42))

            engine.setLayerLocked(handle, layer, false)
            engine.strokeBegin(handle, 42f, 42f, 1f)
            engine.strokeEnd(handle)
            assertTrue("painting should work again after unlocking", alphaAt(42, 42) > 0)
        } finally {
            engine.closeDocument(handle)
        }
    }

    @Test
    fun closedHandleThrowsInvalidHandle() {
        val handle = engine.createDocument("Tmp", DocumentMode.VECTOR, 10, 10)
        engine.closeDocument(handle)
        assertThrows(RpxNativeException.InvalidHandle::class.java) { engine.documentInfo(handle) }
        assertThrows(RpxNativeException.InvalidHandle::class.java) { engine.closeDocument(handle) }
    }

    @Test
    fun forgedHandleThrowsInvalidHandle() {
        assertThrows(RpxNativeException.InvalidHandle::class.java) { engine.documentInfo(DocumentHandle(-1)) }
        assertThrows(RpxNativeException.InvalidHandle::class.java) { engine.documentInfo(DocumentHandle(0)) }
    }

    @Test
    fun invalidArgumentsMapToTheRightExceptions() {
        assertThrows(RpxNativeException.InvalidArgument::class.java) {
            engine.createDocument("", DocumentMode.RASTER, 10, 10)
        }
        assertThrows(RpxNativeException.InvalidArgument::class.java) {
            engine.createDocument("x", DocumentMode.RASTER, -5, 10)
        }
        assertThrows(RpxNativeException.CanvasTooLarge::class.java) {
            engine.createDocument("x", DocumentMode.RASTER, 40_000, 40_000)
        }
    }

    @Test
    fun rustPanicBecomesAnExceptionAndTheProcessSurvives() {
        // Debug builds panic on purpose; release builds answer Unsupported.
        val error = runCatching { engine.triggerDebugPanic() }.exceptionOrNull()
        assertTrue(
            "unexpected: $error",
            error is RpxNativeException.NativePanic || error is RpxNativeException.Unsupported,
        )
        // Engine still works afterwards.
        val handle = engine.createDocument("After panic", DocumentMode.RASTER, 10, 10)
        engine.closeDocument(handle)
    }


    @Test
    fun renderWritesIntoCallerOwnedDirectBufferAndReusesIt() {
        val handle = engine.createDocument("Direct buffer", DocumentMode.RASTER, 128, 128)
        val width = 64
        val height = 48
        val bytes = ByteBuffer.allocateDirect(width * height * 4)
        try {
            for (index in 0 until bytes.capacity()) bytes.put(index, 0x7F.toByte())
            engine.renderToBuffer(handle, width, height, bytes)

            assertTrue(bytes.isDirect)
            for (index in 0 until bytes.capacity()) {
                assertEquals("byte $index should be transparent", 0, bytes.get(index).toInt())
            }

            // Reuse the same native allocation on the next render.
            for (index in 0 until bytes.capacity()) bytes.put(index, 0x55.toByte())
            engine.renderToBuffer(handle, width, height, bytes)
            assertEquals(0, bytes.get(0).toInt())
        } finally {
            engine.closeDocument(handle)
        }
    }

    @Test
    fun editorFrameRendersWhitePageOnGrayWorkspaceThroughJni() {
        val handle = engine.createDocument("Editor frame", DocumentMode.RASTER, 128, 128)
        val width = 64
        val height = 48
        val bytes = ByteBuffer.allocateDirect(width * height * 4)
        try {
            for (index in 0 until bytes.capacity()) bytes.put(index, 0x55.toByte())
            engine.renderEditorFrameToBuffer(handle, width, height, bytes)

            assertEquals(128, bytes.get(0).toInt() and 0xFF)
            assertEquals(128, bytes.get(1).toInt() and 0xFF)
            assertEquals(128, bytes.get(2).toInt() and 0xFF)
            assertEquals(255, bytes.get(3).toInt() and 0xFF)

            val center = (height / 2 * width + width / 2) * 4
            assertEquals(255, bytes.get(center).toInt() and 0xFF)
            assertEquals(255, bytes.get(center + 1).toInt() and 0xFF)
            assertEquals(255, bytes.get(center + 2).toInt() and 0xFF)
            assertEquals(255, bytes.get(center + 3).toInt() and 0xFF)

            // The SurfaceView uses an opaque buffer. Every pixel must be initialized,
            // not just the sampled corners and page center.
            for (pixel in 0 until width * height) {
                assertEquals(
                    "editor-frame alpha at pixel $pixel",
                    255,
                    bytes.get(pixel * 4 + 3).toInt() and 0xFF,
                )
            }
        } finally {
            engine.closeDocument(handle)
        }
    }

    @Test
    fun renderRejectsHeapAndUndersizedBuffers() {
        val handle = engine.createDocument("Invalid render buffer", DocumentMode.RASTER, 32, 32)
        try {
            assertThrows(RpxNativeException.InvalidArgument::class.java) {
                engine.renderToBuffer(handle, 8, 8, ByteBuffer.allocate(8 * 8 * 4))
            }
            assertThrows(RpxNativeException.InvalidArgument::class.java) {
                engine.renderToBuffer(handle, 8, 8, ByteBuffer.allocateDirect(8 * 8 * 4 - 1))
            }
        } finally {
            engine.closeDocument(handle)
        }
    }

    @Test
    fun initIsIdempotent() {
        val context = InstrumentationRegistry.getInstrumentation().targetContext
        RustEngine.create(File(context.filesDir, "engine-test"))
    }
    @Test
    fun rustThumbnailRendererUsesCallerOwnedDirectBuffer() {
        val handle = engine.createDocument("Thumbnail", DocumentMode.RASTER, 128, 96)
        val layer = engine.addLayer(handle, "Paint")
        val width = 64
        val height = 64
        val buffer = ByteBuffer.allocateDirect(width * height * 4)
        try {
            engine.setActiveLayer(handle, layer)
            engine.brushSet(handle, 42f, 1f, 1f, 1f, 30, 150, 240, false)
            engine.strokeBegin(handle, 64f, 48f, 1f)
            engine.strokeEnd(handle)

            for (index in 0 until buffer.capacity()) buffer.put(index, 0x55.toByte())
            engine.renderThumbnail(handle, width, height, buffer)

            assertTrue(buffer.isDirect)
            assertTrue(
                "thumbnail should contain the document's paint",
                (0 until buffer.capacity()).any { buffer.get(it).toInt() != 0 },
            )
        } finally {
            engine.closeDocument(handle)
        }
    }

    @Test
    fun thumbnailRendererRejectsHeapAndUndersizedBuffers() {
        val handle = engine.createDocument("Thumbnail buffers", DocumentMode.RASTER, 32, 32)
        try {
            assertThrows(RpxNativeException.InvalidArgument::class.java) {
                engine.renderThumbnail(handle, 8, 8, ByteBuffer.allocate(8 * 8 * 4))
            }
            assertThrows(RpxNativeException.InvalidArgument::class.java) {
                engine.renderThumbnail(handle, 8, 8, ByteBuffer.allocateDirect(8 * 8 * 4 - 1))
            }
        } finally {
            engine.closeDocument(handle)
        }
    }

    @Test
    fun imageImportPreviewIsEditorOnlyAndCancelIsNonDestructiveThroughJni() {
        val handle = engine.createDocument("Image import preview", DocumentMode.RASTER, 128, 128)
        val layer = engine.addLayer(handle, "Paint")
        val width = 64
        val height = 48
        val source = ByteBuffer.allocateDirect(4)
        val transparent = ByteBuffer.allocateDirect(width * height * 4)
        val editor = ByteBuffer.allocateDirect(width * height * 4)
        try {
            engine.setActiveLayer(handle, layer)
            engine.renderEditorFrameToBuffer(handle, width, height, editor)
            val before = engine.documentInfo(handle)
            assertEquals(0L, before.tilesAllocated)
            source.put(0, 0)
            source.put(1, 255.toByte())
            source.put(2, 0)
            source.put(3, 255.toByte())

            engine.beginImageImport(handle, 1, 1, source)
            for (index in 0 until transparent.capacity()) transparent.put(index, 0x55.toByte())
            engine.renderToBuffer(handle, width, height, transparent)
            assertTrue(
                "the temporary preview must not appear in transparent document/export output",
                (0 until transparent.capacity()).all { transparent.get(it).toInt() == 0 },
            )

            engine.renderEditorFrameToBuffer(handle, width, height, editor)
            val center = (height / 2 * width + width / 2) * 4
            assertEquals(0, editor.get(center).toInt() and 0xFF)
            assertEquals(255, editor.get(center + 1).toInt() and 0xFF)
            assertEquals(0, editor.get(center + 2).toInt() and 0xFF)
            assertEquals(255, editor.get(center + 3).toInt() and 0xFF)

            val initialQuad = engine.imageImportQuadScreen(handle)
            assertEquals(8, initialQuad.size)
            val movedQuad = initialQuad.copyOf()
            for (corner in 0 until 4) {
                movedQuad[corner * 2] += 3f
                movedQuad[corner * 2 + 1] += 2f
            }
            engine.updateImageImportQuadFromScreen(handle, movedQuad)
            val actualQuad = engine.imageImportQuadScreen(handle)
            for (index in movedQuad.indices) {
                assertEquals("quad coordinate $index", movedQuad[index], actualQuad[index], 0.01f)
            }
            assertThrows(RpxNativeException.InvalidArgument::class.java) {
                engine.updateImageImportQuadFromScreen(handle, FloatArray(7))
            }

            val during = engine.documentInfo(handle)
            assertEquals(before.tilesAllocated, during.tilesAllocated)
            assertTrue("preview is not a document history operation", !engine.undo(handle))

            engine.cancelImageImport(handle)
            engine.renderEditorFrameToBuffer(handle, width, height, editor)
            assertEquals(255, editor.get(center).toInt() and 0xFF)
            assertEquals(255, editor.get(center + 1).toInt() and 0xFF)
            assertEquals(255, editor.get(center + 2).toInt() and 0xFF)
            assertEquals(255, editor.get(center + 3).toInt() and 0xFF)
            assertEquals(before.tilesAllocated, engine.documentInfo(handle).tilesAllocated)
            assertTrue("Cancel does not create history", !engine.undo(handle))
        } finally {
            engine.closeDocument(handle)
        }
    }

    @Test
    fun imageImportRejectsHeapUndersizedOversizedAndInvalidDimensions() {
        val handle = engine.createDocument("Image import validation", DocumentMode.RASTER, 64, 64)
        try {
            assertThrows(RpxNativeException.InvalidArgument::class.java) {
                engine.beginImageImport(handle, 1, 1, ByteBuffer.allocate(4))
            }
            assertThrows(RpxNativeException.InvalidArgument::class.java) {
                engine.beginImageImport(handle, 1, 1, ByteBuffer.allocateDirect(3))
            }
            assertThrows(RpxNativeException.ResourceLimit::class.java) {
                engine.beginImageImport(handle, 4097, 4096, ByteBuffer.allocateDirect(0))
            }
            assertThrows(RpxNativeException.InvalidArgument::class.java) {
                engine.beginImageImport(handle, 0, 1, ByteBuffer.allocateDirect(4))
            }
        } finally {
            engine.closeDocument(handle)
        }
    }


}
