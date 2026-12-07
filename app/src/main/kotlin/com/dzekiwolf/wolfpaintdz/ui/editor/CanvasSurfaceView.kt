package com.dzekiwolf.wolfpaintdz.ui.editor

import android.content.Context
import android.content.pm.ApplicationInfo
import android.graphics.Bitmap
import android.graphics.BitmapShader
import android.graphics.Canvas
import android.graphics.Color
import android.graphics.Paint
import android.graphics.PixelFormat
import android.graphics.Shader
import android.graphics.Typeface
import android.util.Log
import android.view.SurfaceHolder
import android.view.SurfaceView
import com.dzekiwolf.wolfpaintdz.core.DocumentHandle
import com.dzekiwolf.wolfpaintdz.core.NativeEngine
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.SupervisorJob
import kotlinx.coroutines.cancel
import kotlinx.coroutines.launch
import java.nio.ByteBuffer
import java.util.Locale
import java.util.concurrent.atomic.AtomicBoolean

/**
 * SurfaceView that asks the Rust engine to composite the layers and blits the result.
 *
 * Redraw requests are serialized and coalesced. Pixel buffers are reused while the surface
 * size stays the same. The transparency pattern is a repeated bitmap shader rather than
 * thousands of individual Canvas rectangles per frame.
 */
class CanvasSurfaceView(context: Context) : SurfaceView(context), SurfaceHolder.Callback {

    @Volatile var engine: NativeEngine? = null
    @Volatile var documentHandle: DocumentHandle? = null

    private val scope = CoroutineScope(Dispatchers.Default + SupervisorJob())
    private val dirty = AtomicBoolean(false)
    private val renderScheduled = AtomicBoolean(false)
    private val destroyed = AtomicBoolean(false)
    private val frameLock = Any()
    @Volatile private var surfaceAvailable = false

    private val density = resources.displayMetrics.density
    private val checkerBitmap = createCheckerBitmap()
    private val checkerPaint = Paint().apply {
        isFilterBitmap = false
        shader = BitmapShader(
            checkerBitmap,
            Shader.TileMode.REPEAT,
            Shader.TileMode.REPEAT,
        )
    }
    private val bitmapPaint = Paint(Paint.FILTER_BITMAP_FLAG)
    private var frameBitmap: Bitmap? = null
    private var framePixels = IntArray(0)
    private var frameBytes = ByteArray(0)
    private var frameDirectBuffer: ByteBuffer? = null
    private var frameWidth = 0
    private var frameHeight = 0

    // The overlay is absent from non-debuggable builds.
    private val debugHudEnabled =
        context.applicationInfo.flags and ApplicationInfo.FLAG_DEBUGGABLE != 0
    private val fpsBackgroundPaint = Paint(Paint.ANTI_ALIAS_FLAG).apply {
        color = Color.argb(205, 18, 20, 27)
    }
    private val fpsTextPaint = Paint(Paint.ANTI_ALIAS_FLAG).apply {
        color = Color.WHITE
        textSize = 12f * density
        typeface = Typeface.create(Typeface.MONOSPACE, Typeface.BOLD)
    }
    private var fpsWindowStartNanos = 0L
    private var fpsWindowFrames = 0
    private var fpsWindowRenderNanos = 0L
    private var fpsLabel = "FPS --  ·  -- ms"

    init {
        holder.addCallback(this)
        holder.setFormat(PixelFormat.OPAQUE)
        setZOrderOnTop(false)
    }

    // ── lifecycle ─────────────────────────────────────────────────────────────

    override fun surfaceCreated(holder: SurfaceHolder) {
        surfaceAvailable = true
        requestRedraw()
    }

    override fun surfaceChanged(holder: SurfaceHolder, format: Int, width: Int, height: Int) {
        surfaceAvailable = true
        requestRedraw()
    }

    override fun surfaceDestroyed(holder: SurfaceHolder) {
        surfaceAvailable = false
    }

    fun destroy() {
        if (!destroyed.compareAndSet(false, true)) return
        scope.cancel()
        synchronized(frameLock) {
            frameBitmap?.recycle()
            frameBitmap = null
            framePixels = IntArray(0)
            frameBytes = ByteArray(0)
            frameDirectBuffer = null
            frameWidth = 0
            frameHeight = 0
            if (!checkerBitmap.isRecycled) checkerBitmap.recycle()
        }
    }

    // ── rendering ─────────────────────────────────────────────────────────────

    /**
     * Multiple input events can arrive faster than a frame can be rendered. Keep only
     * the newest invalidation while one render is running instead of spawning one job
     * (and one competing lockCanvas call) per event.
     */
    fun requestRedraw() {
        if (destroyed.get()) return
        dirty.set(true)
        if (!surfaceAvailable) return
        scheduleRender()
    }

    private fun scheduleRender() {
        if (destroyed.get() || !surfaceAvailable) return
        if (!renderScheduled.compareAndSet(false, true)) return

        scope.launch {
            try {
                while (!destroyed.get() && surfaceAvailable && dirty.getAndSet(false)) {
                    drawFrame()
                }
            } finally {
                renderScheduled.set(false)
                // A request can arrive after the loop's final dirty check but before
                // renderScheduled is cleared. Re-check after releasing the flag.
                if (!destroyed.get() && surfaceAvailable && dirty.get()) {
                    scheduleRender()
                }
            }
        }
    }

    private fun ensureFrameBuffer(width: Int, height: Int): Bitmap {
        require(width > 0 && height > 0) { "surface dimensions must be positive" }
        if (frameBitmap == null || frameWidth != width || frameHeight != height) {
            frameBitmap?.recycle()
            val pixelCount = Math.multiplyExact(width, height)
            val byteCount = Math.multiplyExact(pixelCount, 4)
            frameBitmap = Bitmap.createBitmap(width, height, Bitmap.Config.ARGB_8888)
            framePixels = IntArray(pixelCount)
            frameBytes = ByteArray(byteCount)
            frameDirectBuffer = ByteBuffer.allocateDirect(byteCount)
            frameWidth = width
            frameHeight = height
        }
        return checkNotNull(frameBitmap)
    }

    private fun drawFrame() = synchronized(frameLock) {
        if (destroyed.get() || !surfaceAvailable) return@synchronized
        val frameStartedNanos = if (debugHudEnabled) System.nanoTime() else 0L
        val targetHolder = holder
        val engine = engine ?: return@synchronized
        val document = documentHandle ?: return@synchronized
        val targetCanvas = try {
            targetHolder.lockCanvas()
        } catch (error: Exception) {
            Log.w(TAG, "Unable to lock the drawing surface", error)
            null
        } ?: return@synchronized

        try {
            val width = targetCanvas.width
            val height = targetCanvas.height
            drawCheckerboard(targetCanvas, width, height)

            val bitmap = ensureFrameBuffer(width, height)
            val expectedBytes = Math.multiplyExact(framePixels.size, 4)
            val directBuffer = checkNotNull(frameDirectBuffer)
            directBuffer.clear()
            engine.renderToBuffer(document, width, height, directBuffer)

            // JNI writes into this reusable direct buffer. Copy once into the reusable
            // heap array because the current Bitmap.setPixels path consumes IntArray.
            // Neither the Rust frame Vec nor a fresh Java ByteArray is created per frame.
            if (directBuffer.capacity() < expectedBytes || frameBytes.size != expectedBytes) {
                Log.e(TAG, "Render buffer capacity mismatch; expected $expectedBytes bytes")
                return@synchronized
            }
            directBuffer.position(0)
            directBuffer.get(frameBytes, 0, expectedBytes)

            // Convert Rust RGBA8 to Android ARGB8 into a reusable array.
            for (index in framePixels.indices) {
                val offset = index * 4
                val red = frameBytes[offset].toInt() and 0xFF
                val green = frameBytes[offset + 1].toInt() and 0xFF
                val blue = frameBytes[offset + 2].toInt() and 0xFF
                val alpha = frameBytes[offset + 3].toInt() and 0xFF
                framePixels[index] = (alpha shl 24) or (red shl 16) or (green shl 8) or blue
            }
            bitmap.setPixels(framePixels, 0, width, 0, 0, width, height)
            targetCanvas.drawBitmap(bitmap, 0f, 0f, bitmapPaint)

            if (debugHudEnabled) {
                recordRenderedFrame(frameStartedNanos)
                drawFpsHud(targetCanvas)
            }
        } catch (error: Exception) {
            Log.w(TAG, "Unable to render a canvas frame", error)
        } finally {
            targetHolder.unlockCanvasAndPost(targetCanvas)
        }
    }

    private fun drawCheckerboard(canvas: Canvas, width: Int, height: Int) {
        canvas.drawRect(0f, 0f, width.toFloat(), height.toFloat(), checkerPaint)
    }

    private fun recordRenderedFrame(frameStartedNanos: Long) {
        val now = System.nanoTime()
        if (fpsWindowStartNanos == 0L) fpsWindowStartNanos = frameStartedNanos
        fpsWindowFrames += 1
        fpsWindowRenderNanos += (now - frameStartedNanos).coerceAtLeast(0L)

        val windowDuration = now - fpsWindowStartNanos
        if (windowDuration >= FPS_WINDOW_NANOS && fpsWindowFrames > 0) {
            val fps = fpsWindowFrames * 1_000_000_000.0 / windowDuration
            val averageFrameMs = fpsWindowRenderNanos / fpsWindowFrames / 1_000_000.0
            fpsLabel = String.format(Locale.US, "FPS %.0f  ·  %.1f ms", fps, averageFrameMs)
            fpsWindowStartNanos = now
            fpsWindowFrames = 0
            fpsWindowRenderNanos = 0L
        }
    }

    private fun drawFpsHud(canvas: Canvas) {
        val padding = 8f * density
        val textWidth = fpsTextPaint.measureText(fpsLabel)
        val font = fpsTextPaint.fontMetrics
        val height = font.descent - font.ascent + padding * 2f
        val width = textWidth + padding * 2f
        val right = canvas.width - 12f * density
        val left = right - width
        val top = 12f * density
        canvas.drawRoundRect(left, top, right, top + height, 8f * density, 8f * density, fpsBackgroundPaint)
        canvas.drawText(fpsLabel, left + padding, top + padding - font.ascent, fpsTextPaint)
    }

    private companion object {
        const val TAG = "DZP.CanvasSurface"
        const val FPS_WINDOW_NANOS = 1_000_000_000L
    }
}

private fun createCheckerBitmap(): Bitmap {
    val cellSize = 20
    val patternSize = cellSize * 2
    val pixels = IntArray(patternSize * patternSize) { index ->
        val x = index % patternSize
        val y = index / patternSize
        val cellX = x / cellSize
        val cellY = y / cellSize
        if ((cellX + cellY) % 2 == 0) Color.LTGRAY else Color.WHITE
    }
    return Bitmap.createBitmap(patternSize, patternSize, Bitmap.Config.ARGB_8888).apply {
        setPixels(pixels, 0, patternSize, 0, 0, patternSize, patternSize)
    }
}
