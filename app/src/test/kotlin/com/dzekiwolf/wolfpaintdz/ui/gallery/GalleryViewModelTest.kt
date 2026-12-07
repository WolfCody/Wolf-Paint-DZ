package com.dzekiwolf.wolfpaintdz.ui.gallery

import com.dzekiwolf.wolfpaintdz.core.DocumentHandle
import com.dzekiwolf.wolfpaintdz.core.DocumentInfo
import com.dzekiwolf.wolfpaintdz.core.DocumentMode
import com.dzekiwolf.wolfpaintdz.core.EngineState
import com.dzekiwolf.wolfpaintdz.core.NativeEngine
import com.dzekiwolf.wolfpaintdz.core.RpxNativeException
import java.nio.ByteBuffer
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.ExperimentalCoroutinesApi
import kotlinx.coroutines.test.UnconfinedTestDispatcher
import kotlinx.coroutines.test.resetMain
import kotlinx.coroutines.test.runTest
import kotlinx.coroutines.test.setMain
import org.junit.After
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertTrue
import org.junit.Before
import org.junit.Test

/** Fake that follows the same rules as the Rust engine for the cases under test. */
private class FakeEngine : NativeEngine {
    override val version = "fake"
    private val docs = linkedMapOf<Long, Pair<String, DocumentInfo>>()
    private var next = 1L

    override fun createDocument(name: String, mode: DocumentMode, width: Int, height: Int): DocumentHandle {
        if (name.isBlank()) throw RpxNativeException.InvalidArgument("empty name")
        if (width > 32_768 || height > 32_768) throw RpxNativeException.CanvasTooLarge("too large")
        val info = DocumentInfo(mode, width, height, 256, (width + 255) / 256, (height + 255) / 256, 0, 0, width.toLong() * height * 4)
        val handle = next++
        docs[handle] = name to info
        return DocumentHandle(handle)
    }

    override fun documentInfo(handle: DocumentHandle) = docs[handle.raw]?.second ?: throw RpxNativeException.InvalidHandle("closed")
    override fun documentName(handle: DocumentHandle) = docs[handle.raw]?.first ?: throw RpxNativeException.InvalidHandle("closed")
    override fun closeDocument(handle: DocumentHandle) {
        docs.remove(handle.raw) ?: throw RpxNativeException.InvalidHandle("closed")
    }
    override fun openDocuments() = docs.keys.map { DocumentHandle(it) }

    private fun requireOpen(handle: DocumentHandle) {
        if (handle.raw !in docs) throw RpxNativeException.InvalidHandle("closed")
    }

    private var nextLayerId = 1L

    override fun addLayer(handle: DocumentHandle, name: String): Long {
        requireOpen(handle)
        if (name.isBlank()) throw RpxNativeException.InvalidArgument("empty layer name")
        return nextLayerId++
    }

    override fun removeLayer(handle: DocumentHandle, layerId: Long) = requireOpen(handle)
    override fun renameLayer(handle: DocumentHandle, layerId: Long, name: String) = requireOpen(handle)
    override fun moveLayer(handle: DocumentHandle, layerId: Long, targetIndex: Int) = requireOpen(handle)
    override fun setActiveLayer(handle: DocumentHandle, layerId: Long) = requireOpen(handle)
    override fun setLayerVisible(handle: DocumentHandle, layerId: Long, visible: Boolean) = requireOpen(handle)
    override fun setLayerOpacity(handle: DocumentHandle, layerId: Long, opacity: Float) = requireOpen(handle)
    // Gallery tests do not exercise layer pixels, but this fake must satisfy the full engine contract.
    override fun setLayerLocked(handle: DocumentHandle, layerId: Long, locked: Boolean) = requireOpen(handle)

    override fun brushSet(
        handle: DocumentHandle,
        size: Float,
        hardness: Float,
        opacity: Float,
        flow: Float,
        r: Int,
        g: Int,
        b: Int,
        eraser: Boolean,
    ) = requireOpen(handle)

    override fun strokeBegin(handle: DocumentHandle, x: Float, y: Float, pressure: Float) = requireOpen(handle)
    override fun strokePoints(handle: DocumentHandle, points: FloatArray) = requireOpen(handle)
    override fun strokeEnd(handle: DocumentHandle) = requireOpen(handle)
    override fun strokeCancel(handle: DocumentHandle) = requireOpen(handle)

    override fun undo(handle: DocumentHandle): Boolean {
        requireOpen(handle)
        return false
    }

    override fun redo(handle: DocumentHandle): Boolean {
        requireOpen(handle)
        return false
    }

    override fun beginImageImport(handle: DocumentHandle, width: Int, height: Int, rgba: ByteBuffer) {
        requireOpen(handle)
    }

    override fun imageImportQuadScreen(handle: DocumentHandle): FloatArray {
        requireOpen(handle)
        return FloatArray(8)
    }

    override fun updateImageImportQuadFromScreen(handle: DocumentHandle, screenPoints: FloatArray) {
        requireOpen(handle)
        require(screenPoints.size == 8)
    }

    override fun cancelImageImport(handle: DocumentHandle) {
        requireOpen(handle)
    }

    override fun renderToBuffer(handle: DocumentHandle, screenW: Int, screenH: Int, buffer: ByteBuffer) {
        render(handle, screenW, screenH, buffer)
    }

    override fun renderEditorFrameToBuffer(
        handle: DocumentHandle,
        screenW: Int,
        screenH: Int,
        buffer: ByteBuffer,
        interpolateWhenZooming: Boolean,
        pixelateSmallCanvas: Boolean,
    ) {
        render(handle, screenW, screenH, buffer)
    }

    override fun renderThumbnail(handle: DocumentHandle, width: Int, height: Int, buffer: ByteBuffer) {
        render(handle, width, height, buffer)
    }

    private fun render(handle: DocumentHandle, width: Int, height: Int, buffer: ByteBuffer) {
        requireOpen(handle)
        require(width > 0 && height > 0) { "render dimensions must be positive" }
        require(buffer.isDirect) { "render buffer must be direct" }
        val byteCount = Math.multiplyExact(Math.multiplyExact(width, height), 4)
        require(buffer.capacity() >= byteCount) { "render buffer is too small" }
        for (index in 0 until byteCount) buffer.put(index, 0)
    }

    override fun viewportUpdate(
        handle: DocumentHandle,
        panX: Float,
        panY: Float,
        zoom: Float,
        rotDeg: Float,
        pivotX: Float,
        pivotY: Float,
        screenW: Int,
        screenH: Int,
    ) = requireOpen(handle)
}

@OptIn(ExperimentalCoroutinesApi::class)
class GalleryViewModelTest {
    private val dispatcher = UnconfinedTestDispatcher()

    @Before fun setUp() = Dispatchers.setMain(dispatcher)
    @After fun tearDown() = Dispatchers.resetMain()

    private fun viewModel(engine: FakeEngine = FakeEngine()) =
        GalleryViewModel(EngineState.Ready(engine), dispatcher)

    @Test
    fun startsEmptyAndReady() = runTest {
        val vm = viewModel()
        assertTrue(vm.state.value.engine is EngineStatus.Ready)
        assertTrue(vm.state.value.documents.isEmpty())
    }

    @Test
    fun createsADocumentAndClosesTheDialog() = runTest {
        val vm = viewModel()
        vm.showCreateDialog()
        vm.createDocument("Poster", DocumentMode.RASTER, 8000, 8000)
        val state = vm.state.value
        assertEquals(1, state.documents.size)
        assertEquals("Poster", state.documents[0].name)
        assertEquals(8000, state.documents[0].info.width)
        assertFalse(state.isCreateDialogVisible)
        assertFalse(state.isBusy)
    }

    @Test
    fun invalidInputKeepsTheDialogOpenWithAnError() = runTest {
        val vm = viewModel()
        vm.showCreateDialog()
        vm.createDocument(" ", DocumentMode.RASTER, 100, 100)
        val state = vm.state.value
        assertTrue(state.isCreateDialogVisible)
        assertEquals(GalleryErrorKind.InvalidInput, state.createError?.kind)
        assertTrue(state.documents.isEmpty())
    }

    @Test
    fun tooLargeCanvasIsReportedAsSuch() = runTest {
        val vm = viewModel()
        vm.createDocument("x", DocumentMode.VECTOR, 40_000, 10)
        assertEquals(GalleryErrorKind.CanvasTooLarge, vm.state.value.createError?.kind)
    }

    @Test
    fun closingRemovesTheCard() = runTest {
        val vm = viewModel()
        vm.createDocument("a", DocumentMode.RASTER, 10, 10)
        val handle = vm.state.value.documents.single().handle
        vm.closeDocument(handle)
        assertTrue(vm.state.value.documents.isEmpty())
        vm.closeDocument(handle) // double close must not crash
        assertTrue(vm.state.value.documents.isEmpty())
    }

    @Test
    fun picksUpDocumentsAlreadyOpenInTheEngine() = runTest {
        val engine = FakeEngine()
        engine.createDocument("old", DocumentMode.RASTER, 10, 10)
        val vm = viewModel(engine)
        assertEquals(listOf("old"), vm.state.value.documents.map { it.name })
    }

    @Test
    fun failedEngineDisablesCreation() = runTest {
        val vm = GalleryViewModel(EngineState.Failed("no library"), dispatcher)
        assertEquals(EngineStatus.Failed("no library"), vm.state.value.engine)
        vm.createDocument("x", DocumentMode.RASTER, 10, 10)
        assertTrue(vm.state.value.documents.isEmpty())
        assertEquals(null, vm.state.value.createError)
    }
    @Test
    fun selectionModeTracksAndClosesSelectedDocuments() = runTest {
        val vm = viewModel()
        vm.createDocument("one", DocumentMode.RASTER, 128, 128)
        vm.createDocument("two", DocumentMode.RASTER, 256, 256)
        val handles = vm.state.value.documents.map { it.handle }

        vm.toggleSelectionMode()
        vm.toggleDocumentSelection(handles.first())
        vm.toggleDocumentSelection(handles.last())

        assertTrue(vm.state.value.isSelectionMode)
        assertEquals(2, vm.state.value.selectedHandles.size)
        vm.closeSelectedDocuments()

        assertTrue(vm.state.value.documents.isEmpty())
        assertTrue(vm.state.value.selectedHandles.isEmpty())
        assertFalse(vm.state.value.isSelectionMode)
    }

    @Test
    fun visibleRasterCardCanRequestAndCacheARustThumbnail() = runTest {
        val vm = viewModel()
        vm.createDocument("Preview", DocumentMode.RASTER, 300, 180)
        val card = vm.state.value.documents.single()

        vm.requestThumbnail(card.handle)

        val updated = vm.state.value.documents.single()
        assertEquals(ThumbnailStatus.Ready, updated.thumbnailStatus)
        assertEquals(GalleryViewModel.THUMBNAIL_SIZE, updated.thumbnail?.width)
        assertEquals(GalleryViewModel.THUMBNAIL_SIZE, updated.thumbnail?.height)
        assertEquals(GalleryViewModel.THUMBNAIL_SIZE * GalleryViewModel.THUMBNAIL_SIZE * 4, updated.thumbnail?.rgba?.size)
    }

}
