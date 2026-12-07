package com.dzekiwolf.wolfpaintdz.ui.editor

import android.graphics.Bitmap
import android.graphics.Color
import android.os.Handler
import android.os.Looper
import android.view.PixelCopy
import android.view.Surface
import android.view.View
import android.view.ViewGroup
import android.view.Window
import androidx.compose.ui.test.junit4.createAndroidComposeRule
import androidx.compose.ui.test.onNodeWithTag
import androidx.compose.ui.test.performClick
import com.dzekiwolf.wolfpaintdz.MainActivity
import java.util.concurrent.CountDownLatch
import java.util.concurrent.TimeUnit
import java.util.concurrent.atomic.AtomicReference
import org.junit.Assert.assertEquals
import org.junit.Assert.assertTrue
import org.junit.Rule
import org.junit.Test

/**
 * Exercises the real production route: Welcome -> Gallery -> create Raster -> Editor.
 *
 * It verifies both the SurfaceView's latest presented buffer and the Activity window
 * that contains it. A raw JNI test cannot detect a correct native frame hidden by an
 * opaque parent/window layer, so PixelCopy checks the last Android presentation stage.
 */
class CanvasSurfaceViewInstrumentedTest {
    @get:Rule
    val rule = createAndroidComposeRule<MainActivity>()

    @Test
    fun productionEditorShowsGrayWorkspaceAndWhiteRustCanvasInSurfaceAndWindow() {
        val activity = rule.activity

        // Use the actual MainActivity navigation instead of replacing its Compose root.
        rule.onNodeWithTag("welcome_gallery").performClick()
        rule.onNodeWithTag("engine_status").assertExists()
        rule.onNodeWithTag("new_document_fab").performClick()
        // NewDocumentDialog defaults to a blank 2048 × 2048 Raster document.
        rule.onNodeWithTag("dialog_create").performClick()
        rule.waitUntil(timeoutMillis = 10_000) {
            rule.onNodeWithTag("document_card").fetchSemanticsNodeOrNull() != null
        }
        rule.onNodeWithTag("document_card").performClick()

        val canvasReference = AtomicReference<CanvasSurfaceView?>(null)
        rule.waitUntil(timeoutMillis = 15_000) {
            activity.runOnUiThread {
                canvasReference.set(findCanvasSurfaceView(activity.window.decorView))
            }
            val view = canvasReference.get()
            view != null &&
                view.width > 0 &&
                view.height > 0 &&
                view.holder.surface.isValid &&
                view.lastFramePresentedAtNanos > 0L
        }
        val view = requireNotNull(canvasReference.get())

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

        // The Window capture verifies that the SurfaceView result is visible after
        // Android composes it with Compose's parent layers and the Activity decor.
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
    }

    private fun findCanvasSurfaceView(root: View): CanvasSurfaceView? {
        if (root is CanvasSurfaceView) return root
        if (root !is ViewGroup) return null
        for (index in 0 until root.childCount) {
            findCanvasSurfaceView(root.getChildAt(index))?.let { return it }
        }
        return null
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
