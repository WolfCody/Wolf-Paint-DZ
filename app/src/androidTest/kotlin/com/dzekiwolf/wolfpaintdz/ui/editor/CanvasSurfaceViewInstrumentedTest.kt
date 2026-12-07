package com.dzekiwolf.wolfpaintdz.ui.editor

import android.graphics.Bitmap
import android.graphics.Color
import android.os.Handler
import android.os.Looper
import android.view.PixelCopy
import android.view.Surface
import android.view.Window
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.ui.Modifier
import androidx.compose.ui.test.junit4.createAndroidComposeRule
import androidx.compose.ui.viewinterop.AndroidView
import com.dzekiwolf.wolfpaintdz.MainActivity
import com.dzekiwolf.wolfpaintdz.WolfPaintApplication
import com.dzekiwolf.wolfpaintdz.core.DocumentMode
import com.dzekiwolf.wolfpaintdz.core.EngineState
import java.util.concurrent.CountDownLatch
import java.util.concurrent.atomic.AtomicReference
import java.util.concurrent.TimeUnit
import org.junit.Assert.assertEquals
import org.junit.Assert.assertTrue
import org.junit.Rule
import org.junit.Test

/**
 * Exercises the real Rust -> JNI -> direct ByteBuffer -> Bitmap -> SurfaceView path
 * while the SurfaceView is hosted by Compose, matching the production editor.
 *
 * The raw JNI test proves that Rust produced the right bytes. This test proves that
 * Android actually presents those bytes, and that the surrounding Compose window does
 * not cover the SurfaceView with its own black background.
 */
class CanvasSurfaceViewInstrumentedTest {
    @get:Rule
    val rule = createAndroidComposeRule<MainActivity>()

    @Test
    fun composeWindowShowsGrayWorkspaceAndWhiteRustCanvasInsteadOfBlackSurface() {
        val activity = rule.activity
        val application = activity.application as WolfPaintApplication
        val engine = (application.engineState as? EngineState.Ready)?.engine
            ?: error("Rust engine did not initialize for the instrumentation test")
        val handle = engine.createDocument(
            "SurfaceView presentation test",
            DocumentMode.RASTER,
            2048,
            2048,
        )
        val canvasView = AtomicReference<CanvasSurfaceView?>(null)

        try {
            rule.setContent {
                AndroidView(
                    factory = { context ->
                        CanvasSurfaceView(context).also { view ->
                            canvasView.set(view)
                            view.engine = engine
                            view.documentHandle = handle
                        }
                    },
                    modifier = Modifier.fillMaxSize(),
                )
            }

            rule.waitUntil(timeoutMillis = 10_000) {
                val view = canvasView.get()
                view != null &&
                    view.width > 0 &&
                    view.height > 0 &&
                    view.holder.surface.isValid &&
                    view.lastFramePresentedAtNanos > 0L
            }
            val view = requireNotNull(canvasView.get())

            val surfaceBitmap = Bitmap.createBitmap(
                view.width,
                view.height,
                Bitmap.Config.ARGB_8888,
            )
            try {
                val result = copySurface(view.holder.surface, surfaceBitmap)
                assertEquals("PixelCopy from SurfaceView failed", PixelCopy.SUCCESS, result)

                assertGrayWorkspace(surfaceBitmap, 0, 0, "SurfaceView surface corner")
                assertWhitePage(
                    surfaceBitmap,
                    surfaceBitmap.width / 2,
                    surfaceBitmap.height / 2,
                    "SurfaceView surface center",
                )
            } finally {
                surfaceBitmap.recycle()
            }

            // A Surface buffer can be correct while an opaque parent window covers it.
            // Also sample the final composed Activity window at the SurfaceView's bounds.
            val decor = activity.window.decorView
            val windowBitmap = Bitmap.createBitmap(
                decor.width.coerceAtLeast(1),
                decor.height.coerceAtLeast(1),
                Bitmap.Config.ARGB_8888,
            )
            try {
                val result = copyWindow(activity.window, windowBitmap)
                assertEquals("PixelCopy from Activity window failed", PixelCopy.SUCCESS, result)

                val location = IntArray(2)
                view.getLocationInWindow(location)
                val pageLeft = location[0]
                val pageTop = location[1]
                val pageCenterX = pageLeft + view.width / 2
                val pageCenterY = pageTop + view.height / 2

                assertTrue(
                    "SurfaceView bounds must be inside the copied Activity window: " +
                        "view=${view.width}x${view.height} at ${location.contentToString()}, " +
                        "window=${windowBitmap.width}x${windowBitmap.height}",
                    pageLeft >= 0 &&
                        pageTop >= 0 &&
                        pageLeft + view.width <= windowBitmap.width &&
                        pageTop + view.height <= windowBitmap.height,
                )
                assertGrayWorkspace(windowBitmap, pageLeft + 1, pageTop + 1, "composed window corner")
                assertWhitePage(windowBitmap, pageCenterX, pageCenterY, "composed window center")
            } finally {
                windowBitmap.recycle()
            }
        } finally {
            canvasView.get()?.let { view -> rule.activity.runOnUiThread { view.destroy() } }
            engine.closeDocument(handle)
        }
    }

    private fun assertGrayWorkspace(bitmap: Bitmap, x: Int, y: Int, label: String) {
        assertEquals(label, Color.rgb(128, 128, 128), bitmap.getPixel(x, y))
    }

    private fun assertWhitePage(bitmap: Bitmap, x: Int, y: Int, label: String) {
        assertEquals(label, Color.WHITE, bitmap.getPixel(x, y))
    }

    private fun copySurface(surface: Surface, bitmap: Bitmap): Int {
        val latch = CountDownLatch(1)
        var result = PixelCopy.ERROR_UNKNOWN
        PixelCopy.request(
            surface,
            bitmap,
            { copyResult ->
                result = copyResult
                latch.countDown()
            },
            Handler(Looper.getMainLooper()),
        )
        assertTrue("PixelCopy(Surface) timed out", latch.await(5, TimeUnit.SECONDS))
        return result
    }

    private fun copyWindow(window: Window, bitmap: Bitmap): Int {
        val latch = CountDownLatch(1)
        var result = PixelCopy.ERROR_UNKNOWN
        PixelCopy.request(
            window,
            bitmap,
            { copyResult ->
                result = copyResult
                latch.countDown()
            },
            Handler(Looper.getMainLooper()),
        )
        assertTrue("PixelCopy(Window) timed out", latch.await(5, TimeUnit.SECONDS))
        return result
    }
}
