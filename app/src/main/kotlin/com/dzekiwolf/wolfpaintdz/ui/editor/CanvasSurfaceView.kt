package com.dzekiwolf.wolfpaintdz.ui.editor

import android.content.Context
import com.dzekiwolf.wolfpaintdz.BuildConfig
import android.graphics.Bitmap
import android.graphics.Canvas
import android.graphics.Color
import android.graphics.Paint
import android.graphics.PixelFormat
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
import java.util.concurrent.atomic.AtomicInteger
import kotlin.math.min

/**
 * SurfaceView that asks the Rust engine to composite the layers and blits the result.
 *
 * Redraw requests are serialized and coalesced. Pixel buffers are reused while the surface
 * size stays the same. Rust supplies an opaque editor frame with a white document page and
 * a neutral gray workspace; document pixels remain transparent in the underlying model.
 */
class CanvasSurfaceView(context: Context) : SurfaceView(context), SurfaceHolder.Callback {

    @Volatile var engine: NativeEngine? = null
        set(value) {
            field = value
            requestRedraw()
        }
    @Volatile var documentHandle: DocumentHandle? = null
        set(value) {
            field = value
            requestRedraw()
        }

    @Volatile var interpolateWhenZooming: Boolean = false
        set(value) {
            field = value
            requestRedraw()
        }
    @Volatile var pixelateSmallCanvas: Boolean = true
        set(value) {
            field = value
            requestRedraw()
        }

    private val scope = CoroutineScope(Dispatchers.Default + SupervisorJob())
    private val dirty = AtomicBoolean(false)
    private val renderScheduled = AtomicBoolean(false)
    private val destroyed = AtomicBoolean(false)
    private val frameLock = Any()
    private val mainHandler = Handler(Looper.getMainLooper())
    private val frameCallbackPending = AtomicBoolean(false)
    private val renderRetryCount = AtomicInteger(0)
    private val renderRetry = Runnable {
        if (!destroyed.get() && surfaceAvailable) {
            dirty.set(true)
            postFrameCallback()
        }
    }
    private val frameCallback = Choreographer.FrameCallback {
        frameCallbackPending.set(false)
        if (!destroyed.get() && surfaceAvailable && dirty.get()) {
            scheduleRender()
        }
    }
    @Volatile private var surfaceAvailable = false
    // SurfaceHolder cannot safely switch between software and hardware locks during one
    // surface lifetime. Select once, then keep the backend stable across every frame.
    @Volatile private var hardwareCanvasSupported: Boolean? = null
    @Volatile private var surfaceWidth = 0
    @Volatile private var surfaceHeight = 0
    @Volatile private var surfaceCreatedAtNanos = 0L
    @Volatile private var surfaceChangedAtNanos = 0L
    @Volatile private var lastFrameAttemptAtNanos = 0L
    @Volatile private var lastRenderFailure: String? = null
    @Volatile private var lastRenderPhase: String = "not-started"

    /** Diagnostic state for the first-frame regression test and debug HUD/log capture. */
    internal fun debugRenderState(): String = buildString {
        append("surfaceAvailable=$surfaceAvailable")
        append(", surfaceValid=${holder.surface.isValid}")
        append(", size=${surfaceWidth}x$surfaceHeight")
        append(", view=${width}x$height")
        append(", surfaceCreatedAt=$surfaceCreatedAtNanos")
        append(", surfaceChangedAt=$surfaceChangedAtNanos")
        append(", engineAttached=${engine != null}")
        append(", documentAttached=${documentHandle != null}")
        append(", dirty=${dirty.get()}")
        append(", renderScheduled=${renderScheduled.get()}")
        append(", frameCallbackPending=${frameCallbackPending.get()}")
        append(", destroyed=${destroyed.get()}")
        append(", hardwareCanvasSupported=$hardwareCanvasSupported")
        append(", lastFrameAttemptAt=$lastFrameAttemptAtNanos")
        append(", lastFramePresentedAt=$lastFramePresentedAtNanos")
        append(", retryCount=${renderRetryCount.get()}")
        append(", phase=$lastRenderPhase")
        append(", failure=$lastRenderFailure")
    }

    /**
     * Monotonic timestamp of the last complete Rust frame posted to SurfaceFlinger.
     * Kept visible to instrumentation tests so they can wait for a real frame rather
     * than sampling the SurfaceView's initial opaque-black buffer.
     */
    @Volatile
    internal var lastFramePresentedAtNanos: Long = 0L
        private set

    private val density = resources.displayMetrics.density
    // Rust has already sampled the document to the exact surface dimensions. Filtering a 1:1 blit here would not interpolate canvas pixels.
    private val bitmapPaint = Paint()
    private var frameBitmap: Bitmap? = null
    private var frameDirectBuffer: ByteBuffer? = null
    private var frameWidth = 0
    private var frameHeight = 0

    // BuildConfig is deterministic across Android variants: visible in debug, absent in release.
    private val debugHudEnabled = BuildConfig.DEBUG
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
    private var fpsWindowRustNanos = 0L
    private var fpsWindowCopyNanos = 0L
    private var fpsWindowSurfaceNanos = 0L
    private var fpsLabel = "FPS --  ·  -- ms"
    private val statusPagePaint = Paint(Paint.ANTI_ALIAS_FLAG).apply {
        color = Color.WHITE
    }
    private val statusCardPaint = Paint(Paint.ANTI_ALIAS_FLAG).apply {
        color = Color.argb(238, 22, 24, 31)
    }
    private val statusTitlePaint = Paint(Paint.ANTI_ALIAS_FLAG).apply {
        color = Color.WHITE
        textSize = 14f * density
        typeface = Typeface.create(Typeface.DEFAULT, Typeface.BOLD)
    }
    private val statusBodyPaint = Paint(Paint.ANTI_ALIAS_FLAG).apply {
        color = Color.rgb(205, 210, 220)
        textSize = 11f * density
        typeface = Typeface.create(Typeface.DEFAULT, Typeface.NORMAL)
    }

    init {
        holder.addCallback(this)
        holder.setFormat(PixelFormat.OPAQUE)
        setZOrderOnTop(false)
    }

    // ── lifecycle ─────────────────────────────────────────────────────────────

    override fun surfaceCreated(holder: SurfaceHolder) {
        surfaceCreatedAtNanos = System.nanoTime()
        surfaceAvailable = true
        lastRenderPhase = "surface-created"
        requestRedraw()
    }

    override fun surfaceChanged(holder: SurfaceHolder, format: Int, width: Int, height: Int) {
        surfaceWidth = width
        surfaceHeight = height
        surfaceAvailable = true
        surfaceChangedAtNanos = System.nanoTime()
        lastRenderPhase = "surface-changed"
        lastFramePresentedAtNanos = 0L
        renderRetryCount.set(0)
        mainHandler.removeCallbacks(renderRetry)
        // Rendering and any placeholder draw happen on the render dispatcher.
        requestRedraw()
    }

    override fun surfaceDestroyed(holder: SurfaceHolder) {
        surfaceAvailable = false
        surfaceWidth = 0
        surfaceHeight = 0
        lastRenderPhase = "surface-destroyed"
        lastFramePresentedAtNanos = 0L
        mainHandler.removeCallbacks(renderRetry)
        renderRetryCount.set(0)
    }

    fun destroy() {
        if (!destroyed.compareAndSet(false, true)) return
        scope.cancel()
        mainHandler.removeCallbacks(renderRetry)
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
        lastFrameAttemptAtNanos = System.nanoTime()
        lastRenderPhase = "draw-entered"
        if (destroyed.get() || !surfaceAvailable) {
            lastRenderPhase = "draw-skipped-no-surface"
            return@synchronized
        }
        val frameStartedNanos = if (debugHudEnabled) System.nanoTime() else 0L
        val engine = this.engine
        val document = this.documentHandle
        val width = surfaceWidth
        val height = surfaceHeight
        if (width <= 0 || height <= 0) {
            lastRenderPhase = "draw-skipped-zero-size"
            return@synchronized
        }
        if (engine == null || document == null) {
            lastRenderPhase = "draw-waiting-for-native-attachments"
            drawStatusFrame("Preparing canvas", "Waiting for the native engine and document")
            return@synchronized
        }

        try {
            lastRenderFailure = null
            lastRenderPhase = "rendering-rust-frame"
            // Complete the expensive Rust composition and pixel-buffer copy before
            // locking the Android surface. Holding lockCanvas() during native raster
            // work blocks SurfaceFlinger and can turn a slow frame into visible jank.
            val bitmap = ensureFrameBuffer(width, height)
            val expectedBytes = Math.multiplyExact(Math.multiplyExact(width, height), 4)
            val directBuffer = checkNotNull(frameDirectBuffer)
            if (directBuffer.capacity() < expectedBytes) {
                throw IllegalStateException(
                    "Render buffer capacity mismatch: expected $expectedBytes bytes, " +
                        "got ${directBuffer.capacity()}",
                )
            }

            directBuffer.clear()
            directBuffer.limit(expectedBytes)
            val rustStartedNanos = System.nanoTime()
            engine.renderEditorFrameToBuffer(
                document,
                width,
                height,
                directBuffer,
                interpolateWhenZooming,
                pixelateSmallCanvas,
            )
            val rustRenderNanos = System.nanoTime() - rustStartedNanos
            lastRenderPhase = "rust-frame-rendered"

            directBuffer.position(0)
            directBuffer.limit(expectedBytes)
            val bitmapCopyStartedNanos = System.nanoTime()
            bitmap.copyPixelsFromBuffer(directBuffer)
            val bitmapCopyNanos = System.nanoTime() - bitmapCopyStartedNanos
            lastRenderPhase = "bitmap-copied"

            if (destroyed.get() || !surfaceAvailable) {
                lastRenderPhase = "frame-discarded-surface-unavailable"
                return@synchronized
            }
            val surfaceStartedNanos = System.nanoTime()
            val targetHolder = holder
            val targetCanvas = lockSurfaceCanvas() ?: run {
                lastRenderFailure = lastRenderFailure ?: "Unable to lock the drawing surface"
                lastRenderPhase = "lock-canvas-failed"
                scheduleRenderRetry()
                return@synchronized
            }
            try {
                lastRenderPhase = "drawing-to-surface"
                // A resize can race with a frame already being rendered. Drop that
                // stale-sized frame and request one using the new surface dimensions.
                if (targetCanvas.width != width || targetCanvas.height != height) {
                    // Hardware Canvas buffers are not preserved between posts; cover the
                    // stale-sized frame before asking for one with the new dimensions.
                    targetCanvas.drawColor(Color.rgb(128, 128, 128))
                    requestRedraw()
                    return@synchronized
                }

                // Rust supplies a complete opaque frame (white page + gray workspace).
                // The bitmap covers this exact-size Surface, so clearing the Surface first
                // adds a redundant full-frame fill immediately before drawing every pixel.
                targetCanvas.drawBitmap(bitmap, 0f, 0f, bitmapPaint)

                if (debugHudEnabled) {
                    drawFpsHud(targetCanvas)
                }
            } finally {
                targetHolder.unlockCanvasAndPost(targetCanvas)
            }
            // Record a frame only after Android accepted the completed buffer. This is
            // intentionally after unlockCanvasAndPost: a rendered Bitmap alone is not
            // proof that the opaque SurfaceView actually presented anything.
            val framePresentedAtNanos = System.nanoTime()
            if (debugHudEnabled) {
                recordRenderedFrame(
                    frameStartedNanos,
                    rustRenderNanos,
                    bitmapCopyNanos,
                    framePresentedAtNanos - surfaceStartedNanos,
                )
            }
            lastFramePresentedAtNanos = framePresentedAtNanos
            lastRenderPhase = "frame-posted"
            renderRetryCount.set(0)
            mainHandler.removeCallbacks(renderRetry)
        } catch (error: Exception) {
            lastRenderFailure = "${error.javaClass.simpleName}: ${error.message}"
            lastRenderPhase = "render-failed"
            Log.e(TAG, "Unable to render a canvas frame", error)
            drawStatusFrame(
                "Canvas render failed",
                error.message ?: error.javaClass.simpleName,
            )
            scheduleRenderRetry()
        }
    }

    /**
     * Never leave an opaque SurfaceView showing its default black buffer while the native
     * renderer is unavailable. The placeholder remains explicit about failures and is
     * replaced by the first complete Rust frame.
     */
    private fun lockSurfaceCanvas(): Canvas? {
        if (hardwareCanvasSupported != false) {
            try {
                return holder.lockHardwareCanvas().also {
                    hardwareCanvasSupported = true
                }
            } catch (error: Exception) {
                // Once lockCanvas() is used, Android keeps this Surface on the software
                // producer path until it is recreated. Remember the fallback for stability.
                if (hardwareCanvasSupported == null) {
                    Log.w(TAG, "Hardware Surface canvas unavailable; using software presentation", error)
                }
                hardwareCanvasSupported = false
            }
        }
        return try {
            holder.lockCanvas()
        } catch (error: Exception) {
            lastRenderFailure = "lockCanvas: ${error.javaClass.simpleName}: ${error.message}"
            Log.e(TAG, "Unable to lock the drawing surface", error)
            null
        }
    }

    private fun drawStatusFrame(title: String, detail: String) {
        if (destroyed.get() || !surfaceAvailable) return
        val targetCanvas = lockSurfaceCanvas() ?: return

        try {
            targetCanvas.drawColor(Color.rgb(128, 128, 128))
            val pageSide = min(targetCanvas.width * 0.82f, targetCanvas.height * 0.82f)
            if (pageSide > 0f) {
                val pageLeft = (targetCanvas.width - pageSide) * 0.5f
                val pageTop = (targetCanvas.height - pageSide) * 0.5f
                targetCanvas.drawRect(
                    pageLeft,
                    pageTop,
                    pageLeft + pageSide,
                    pageTop + pageSide,
                    statusPagePaint,
                )
            }

            val panelWidth = min(
                (targetCanvas.width - 24f * density).coerceAtLeast(0f),
                360f * density,
            )
            val panelHeight = 76f * density
            val left = (targetCanvas.width - panelWidth) * 0.5f
            val top = (targetCanvas.height - panelHeight) * 0.5f
            targetCanvas.drawRoundRect(
                left,
                top,
                left + panelWidth,
                top + panelHeight,
                12f * density,
                12f * density,
                statusCardPaint,
            )

            val textLeft = left + 16f * density
            val maxTextWidth = (panelWidth - 32f * density).coerceAtLeast(0f)
            targetCanvas.drawText(
                fitStatusText(title, maxTextWidth, statusTitlePaint),
                textLeft,
                top + 29f * density,
                statusTitlePaint,
            )
            targetCanvas.drawText(
                fitStatusText(detail.replace('\n', ' '), maxTextWidth, statusBodyPaint),
                textLeft,
                top + 52f * density,
                statusBodyPaint,
            )
        } finally {
            holder.unlockCanvasAndPost(targetCanvas)
        }
    }

    private fun fitStatusText(value: String, maxWidth: Float, paint: Paint): String {
        if (paint.measureText(value) <= maxWidth) return value
        var visible = value
        while (visible.isNotEmpty() && paint.measureText("$visible…") > maxWidth) {
            visible = visible.dropLast(1)
        }
        return if (visible.isEmpty()) "" else "$visible…"
    }

    private fun scheduleRenderRetry() {
        if (renderRetryCount.incrementAndGet() > MAX_AUTOMATIC_RENDER_RETRIES) return
        mainHandler.removeCallbacks(renderRetry)
        mainHandler.postDelayed(renderRetry, RENDER_RETRY_DELAY_MS)
    }

    private fun recordRenderedFrame(
        frameStartedNanos: Long,
        rustRenderNanos: Long,
        bitmapCopyNanos: Long,
        surfacePresentNanos: Long,
    ) {
        val now = System.nanoTime()
        if (fpsWindowStartNanos == 0L) fpsWindowStartNanos = frameStartedNanos
        fpsWindowFrames += 1
        fpsWindowRenderNanos += (now - frameStartedNanos).coerceAtLeast(0L)
        fpsWindowRustNanos += rustRenderNanos.coerceAtLeast(0L)
        fpsWindowCopyNanos += bitmapCopyNanos.coerceAtLeast(0L)
        fpsWindowSurfaceNanos += surfacePresentNanos.coerceAtLeast(0L)

        val windowDuration = now - fpsWindowStartNanos
        if (windowDuration >= FPS_WINDOW_NANOS && fpsWindowFrames > 0) {
            val fps = fpsWindowFrames * 1_000_000_000.0 / windowDuration
            val averageFrameMs = fpsWindowRenderNanos / fpsWindowFrames / 1_000_000.0
            val rustMs = fpsWindowRustNanos / fpsWindowFrames / 1_000_000.0
            val copyMs = fpsWindowCopyNanos / fpsWindowFrames / 1_000_000.0
            val surfaceMs = fpsWindowSurfaceNanos / fpsWindowFrames / 1_000_000.0
            fpsLabel = String.format(
                Locale.US,
                "FPS %.0f · %.1f ms (R %.1f C %.1f S %.1f %s)",
                fps,
                averageFrameMs,
                rustMs,
                copyMs,
                surfaceMs,
                if (hardwareCanvasSupported == true) "HW" else "SW",
            )
            fpsWindowStartNanos = now
            fpsWindowFrames = 0
            fpsWindowRenderNanos = 0L
            fpsWindowRustNanos = 0L
            fpsWindowCopyNanos = 0L
            fpsWindowSurfaceNanos = 0L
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
        const val MAX_AUTOMATIC_RENDER_RETRIES = 2
        const val RENDER_RETRY_DELAY_MS = 350L
    }
}

