package com.dzekiwolf.wolfpaintdz.ui.editor

import android.graphics.Bitmap
import android.graphics.Color
import android.os.Handler
import android.os.SystemClock
import android.os.Looper
import android.view.KeyEvent
import android.view.PixelCopy
import android.view.Surface
import android.view.View
import android.view.ViewGroup
import androidx.compose.ui.test.junit4.createAndroidComposeRule
import androidx.compose.ui.test.onAllNodesWithTag
import androidx.compose.ui.test.onAllNodesWithText
import androidx.compose.ui.test.onNodeWithTag
import androidx.compose.ui.test.onNodeWithText
import androidx.compose.ui.test.performClick
import androidx.compose.ui.test.performTextReplacement
import androidx.test.platform.app.InstrumentationRegistry
import com.dzekiwolf.wolfpaintdz.MainActivity
import com.dzekiwolf.wolfpaintdz.WolfPaintApplication
import com.dzekiwolf.wolfpaintdz.core.DocumentHandle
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
 * PixelCopy checks the SurfaceView's own buffer. UiAutomation then captures the actual
 * display (including SurfaceFlinger-composited SurfaceViews) to prove the frame is
 * visible on screen, rather than only correct in Rust or in a Kotlin-side Bitmap.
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
        val instrumentation = InstrumentationRegistry.getInstrumentation()
        val documentName = "SurfaceView regression canvas"

        try {
            // Use one uniquely named document so an older gallery card cannot be clicked.
            rule.onNodeWithTag("welcome_gallery").performClick()
            rule.onNodeWithTag("engine_status").assertExists()
            rule.onNodeWithTag("new_document_fab").performClick()
            rule.onNodeWithTag("field_name").performTextReplacement(documentName)
            rule.onNodeWithTag("dialog_create").performClick()

            rule.waitUntil(timeoutMillis = 10_000) {
                val handle = engine.openDocuments().firstOrNull { it !in previouslyOpen }
                if (handle != null) newHandle.set(handle)
                handle != null &&
                    rule.onAllNodesWithText(documentName).fetchSemanticsNodes().isNotEmpty()
            }

            // The card merges its name and click action into one semantics node.
            rule.onNodeWithText(documentName).performClick()

            rule.waitUntil(timeoutMillis = 10_000) {
                rule.onAllNodesWithTag("editor_screen_root").fetchSemanticsNodes().isNotEmpty() &&
                    rule.onAllNodesWithTag("editor_canvas_host").fetchSemanticsNodes().isNotEmpty()
            }
            rule.onNodeWithTag("editor_tool_rail").assertExists()
            rule.onNodeWithTag("editor_tool_brush").assertExists()
            rule.onNodeWithTag("editor_tool_eraser").assertExists()

            // The built-in preset library changes only BrushState parameters and is
            // reachable from the production quick bar.
            rule.onNodeWithTag("editor_brush_library_open").performClick()
            rule.waitUntil(timeoutMillis = 5_000) {
                rule.onAllNodesWithTag("editor_brush_preset_library").fetchSemanticsNodes().isNotEmpty()
            }
            rule.onAllNodesWithTag("brush_preset_soft_edge").fetchSemanticsNodes().isNotEmpty().let {
                assertTrue("Soft-edge preset should be listed", it)
            }
            rule.onNodeWithTag("brush_preset_balanced").performClick()
            rule.waitUntil(timeoutMillis = 5_000) {
                rule.onAllNodesWithTag("editor_brush_preset_library").fetchSemanticsNodes().isEmpty()
            }
            // ModalBottomSheet removes its semantics before its dim scrim has fully faded.
            // Wait for the actual composed display to return to the undimmed workspace.
            rule.waitForIdle()

            // The image-import action is part of the existing tool picker (not an
            // overcrowded extra icon in the phone's bottom toolbar).
            rule.onNodeWithTag("editor_action_tools").performClick()
            rule.onNodeWithTag("editor_action_import_image").assertExists()
            instrumentation.sendKeyDownUpSync(KeyEvent.KEYCODE_BACK)
            rule.waitForIdle()

            // The new chrome opacity setting must be reachable from the real editor,
            // without detaching the full-size SurfaceView behind the controls.
            rule.onNodeWithTag("editor_action_settings").performClick()
            rule.onNodeWithTag("settings_chrome_opacity").assertExists()
            instrumentation.sendKeyDownUpSync(KeyEvent.KEYCODE_BACK)
            rule.waitForIdle()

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
            val renderState = view.debugRenderState()
            assertTrue(
                "Surface presentation backend was not selected: $renderState",
                renderState.contains("hardwareCanvasSupported=true") ||
                    renderState.contains("hardwareCanvasSupported=false"),
            )

            // First inspect the actual SurfaceView buffer independently of the window.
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

            // SurfaceView has its own Surface and bypasses PixelCopy(Window), so capture
            // the complete display to include the SurfaceFlinger-composited layer.
            val screenBitmap = awaitUnobscuredDisplaySnapshot(instrumentation, view)
            try {
                val location = IntArray(2)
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
            instrumentation.runOnMainSync { canvasReference.get()?.destroy() }
            newHandle.get()?.let { handle -> runCatching { engine.closeDocument(handle) } }
        }
    }

    @Test
    fun canvasChromeOpacityIsClampedAndPersistsAcrossEditorSettingsLoads() {
        val store = EditorSettingsStore(rule.activity)
        val original = store.load()
        try {
            store.save(original.copy(chromeOpacity = 0.63f))
            assertEquals(0.63f, store.load().chromeOpacity, 0.001f)

            // Corrupt or stale preferences must never make the controls unreadable.
            store.save(original.copy(chromeOpacity = 0.1f))
            assertEquals(0.55f, store.load().chromeOpacity, 0.001f)
        } finally {
            store.save(original)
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
    private fun awaitUnobscuredDisplaySnapshot(
        instrumentation: android.app.Instrumentation,
        view: CanvasSurfaceView,
    ): Bitmap {
        val location = IntArray(2)
        instrumentation.runOnMainSync { view.getLocationOnScreen(location) }
        val sampleX = location[0] + 1
        val sampleY = location[1] + 1
        val deadline = SystemClock.uptimeMillis() + 5_000L
        var lastSnapshot: Bitmap? = null

        while (SystemClock.uptimeMillis() <= deadline) {
            val snapshot = requireNotNull(instrumentation.uiAutomation.takeScreenshot()) {
                "UiAutomation.takeScreenshot returned no frame while waiting for the modal scrim"
            }
            val sampleIsInside = sampleX in 0 until snapshot.width &&
                sampleY in 0 until snapshot.height
            val workspaceIsVisible = sampleIsInside && isExpectedGrayWorkspace(
                snapshot.getPixel(sampleX, sampleY),
            )

            lastSnapshot?.recycle()
            if (workspaceIsVisible) return snapshot
            lastSnapshot = snapshot
            SystemClock.sleep(32L)
        }

        val lastPixel = lastSnapshot?.let { bitmap ->
            if (sampleX in 0 until bitmap.width && sampleY in 0 until bitmap.height) {
                bitmap.getPixel(sampleX, sampleY).toUInt().toString(16).padStart(8, '0')
            } else {
                "sample-out-of-bounds"
            }
        } ?: "no-frame"
        lastSnapshot?.recycle()
        throw AssertionError(
            "Composed display remained obscured or workspace colour was incorrect after " +
                "the brush preset sheet closed; last sampled pixel=#${lastPixel}",
        )
    }

    private fun isExpectedGrayWorkspace(actual: Int): Boolean {
        val red = Color.red(actual)
        val green = Color.green(actual)
        val blue = Color.blue(actual)
        val tolerance = 6
        return Color.alpha(actual) == 255 &&
            kotlin.math.abs(red - 128) <= tolerance &&
            kotlin.math.abs(green - 128) <= tolerance &&
            kotlin.math.abs(blue - 128) <= tolerance &&
            maxOf(red, green, blue) - minOf(red, green, blue) <= 4
    }

    private fun assertGrayWorkspace(bitmap: Bitmap, x: Int, y: Int, label: String) {
        val actual = bitmap.getPixel(x, y)
        val tolerance = 6
        assertTrue(
            "$label expected near #808080 (±$tolerance per channel, neutral gray), " +
                "actual=#${actual.toUInt().toString(16).padStart(8, '0')}",
            isExpectedGrayWorkspace(actual),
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
