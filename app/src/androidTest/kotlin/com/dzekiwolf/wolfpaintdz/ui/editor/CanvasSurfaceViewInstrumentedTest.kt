package com.dzekiwolf.wolfpaintdz.ui.editor

import android.graphics.Bitmap
import android.graphics.Color
import android.os.Handler
import android.os.Looper
import android.view.PixelCopy
import android.view.Surface
import android.view.View
import android.view.ViewGroup
import androidx.compose.ui.test.junit4.createAndroidComposeRule
import androidx.compose.ui.test.onAllNodesWithTag
import androidx.compose.ui.test.onNodeWithTag
import androidx.compose.ui.test.performClick
import androidx.test.platform.app.InstrumentationRegistry
import com.dzekiwolf.wolfpaintdz.MainActivity
import com.dzekiwolf.wolfpaintdz.WolfPaintApplication
import com.dzekiwolf.wolfpaintdz.core.DocumentHandle
import com.dzekiwolf.wolfpaintdz.core.DocumentMode
import com.dzekiwolf.wolfpaintdz.core.EngineState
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
 * PixelCopy checks the latest SurfaceView buffer. UiAutomation then captures the actual
 * display (including SurfaceFlinger-composited SurfaceViews) to prove those pixels are
 * visible to the user, rather than only correct inside a native or Java-side buffer.
 */
class CanvasSurfaceViewInstrumentedTest {
    @get:Rule
    val rule = createAndroidComposeRule<MainActivity>()

    @Test
    fun productionEditorShowsGrayWorkspaceAndWhiteRustCanvasOnTheActualDisplay() {
        val activity = rule.activity
        val application = activity.application as WolfPaintApplication
        val engine = (application.engineState as? EngineState.Ready)?.engine
            ?: error("Rust engine did not initialize for the instrumentation test")
        val previouslyOpen = engine.openDocuments().toSet()
        val newHandle = AtomicReference<DocumentHandle?>(null)
        val canvasReference = AtomicReference<CanvasSurfaceView?>(null)

        try {
            // Exercise the production Compose navigation; do not replace MainActivity's
            // already-installed Compose root with a test-only screen.
            rule.onNodeWithTag("welcome_gallery").performClick()
            rule.onNodeWithTag("engine_status").assertExists()
            rule.onNodeWithTag("new_document_fab").performClick()
            // NewDocumentDialog defaults to a blank 2048 × 2048 Raster document.
            rule.onNodeWithTag("dialog_create").performClick()

            rule.waitUntil(timeoutMillis = 10_000) {
                val handle = engine.openDocuments().firstOrNull { it !in previouslyOpen }
                if (handle != null) newHandle.set(handle)
                handle != null &&
                    rule.onAllNodesWithTag("document_card").fetchSemanticsNodes().isNotEmpty()
            }
            rule.onNodeWithTag("document_card").performClick()

            // Prove the production route switched to EditorScreen before touching
            // AndroidView internals. This separates navigation from Surface lookup.
            rule.waitUntil(timeoutMillis = 10_000) {
                val handle = engine.openDocuments().firstOrNull { it !in previouslyOpen }
                if (handle != null) newHandle.set(handle)
                handle != null &&
                    rule.onAllNodesWithTag("document_card").fetchSemanticsNodes().isNotEmpty()
            }
            rule.onNodeWithTag("document_card").performClick()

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

                rule.onAllNodesWithTag("editor_screen_root").fetchSemanticsNodes().isNotEmpty() &&
                    rule.onAllNodesWithTag("editor_canvas_host").fetchSemanticsNodes().isNotEmpty()
            }

            val instrumentation = InstrumentationRegistry.getInstrumentation()
            val viewTreeSnapshot = AtomicReference("")
            val surfaceFound = runCatching {
                rule.waitUntil(timeoutMillis = 10_000) {
                    instrumentation.runOnMainSync {
                        val root = activity.window.decorView
                        canvasReference.set(findCanvasSurfaceView(root))
                        viewTreeSnapshot.set(describeViewTree(root))
                    }
                    canvasReference.get() != null
                }
            }.isSuccess
            assertTrue(
                "Editor Compose route is visible, but CanvasSurfaceView is absent from the " +
                    "Activity View hierarchy. View tree:\n${viewTreeSnapshot.get()}",
                surfaceFound,
            )
            val view = requireNotNull(canvasReference.get())

            val surfaceReady = runCatching {
                rule.waitUntil(timeoutMillis = 10_000) {
                    val ready = AtomicReference(false)
                    instrumentation.runOnMainSync {
                        ready.set(
                            view.isAttachedToWindow &&
                                view.width > 0 &&
                                view.height > 0 &&
                                view.holder.surface.isValid,
                        )
                    }
                    ready.get()
                }
            }.isSuccess
            assertTrue(
                "CanvasSurfaceView was found but Surface never became ready: ${view.debugRenderState()}",
                surfaceReady,
            )

            val framePosted = runCatching {
                rule.waitUntil(timeoutMillis = 20_000) {
                    view.lastFramePresentedAtNanos > 0L
                }
            }.isSuccess
            assertTrue(
                "Surface was ready but no complete Rust frame was posted: ${view.debugRenderState()}",
                framePosted,
            )

            // First inspect the queued SurfaceView buffer independently of the window.
            val surfaceBitmap = Bitmap.createBitmap(
                view.width,
                view.height,
                Bitmap.Config.ARGB_8888,
            )
            try {
                val result = copySurface(view.holder.surface, surfaceBitmap)
                assertEquals("PixelCopy from SurfaceView failed", PixelCopy.SUCCESS, result)
                assertGrayWorkspace(surfaceBitmap, 0, 0, "SurfaceView buffer corner")
                assertWhitePage(
                    surfaceBitmap,
                    surfaceBitmap.width / 2,
                    surfaceBitmap.height / 2,
                    "SurfaceView buffer center",
                )
            } finally {
                surfaceBitmap.recycle()
            }

            // SurfaceView has its own Surface and bypasses PixelCopy(Window). Capture the
            // complete display via UiAutomation so the test includes SurfaceFlinger layers.
            val instrumentation = InstrumentationRegistry.getInstrumentation()
            // Reuse the instrumentation instance used for the synchronous View lookup.
            val screenBitmap = requireNotNull(instrumentation.uiAutomation.takeScreenshot()) {
                "UiAutomation.takeScreenshot returned no frame"
            }
            try {
                val location = IntArray(2)
                activity.runOnUiThread { view.getLocationOnScreen(location) }
                instrumentation.runOnMainSync { view.getLocationOnScreen(location) }
                val left = location[0]
                val top = location[1]
                val centerX = left + view.width / 2
                val centerY = top + view.height / 2

                assertTrue(
                    "SurfaceView bounds must be inside the captured display: " +
                        "view=${view.width}x${view.height} at ${location.contentToString()}, " +
                        "screen=${screenBitmap.width}x${screenBitmap.height}",
                    left >= 0 &&
                        top >= 0 &&
                        left + view.width <= screenBitmap.width &&
                        top + view.height <= screenBitmap.height,
                )
                assertGrayWorkspace(screenBitmap, left + 1, top + 1, "composed display corner")
                assertWhitePage(screenBitmap, centerX, centerY, "composed display center")
            } finally {
                screenBitmap.recycle()
            }
        } finally {
            canvasReference.get()?.let { view ->
                activity.runOnUiThread { view.destroy() }
            }
            newHandle.get()?.let { handle -> engine.closeDocument(handle) }
        }
    }

    private fun describeViewTree(root: View): String {
        val result = StringBuilder()
        var visited = 0

        fun visit(view: View, depth: Int) {
            if (visited++ >= 180) return
            result.append("  ".repeat(depth))
                .append(view.javaClass.simpleName)
                .append(" id=").append(view.id)
                .append(" tag=").append(view.tag)
                .append(" size=").append(view.width).append('x').append(view.height)
                .append(" attached=").append(view.isAttachedToWindow)
                .append('\n')
            if (view is ViewGroup) {
                for (index in 0 until view.childCount) visit(view.getChildAt(index), depth + 1)
            }
        }

        visit(root, 0)
        if (visited >= 180) result.append("… view tree truncated at 180 nodes")
        return result.toString()
    }

    private fun findCanvasSurfaceView(root: View): CanvasSurfaceView? {
        if (root is CanvasSurfaceView) return root
        if (root !is ViewGroup) return null
        for (index in 0 until root.childCount) {
            findCanvasSurfaceView(root.getChildAt(index))?.let { return it }
        }
        return null
    }

    /**
     * PixelCopy converts the Surface's dataspace into the destination Bitmap's color space.
     * Keep this readback check tolerant of the small color-management rounding seen on API 34
     * (for example #808080 -> #848284). The native Rust/JNI buffer tests remain exact.
     */
    private fun assertGrayWorkspace(bitmap: Bitmap, x: Int, y: Int, label: String) {
        val expected = Color.rgb(128, 128, 128)
        val actual = bitmap.getPixel(x, y)
        // PixelCopy may convert the Surface's colour buffer into the destination
        // Bitmap colour space. Allow the small per-channel rounding observed on the
        // API 34 emulator while still rejecting black, transparent or wrong-workspace
        // frames by a wide margin.
        val tolerance = 5
        val matches = Color.alpha(actual) == Color.alpha(expected) &&
            kotlin.math.abs(Color.red(actual) - Color.red(expected)) <= tolerance &&
            kotlin.math.abs(Color.green(actual) - Color.green(expected)) <= tolerance &&
            kotlin.math.abs(Color.blue(actual) - Color.blue(expected)) <= tolerance
        assertTrue(
            "$label expected opaque #808080 (±$tolerance/channel), " +
                "but was 0x" + actual.toString(16).padStart(8, '0'),
            matches,
        val actual = bitmap.getPixel(x, y)
        val red = Color.red(actual)
        val green = Color.green(actual)
        val blue = Color.blue(actual)
        val tolerance = 6
        assertTrue(
            "$label expected near #808080 (±$tolerance per channel, neutral gray), " +
                "actual=#${actual.toUInt().toString(16).padStart(8, '0')}",
            Color.alpha(actual) == 255 &&
                kotlin.math.abs(red - 128) <= tolerance &&
                kotlin.math.abs(green - 128) <= tolerance &&
                kotlin.math.abs(blue - 128) <= tolerance &&
                maxOf(red, green, blue) - minOf(red, green, blue) <= 4,
        )
    }

    private fun assertWhitePage(bitmap: Bitmap, x: Int, y: Int, label: String) {
        val actual = bitmap.getPixel(x, y)
        val tolerance = 6
        assertTrue(
            "$label expected near opaque white (±$tolerance per channel), " +
                "actual=#${actual.toUInt().toString(16).padStart(8, '0')}",
            Color.alpha(actual) == 255 &&
                Color.red(actual) >= 255 - tolerance &&
                Color.green(actual) >= 255 - tolerance &&
                Color.blue(actual) >= 255 - tolerance,
        )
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
}
