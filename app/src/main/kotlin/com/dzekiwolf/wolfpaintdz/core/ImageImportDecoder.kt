package com.dzekiwolf.wolfpaintdz.core

import android.content.ContentResolver
import android.graphics.Bitmap
import android.graphics.BitmapFactory
import android.graphics.ColorSpace
import android.net.Uri
import java.io.IOException
import java.io.InputStream
import java.nio.ByteBuffer

/**
 * Decodes one local image to the exact straight-alpha RGBA8 contract consumed by Rust.
 *
 * The bounds pass runs before pixel decoding or transfer-buffer allocation. The decoder
 * then reads one bitmap row at a time into the direct output buffer, avoiding a second
 * full-size IntArray/ByteArray copy.
 */
class ImageImportDecoder {

    /**
     * Reads a SAF content URI. File URIs are also accepted for app-private files and tests;
     * no filesystem path or broad storage permission is required.
     */
    @Throws(ImageImportDecodeException::class)
    fun decode(contentResolver: ContentResolver, uri: Uri): DecodedImageSource {
        val scheme = uri.scheme
        if (!scheme.equals("content", ignoreCase = true) &&
            !scheme.equals("file", ignoreCase = true)
        ) {
            throw ImageImportDecodeException(
                ImageImportDecodeException.Reason.UnsupportedUri,
                "Image import requires a local content or file URI",
            )
        }

        return decodeFromStreams {
            contentResolver.openInputStream(uri)
                ?: throw IOException("The selected image provider returned no input stream")
        }
    }

    /**
     * Stream factory is internal so instrumentation can exercise the real Android decoder
     * without depending on a third-party document provider.
     */
    @Throws(ImageImportDecodeException::class)
    internal fun decodeFromStreams(openStream: () -> InputStream): DecodedImageSource {
        val bounds = BitmapFactory.Options().apply {
            inJustDecodeBounds = true
            inScaled = false
            inSampleSize = 1
        }

        withInputStream(openStream) {
            BitmapFactory.decodeStream(it, null, bounds)
        }

        if (bounds.outWidth <= 0 || bounds.outHeight <= 0) {
            throw ImageImportDecodeException(
                ImageImportDecodeException.Reason.InvalidImage,
                "The selected file is not a supported raster image",
            )
        }
        val mimeType = bounds.outMimeType
        if (mimeType == null || !mimeType.startsWith("image/", ignoreCase = true)) {
            throw ImageImportDecodeException(
                ImageImportDecodeException.Reason.UnsupportedFormat,
                "The selected file is not recognized as an image",
            )
        }

        // Check both the Rust canvas-side limit and the temporary RGBA source cap before
        // asking BitmapFactory to decode pixels or allocating a direct transfer buffer.
        val expectedByteCount = ImageImportSourceLimits.checkedRgbaByteCount(
            bounds.outWidth,
            bounds.outHeight,
        )

        val decodeOptions = BitmapFactory.Options().apply {
            inJustDecodeBounds = false
            inPreferredConfig = Bitmap.Config.ARGB_8888
            inPreferredColorSpace = ColorSpace.get(ColorSpace.Named.SRGB)
            inPremultiplied = false
            inScaled = false
            inSampleSize = 1
        }

        var bitmap: Bitmap? = null
        try {
            bitmap = withInputStream(openStream) {
                BitmapFactory.decodeStream(it, null, decodeOptions)
            } ?: throw ImageImportDecodeException(
                ImageImportDecodeException.Reason.DecodeFailed,
                "The image decoder returned no pixels",
            )

            if (bitmap.width != bounds.outWidth || bitmap.height != bounds.outHeight) {
                throw ImageImportDecodeException(
                    ImageImportDecodeException.Reason.InvalidImage,
                    "The image dimensions changed between validation and decoding",
                )
            }
            if (bitmap.config == Bitmap.Config.HARDWARE) {
                throw ImageImportDecodeException(
                    ImageImportDecodeException.Reason.DecodeFailed,
                    "The image decoder returned a hardware-only bitmap",
                )
            }

            val rgba = ByteBuffer.allocateDirect(expectedByteCount)
            val row = IntArray(bitmap.width)

            for (y in 0 until bitmap.height) {
                bitmap.getPixels(row, 0, bitmap.width, 0, y, bitmap.width, 1)
                for (argb in row) {
                    rgba.put((argb ushr 16).toByte())
                    rgba.put((argb ushr 8).toByte())
                    rgba.put(argb.toByte())
                    rgba.put((argb ushr 24).toByte())
                }
            }

            // The JNI layer consumes from byte zero; leave a predictable position/limit.
            rgba.flip()
            return DecodedImageSource(
                width = bitmap.width,
                height = bitmap.height,
                rgba = rgba,
            )
        } catch (error: ImageImportDecodeException) {
            throw error
        } catch (error: OutOfMemoryError) {
            throw ImageImportDecodeException(
                ImageImportDecodeException.Reason.AllocationFailed,
                "Not enough memory to decode this image",
                error,
            )
        } catch (error: Exception) {
            throw ImageImportDecodeException(
                ImageImportDecodeException.Reason.DecodeFailed,
                "The selected image could not be decoded",
                error,
            )
        } finally {
            bitmap?.recycle()
        }
    }

    private fun <T> withInputStream(
        openStream: () -> InputStream,
        action: (InputStream) -> T,
    ): T {
        try {
            return openStream().use(action)
        } catch (error: ImageImportDecodeException) {
            throw error
        } catch (error: OutOfMemoryError) {
            throw ImageImportDecodeException(
                ImageImportDecodeException.Reason.AllocationFailed,
                "Not enough memory to read the selected image",
                error,
            )
        } catch (error: Exception) {
            throw ImageImportDecodeException(
                ImageImportDecodeException.Reason.SourceReadFailed,
                "The selected image could not be read",
                error,
            )
        }
    }
}

/** Dimensions and direct-buffer payload ready for the straight-alpha Rust import contract. */
data class DecodedImageSource internal constructor(
    val width: Int,
    val height: Int,
    val rgba: ByteBuffer,
) {
    val byteCount: Int
        get() = rgba.remaining()
}

/**
 * Kotlin mirror of core_model::MAX_CANVAS_DIMENSION and core-render's 64 MiB import cap.
 * Keep these constants aligned with crates/core-model/src/document.rs and
 * crates/core-render/src/image_import.rs.
 */
internal object ImageImportSourceLimits {
    const val MAX_SOURCE_DIMENSION = 32_768
    const val MAX_SOURCE_BYTES = 64L * 1024L * 1024L

    fun checkedRgbaByteCount(width: Int, height: Int): Int {
        if (width <= 0 || height <= 0) {
            throw ImageImportDecodeException(
                ImageImportDecodeException.Reason.InvalidImage,
                "Image dimensions must be greater than zero",
            )
        }
        if (width > MAX_SOURCE_DIMENSION || height > MAX_SOURCE_DIMENSION) {
            throw ImageImportDecodeException(
                ImageImportDecodeException.Reason.DimensionLimitExceeded,
                "Image dimensions exceed the supported maximum side of $MAX_SOURCE_DIMENSION",
            )
        }

        val byteCount = try {
            Math.multiplyExact(Math.multiplyExact(width.toLong(), height.toLong()), 4L)
        } catch (error: ArithmeticException) {
            Long.MAX_VALUE
        }

        if (byteCount > MAX_SOURCE_BYTES) {
            throw ImageImportDecodeException(
                ImageImportDecodeException.Reason.SourceTooLarge,
                "Decoded RGBA image requires $byteCount bytes; import limit is $MAX_SOURCE_BYTES",
            )
        }

        // The byte cap is 64 MiB, so this cast is safe after the check above.
        return byteCount.toInt()
    }
}

class ImageImportDecodeException(
    val reason: Reason,
    message: String,
    cause: Throwable? = null,
) : IOException(message, cause) {
    enum class Reason {
        UnsupportedUri,
        SourceReadFailed,
        UnsupportedFormat,
        InvalidImage,
        DimensionLimitExceeded,
        SourceTooLarge,
        DecodeFailed,
        AllocationFailed,
    }
}
