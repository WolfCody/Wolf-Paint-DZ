package com.dzekiwolf.wolfpaintdz.core

import java.nio.ByteBuffer

interface NativeEngine {
    val version: String
    @Throws(RpxNativeException::class) fun createDocument(name: String, mode: DocumentMode, width: Int, height: Int): DocumentHandle
    @Throws(RpxNativeException::class) fun documentInfo(handle: DocumentHandle): DocumentInfo
    @Throws(RpxNativeException::class) fun documentName(handle: DocumentHandle): String
    @Throws(RpxNativeException::class) fun closeDocument(handle: DocumentHandle)
    @Throws(RpxNativeException::class) fun openDocuments(): List<DocumentHandle>

    @Throws(RpxNativeException::class) fun addLayer(handle: DocumentHandle, name: String): Long
    @Throws(RpxNativeException::class) fun removeLayer(handle: DocumentHandle, layerId: Long)
    @Throws(RpxNativeException::class) fun renameLayer(handle: DocumentHandle, layerId: Long, name: String)
    /** Moves the layer to a zero-based bottom-to-top position. */
    @Throws(RpxNativeException::class) fun moveLayer(handle: DocumentHandle, layerId: Long, targetIndex: Int)
    @Throws(RpxNativeException::class) fun setActiveLayer(handle: DocumentHandle, layerId: Long)
    @Throws(RpxNativeException::class) fun setLayerVisible(handle: DocumentHandle, layerId: Long, visible: Boolean)
    @Throws(RpxNativeException::class) fun setLayerOpacity(handle: DocumentHandle, layerId: Long, opacity: Float)
    @Throws(RpxNativeException::class) fun setLayerLocked(handle: DocumentHandle, layerId: Long, locked: Boolean)

    @Throws(RpxNativeException::class) fun brushSet(handle: DocumentHandle, size: Float, hardness: Float,
        opacity: Float, flow: Float, r: Int, g: Int, b: Int, eraser: Boolean)
    @Throws(RpxNativeException::class) fun strokeBegin(handle: DocumentHandle, x: Float, y: Float, pressure: Float)
    @Throws(RpxNativeException::class) fun strokePoints(handle: DocumentHandle, points: FloatArray)
    @Throws(RpxNativeException::class) fun strokeEnd(handle: DocumentHandle)
    @Throws(RpxNativeException::class) fun strokeCancel(handle: DocumentHandle)

    /** Copies a direct, straight-alpha RGBA8 source into a temporary Rust image preview. */
    @Throws(RpxNativeException::class)
    fun beginImageImport(handle: DocumentHandle, width: Int, height: Int, rgba: ByteBuffer)

    /** Returns TL, TR, BR, BL image-import corners in SurfaceView-local pixels. */
    @Throws(RpxNativeException::class)
    fun imageImportQuadScreen(handle: DocumentHandle): FloatArray

    /** Updates the temporary image's screen-space corners through the Rust viewport. */
    @Throws(RpxNativeException::class)
    fun updateImageImportQuadFromScreen(handle: DocumentHandle, screenPoints: FloatArray)

    /** Drops the temporary image preview without modifying document tiles or history. */
    @Throws(RpxNativeException::class)
    fun cancelImageImport(handle: DocumentHandle)

    @Throws(RpxNativeException::class) fun undo(handle: DocumentHandle): Boolean
    @Throws(RpxNativeException::class) fun redo(handle: DocumentHandle): Boolean

    /**
     * Renders premultiplied RGBA8 pixels into caller-owned direct memory.
     * The byte layout is suitable for Bitmap.Config.ARGB_8888.copyPixelsFromBuffer
     * on the supported little-endian Android ABIs.
     * The buffer must be direct and have at least screenW * screenH * 4 bytes of capacity.
     */
    @Throws(RpxNativeException::class)
    fun renderToBuffer(handle: DocumentHandle, screenW: Int, screenH: Int, buffer: ByteBuffer)

    /** Opaque editor presentation frame: white document page and #808080 workspace. */
    @Throws(RpxNativeException::class)
    fun renderEditorFrameToBuffer(
        handle: DocumentHandle,
        screenW: Int,
        screenH: Int,
        buffer: ByteBuffer,
        interpolateWhenZooming: Boolean = false,
        pixelateSmallCanvas: Boolean = true,
    )

    /** Fit-to-canvas Rust preview into caller-owned direct memory; editor viewport is unchanged. */
    @Throws(RpxNativeException::class)
    fun renderThumbnail(handle: DocumentHandle, width: Int, height: Int, buffer: ByteBuffer)

    @Throws(RpxNativeException::class) fun viewportUpdate(handle: DocumentHandle,
        panX: Float, panY: Float, zoom: Float, rotDeg: Float,
        pivotX: Float, pivotY: Float, screenW: Int, screenH: Int)
}
