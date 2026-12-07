package com.dzekiwolf.wolfpaintdz.core

import android.graphics.Bitmap
import android.graphics.Color
import android.net.Uri
import androidx.test.platform.app.InstrumentationRegistry
import java.io.ByteArrayOutputStream
import java.io.File
import org.junit.Assert.assertEquals
import org.junit.Assert.assertTrue
import org.junit.Assert.assertThrows
import org.junit.Test

class ImageImportDecoderInstrumentedTest {

    private val context
        get() = InstrumentationRegistry.getInstrumentation().targetContext

    @Test
    fun pngDecodesToDirectTopDownStraightAlphaRgba() {
        val bitmap = Bitmap.createBitmap(3, 1, Bitmap.Config.ARGB_8888)
        val encoded = ByteArrayOutputStream()
        try {
            bitmap.setPixels(
                intArrayOf(
                    Color.argb(128, 128, 100, 50),
                    Color.argb(255, 10, 20, 30),
                    Color.argb(0, 0, 255, 0),
                ),
                0,
                3,
                0,
                0,
                3,
                1,
            )
            assertTrue(bitmap.compress(Bitmap.CompressFormat.PNG, 100, encoded))
        } finally {
            bitmap.recycle()
        }

        val file = File.createTempFile("dzp-import-", ".png", context.cacheDir)
        try {
            file.writeBytes(encoded.toByteArray())
            val decoded = ImageImportDecoder().decode(
                context.contentResolver,
                Uri.fromFile(file),
            )

            assertEquals(3, decoded.width)
            assertEquals(1, decoded.height)
            assertEquals(12, decoded.byteCount)
            assertTrue(decoded.rgba.isDirect)
            assertEquals(0, decoded.rgba.position())
            assertEquals(12, decoded.rgba.limit())

            // The first source pixel is deliberately half-transparent. These source channels are exactly representable through Android's premultiplied
            // ARGB_8888 storage. That keeps this assertion focused on decoder output,
            // not on quantization that occurs while the test PNG is being created.
            assertEquals(128, decoded.rgba.get(0).toInt() and 0xFF)
            assertEquals(100, decoded.rgba.get(1).toInt() and 0xFF)
            assertEquals(50, decoded.rgba.get(2).toInt() and 0xFF)
            assertEquals(128, decoded.rgba.get(3).toInt() and 0xFF)

            assertEquals(10, decoded.rgba.get(4).toInt() and 0xFF)
            assertEquals(20, decoded.rgba.get(5).toInt() and 0xFF)
            assertEquals(30, decoded.rgba.get(6).toInt() and 0xFF)
            assertEquals(255, decoded.rgba.get(7).toInt() and 0xFF)
            assertEquals(0, decoded.rgba.get(11).toInt() and 0xFF)
        } finally {
            file.delete()
        }
    }

    @Test
    fun exactly64MiBSourceIsAllowedButOnePixelMoreIsRejected() {
        assertEquals(
            ImageImportSourceLimits.MAX_SOURCE_BYTES.toInt(),
            ImageImportSourceLimits.checkedRgbaByteCount(4096, 4096),
        )

        val error = assertThrows(ImageImportDecodeException::class.java) {
            ImageImportSourceLimits.checkedRgbaByteCount(4097, 4096)
        }
        assertEquals(ImageImportDecodeException.Reason.SourceTooLarge, error.reason)
    }

    @Test
    fun sourceSideLimitMatchesRustCanvasDimensionLimit() {
        assertEquals(
            ImageImportSourceLimits.MAX_SOURCE_BYTES.toInt(),
            ImageImportSourceLimits.checkedRgbaByteCount(4096, 4096),
        )

        val error = assertThrows(ImageImportDecodeException::class.java) {
            ImageImportSourceLimits.checkedRgbaByteCount(
                ImageImportSourceLimits.MAX_SOURCE_DIMENSION + 1,
                1,
            )
        }
        assertEquals(ImageImportDecodeException.Reason.DimensionLimitExceeded, error.reason)
    }

    @Test
    fun nonImageFileIsRejectedBeforePixelAllocation() {
        val file = File.createTempFile("dzp-import-invalid-", ".txt", context.cacheDir)
        try {
            file.writeText("This is not an image.")
            val error = assertThrows(ImageImportDecodeException::class.java) {
                ImageImportDecoder().decode(context.contentResolver, Uri.fromFile(file))
            }
            assertEquals(ImageImportDecodeException.Reason.InvalidImage, error.reason)
        } finally {
            file.delete()
        }
    }

    @Test
    fun networkAndUnknownSchemesAreRejectedBeforeOpening() {
        val error = assertThrows(ImageImportDecodeException::class.java) {
            ImageImportDecoder().decode(
                context.contentResolver,
                Uri.parse("https://example.invalid/image.png"),
            )
        }
        assertEquals(ImageImportDecodeException.Reason.UnsupportedUri, error.reason)
    }
}
