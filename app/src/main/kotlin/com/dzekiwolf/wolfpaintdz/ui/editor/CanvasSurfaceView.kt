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
import android.os.Handler
import android.os.Looper
import android.util.Log
import android.view.Choreographer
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
    private val mainHandler = Handler(Looper.getMainLooper())
    private val frameCallbackPending = AtomicBoolean(false)
    private val frameCallback = Choreographer.FrameCallback {
        frameCallbackPending.set(false)
        if (!destroyed.get() && surfaceAvailable && dirty.get()) {
            scheduleRender()
        }
    }
    @Volatile private var surfaceAvailable = false
    @Volatile private var surfaceWidth = 0
    @Volatile private var surfaceHeight = 0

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
        surfaceWidth = width
        surfaceHeight = height
        surfaceAvailable = true
        requestRedraw()
    }

    override fun surfaceDestroyed(holder: SurfaceHolder) {
        surfaceAvailable = false
        surfaceWidth = 0
        surfaceHeight = 0
    }

    fun destroy() {
        if (!destroyed.compareAndSet(false, true)) return
        scope.cancel()
        mainHandler.post {
            Choreographer.getInstance().removeFrameCallback(frameCallback)
            frameCallbackPending.set(false)
        }
        synchronized(frameLock) {
            frameBitmap?.recycle()
            frameBitmap = null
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
        postFrameCallback()
    }

    /**
     * Render at most once per display refresh. Input is never dropped: dirty stays set
     * while a frame is running and schedules the next VSync after the current draw ends.
     * This prevents rapid MotionEvent bursts from causing multiple redundant full frames
     * between two screen refreshes.
     */
    private fun postFrameCallback() {
        if (destroyed.get() || !surfaceAvailable) return
        if (!frameCallbackPending.compareAndSet(false, true)) return

        mainHandler.post {
            if (destroyed.get() || !surfaceAvailable) {
                frameCallbackPending.set(false)
            } else {
                Choreographer.getInstance().postFrameCallback(frameCallback)
            }
        }
    }

    private fun scheduleRender() {
        if (destroyed.get() || !surfaceAvailable) return
        if (!renderScheduled.compareAndSet(false, true)) return

        scope.launch {
            try {
                if (!destroyed.get() && surfaceAvailable && dirty.getAndSet(false)) {
                    drawFrame()
                }
            } finally {
                renderScheduled.set(false)
                // Requests arriving during drawFrame remain dirty and are rendered at
                // the next VSync instead of immediately starting another frame.
                if (!destroyed.get() && surfaceAvailable && dirty.get()) {
                    postFrameCallback()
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
            frameDirectBuffer = ByteBuffer.allocateDirect(byteCount)
            frameWidth = width
            frameHeight = height
        }
        return checkNotNull(frameBitmap)
    }


    private fun drawFrame() = synchronized(frameLock) {
        if (destroyed.get() || !surfaceAvailable) return@synchronized
        val frameStartedNanos = if (debugHudEnabled) System.nanoTime() else 0L
        val engine = engine ?: return@synchronized
        val document = documentHandle ?: return@synchronized
        val width = surfaceWidth
        val height = surfaceHeight
        if (width <= 0 || height <= 0) return@synchronized

        try {
            // Complete the expensive Rust composition and pixel-buffer copy before
            // locking the Android surface. Holding lockCanvas() during native raster
            // work blocks SurfaceFlinger and can turn a slow frame into visible jank.
            val bitmap = ensureFrameBuffer(width, height)
            val expectedBytes = Math.multiplyExact(Math.multiplyExact(width, height), 4)
            val directBuffer = checkNotNull(frameDirectBuffer)
            if (directBuffer.capacity() < expectedBytes) {
                Log.e(
                    TAG,
                    "Render buffer capacity mismatch; expected $expectedBytes bytes, " +
                        "got ${directBuffer.capacity()}",
                )
                return@synchronized
            }

            directBuffer.clear()
            directBuffer.limit(expectedBytes)
            engine.renderToBuffer(document, width, height, directBuffer)

            directBuffer.position(0)
            directBuffer.limit(expectedBytes)
            bitmap.copyPixelsFromBuffer(directBuffer)

            if (destroyed.get() || !surfaceAvailable) return@synchronized
            val targetHolder = holder
            val targetCanvas = try {
                targetHolder.lockCanvas()
            } catch (error: Exception) {
                Log.w(TAG, "Unable to lock the drawing surface", error)
                null
            } ?: return@synchronized

            try {
                // A resize can race with a frame already being rendered. Drop that
                // stale-sized frame and request one using the new surface dimensions.
                if (targetCanvas.width != width || targetCanvas.height != height) {
                    requestRedraw()
                    return@synchronized
                }

                drawCheckerboard(targetCanvas, width, height)
                targetCanvas.drawBitmap(bitmap, 0f, 0f, bitmapPaint)

                if (debugHudEnabled) {
                    recordRenderedFrame(frameStartedNanos)
                    drawFpsHud(targetCanvas)
                }
            } finally {
                targetHolder.unlockCanvasAndPost(targetCanvas)
            }
        } catch (error: Exception) {
            Log.w(TAG, "Unable to render a canvas frame", error)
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
