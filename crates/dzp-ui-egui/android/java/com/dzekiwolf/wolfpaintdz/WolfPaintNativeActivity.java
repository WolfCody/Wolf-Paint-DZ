package com.dzekiwolf.wolfpaintdz;

import android.app.NativeActivity;
import android.content.Intent;
import android.database.Cursor;
import android.graphics.Bitmap;
import android.graphics.BitmapFactory;
import android.net.Uri;
import android.os.Build;
import android.os.ParcelFileDescriptor;
import android.os.Bundle;
import android.provider.OpenableColumns;
import android.util.Log;
import android.view.MotionEvent;
import android.view.View;
import android.view.WindowInsets;

import java.io.File;
import java.io.IOException;
import java.io.InputStream;
import java.nio.ByteBuffer;
import java.util.Locale;
import java.util.concurrent.ExecutorService;
import java.util.concurrent.Executors;

/**
 * NativeActivity adapter for the Pure Rust UI.
 *
 * This is a platform callback adapter for SAF result delivery, insets and raw MotionEvent data.
 * It detaches selected ParcelFileDescriptors and hands file transfer to Rust. Android
 * BitmapFactory image decoding remains here until its separate Rust migration. No INTERNET
 * permission is used.
 */
public final class WolfPaintNativeActivity extends NativeActivity {
    // NativeActivity loads android.app.lib_name for android_main, but that
    // dlopen alone does not register the library with this Java class loader
    // for Java -> JNI method resolution. Load it explicitly before onCreate
    // can deliver insets or pointer callbacks to the Rust exports.
    static {
        System.loadLibrary("main");
    }

    private static final String TAG = "WolfPaintSAF";
    private static final int REQUEST_OPEN_IMAGE = 0xD2F;
    private static final int REQUEST_OPEN_PROJECT = 0xD30;
    private static final int REQUEST_SAVE_PROJECT = 0xD31;
    private static final int REQUEST_EXPORT_PNG = 0xD32;
    private static final int REQUEST_EXPORT_JPEG = 0xD33;
    private static final int REQUEST_EXPORT_WEBP = 0xD34;
    private static final int MAX_IMAGE_BYTES = 64 * 1024 * 1024;
    // Application-only sentinel; Android MotionEvent has no TOOL_TYPE_PALM value.
    // Rust maps this negative value to PointerToolType::Palm.
    private static final int NATIVE_TOOL_TYPE_PALM = -1;
    private static final int MAX_DIMENSION = 32768;
    // Mirror the authoritative Rust transfer caps for preflight before opening a
    // destination descriptor; Rust repeats the check before writing any bytes.
    private static final long MAX_RPX_TRANSFER_BYTES = 640L * 1024L * 1024L;
    private static final long MAX_RASTER_TRANSFER_BYTES = 272L * 1024L * 1024L;
    private static final int EXPORT_FORMAT_RPX = 0;
    private static final int EXPORT_FORMAT_PNG = 1;
    private static final int EXPORT_FORMAT_JPEG = 2;
    private static final int EXPORT_FORMAT_WEBP = 3;
    private static final String STAGING_DIRECTORY = "saved-projects";
    private static final String STAGING_RPX_NAME = ".dzp-saf-export.rpx";
    private static final String STAGING_PNG_NAME = ".dzp-saf-export.png";
    private static final String STAGING_JPEG_NAME = ".dzp-saf-export.jpg";
    private static final String STAGING_WEBP_NAME = ".dzp-saf-export.webp";

    private static final ExecutorService BACKGROUND_IO =
            Executors.newSingleThreadExecutor(runnable -> {
                Thread thread = new Thread(runnable, "wolf-paint-file-io");
                thread.setDaemon(true);
                return thread;
            });

    @Override
    protected void onCreate(Bundle savedInstanceState) {
        super.onCreate(savedInstanceState);
        installSystemBarInsets();
    }

    /**
     * Android 15 enforces edge-to-edge for targetSdk 35+. NativeActivity's
     * surface must not place editor controls underneath status/navigation bars
     * or display cutouts. Apply the current safe insets to the content container
     * so Winit receives the actual usable surface dimensions.
     */
    @SuppressWarnings("deprecation")
    private void installSystemBarInsets() {
        final View content = findViewById(android.R.id.content);
        if (content == null) {
            Log.w(TAG, "NativeActivity content view is unavailable; using window-provided bounds");
            return;
        }

        final int baseLeft = content.getPaddingLeft();
        final int baseTop = content.getPaddingTop();
        final int baseRight = content.getPaddingRight();
        final int baseBottom = content.getPaddingBottom();

        content.setOnApplyWindowInsetsListener((view, insets) -> {
            int left;
            int top;
            int right;
            int bottom;

            if (Build.VERSION.SDK_INT >= 30) {
                android.graphics.Insets safeInsets = insets.getInsets(
                        WindowInsets.Type.systemBars()
                                | WindowInsets.Type.displayCutout()
                                | WindowInsets.Type.ime());
                left = safeInsets.left;
                top = safeInsets.top;
                right = safeInsets.right;
                bottom = safeInsets.bottom;
            } else {
                left = insets.getSystemWindowInsetLeft();
                top = insets.getSystemWindowInsetTop();
                right = insets.getSystemWindowInsetRight();
                bottom = insets.getSystemWindowInsetBottom();

                if (Build.VERSION.SDK_INT >= 28) {
                    android.view.DisplayCutout cutout = insets.getDisplayCutout();
                    if (cutout != null) {
                        left = Math.max(left, cutout.getSafeInsetLeft());
                        top = Math.max(top, cutout.getSafeInsetTop());
                        right = Math.max(right, cutout.getSafeInsetRight());
                        bottom = Math.max(bottom, cutout.getSafeInsetBottom());
                    }
                }
            }

            int paddingLeft = baseLeft + left;
            int paddingTop = baseTop + top;
            int paddingRight = baseRight + right;
            int paddingBottom = baseBottom + bottom;
            if (view.getPaddingLeft() != paddingLeft
                    || view.getPaddingTop() != paddingTop
                    || view.getPaddingRight() != paddingRight
                    || view.getPaddingBottom() != paddingBottom) {
                view.setPadding(paddingLeft, paddingTop, paddingRight, paddingBottom);
            }

            nativeOnWindowInsetsChanged();
            if (Build.VERSION.SDK_INT >= 30) {
                return WindowInsets.CONSUMED;
            }
            WindowInsets consumed = insets.consumeSystemWindowInsets();
            if (Build.VERSION.SDK_INT >= 28) {
                consumed = consumed.consumeDisplayCutout();
            }
            return consumed;
        });
        content.requestApplyInsets();
    }

    private static native void nativeOnImagePicked(
            int width, int height, ByteBuffer rgba, String displayName);
    private static native void nativeOnImageFailed(String message);
    private static native void nativeOnPointerSample(
            int action,
            int pointerId,
            int toolType,
            float x,
            float y,
            float pressure,
            float tilt,
            float orientation,
            int buttonState,
            long eventTimeNanos);
    private static native void nativeOnPointerFocusLost();
    private static native void nativeOnWindowInsetsChanged();
    private static native void nativeOnImageCancelled();
    private static native void nativeOnProjectDescriptor(
            int detachedFileDescriptor, String stagingPath, String displayName);
    private static native void nativeOnExportDescriptor(
            int detachedFileDescriptor, String sourcePath, int format, String displayName);
    private static native void nativeOnFileOperationFailed(String message);
    private static native void nativeOnFileOperationCancelled();

    /** Called from Rust on Android's Java main thread. */
    public void launchImagePicker() {
        runOnUiThread(() -> {
            try {
                Intent intent = new Intent(Intent.ACTION_OPEN_DOCUMENT);
                intent.addCategory(Intent.CATEGORY_OPENABLE);
                intent.setType("image/*");
                intent.addFlags(Intent.FLAG_GRANT_READ_URI_PERMISSION);
                startActivityForResult(intent, REQUEST_OPEN_IMAGE);
            } catch (RuntimeException exception) {
                nativeOnImageFailed("Could not launch the system image picker: "
                        + safeMessage(exception));
            }
        });
    }

    /** Opens an RPX archive from a user-selected Android document provider. */
    public void launchProjectPicker() {
        runOnUiThread(() -> {
            try {
                Intent intent = new Intent(Intent.ACTION_OPEN_DOCUMENT);
                intent.addCategory(Intent.CATEGORY_OPENABLE);
                intent.setType("*/*");
                intent.putExtra(Intent.EXTRA_MIME_TYPES, new String[] {
                        "application/octet-stream",
                        "application/zip",
                        "application/x-zip-compressed"
                });
                intent.addFlags(Intent.FLAG_GRANT_READ_URI_PERMISSION);
                startActivityForResult(intent, REQUEST_OPEN_PROJECT);
            } catch (RuntimeException exception) {
                nativeOnFileOperationFailed("Could not launch the RPX picker: "
                        + safeMessage(exception));
            }
        });
    }

    /** Exports the prepared app-private RPX snapshot through ACTION_CREATE_DOCUMENT. */
    public void launchProjectSavePicker() {
        launchCreateDocumentPicker(
                REQUEST_SAVE_PROJECT, "application/octet-stream", "DZP-Project.rpx");
    }

    /** Exports a flattened PNG through ACTION_CREATE_DOCUMENT. */
    public void launchPngExportPicker() {
        launchCreateDocumentPicker(REQUEST_EXPORT_PNG, "image/png", "DZP-Export.png");
    }

    /** Exports a flattened JPEG composited over white through ACTION_CREATE_DOCUMENT. */
    public void launchJpegExportPicker() {
        launchCreateDocumentPicker(REQUEST_EXPORT_JPEG, "image/jpeg", "DZP-Export.jpg");
    }

    /** Exports a flattened lossless WebP with alpha through ACTION_CREATE_DOCUMENT. */
    public void launchWebpExportPicker() {
        launchCreateDocumentPicker(REQUEST_EXPORT_WEBP, "image/webp", "DZP-Export.webp");
    }

    private void launchCreateDocumentPicker(int requestCode, String mimeType, String title) {
        runOnUiThread(() -> {
            try {
                Intent intent = new Intent(Intent.ACTION_CREATE_DOCUMENT);
                intent.addCategory(Intent.CATEGORY_OPENABLE);
                intent.setType(mimeType);
                intent.putExtra(Intent.EXTRA_TITLE, title);
                intent.addFlags(Intent.FLAG_GRANT_WRITE_URI_PERMISSION);
                intent.addFlags(Intent.FLAG_GRANT_READ_URI_PERMISSION);
                startActivityForResult(intent, requestCode);
            } catch (RuntimeException exception) {
                nativeOnFileOperationFailed("Could not launch the Android save dialog: "
                        + safeMessage(exception));
            }
        });
    }

    @Override
    @SuppressWarnings("deprecation")
    protected void onActivityResult(int requestCode, int resultCode, Intent data) {
        super.onActivityResult(requestCode, resultCode, data);
        if (requestCode == REQUEST_OPEN_IMAGE) {
            if (resultCode != RESULT_OK || data == null || data.getData() == null) {
                nativeOnImageCancelled();
                return;
            }
            final Uri selectedUri = data.getData();
            BACKGROUND_IO.execute(() -> decodeAndSend(selectedUri));
            return;
        }

        if (requestCode != REQUEST_OPEN_PROJECT
                && requestCode != REQUEST_SAVE_PROJECT
                && requestCode != REQUEST_EXPORT_PNG
                && requestCode != REQUEST_EXPORT_JPEG
                && requestCode != REQUEST_EXPORT_WEBP) {
            return;
        }
        if (resultCode != RESULT_OK || data == null || data.getData() == null) {
            nativeOnFileOperationCancelled();
            return;
        }

        final Uri selectedUri = data.getData();
        if (requestCode == REQUEST_OPEN_PROJECT) {
            BACKGROUND_IO.execute(() -> copyProjectToStaging(selectedUri));
        } else if (requestCode == REQUEST_SAVE_PROJECT) {
            BACKGROUND_IO.execute(() -> copyStagingToSaf(
                    selectedUri, STAGING_RPX_NAME, EXPORT_FORMAT_RPX));
        } else if (requestCode == REQUEST_EXPORT_PNG) {
            BACKGROUND_IO.execute(() -> copyStagingToSaf(
                    selectedUri, STAGING_PNG_NAME, EXPORT_FORMAT_PNG));
        } else if (requestCode == REQUEST_EXPORT_JPEG) {
            BACKGROUND_IO.execute(() -> copyStagingToSaf(
                    selectedUri, STAGING_JPEG_NAME, EXPORT_FORMAT_JPEG));
        } else {
            BACKGROUND_IO.execute(() -> copyStagingToSaf(
                    selectedUri, STAGING_WEBP_NAME, EXPORT_FORMAT_WEBP));
        }
    }

    private void copyProjectToStaging(Uri uri) {
        File staged = null;
        try {
            String displayName = queryDisplayName(uri, "Imported project.rpx");
            if (!displayName.toLowerCase(Locale.ROOT).endsWith(".rpx")) {
                throw new IOException("Choose an RPX project file (.rpx)");
            }

            staged = File.createTempFile("wolf-paint-project-", ".rpx", getCacheDir());
            String stagingPath = staged.getAbsolutePath();
            if (!staged.delete()) {
                throw new IOException("Could not prepare the project staging path");
            }

            try (ParcelFileDescriptor descriptor =
                    getContentResolver().openFileDescriptor(uri, "r")) {
                if (descriptor == null) {
                    throw new IOException("The selected project could not be opened");
                }
                int detachedFd = descriptor.detachFd();
                try {
                    nativeOnProjectDescriptor(detachedFd, stagingPath, displayName);
                } catch (UnsatisfiedLinkError error) {
                    closeDetachedDescriptor(detachedFd);
                    throw new IOException("Rust SAF transfer bridge is unavailable", error);
                }
            }
            staged = null;
        } catch (Exception exception) {
            if (staged != null) {
                //noinspection ResultOfMethodCallIgnored
                staged.delete();
            }
            nativeOnFileOperationFailed("RPX import failed: " + safeMessage(exception));
        }
    }

    private void copyStagingToSaf(Uri destination, String stagingName, int format) {
        File source = new File(new File(getFilesDir(), STAGING_DIRECTORY), stagingName);
        try {
            long maximumBytes = format == EXPORT_FORMAT_RPX
                    ? MAX_RPX_TRANSFER_BYTES : MAX_RASTER_TRANSFER_BYTES;
            long sourceLength = source.length();
            if (!source.isFile() || sourceLength <= 0L || sourceLength > maximumBytes) {
                throw new IOException("The prepared export file is missing, empty or exceeds the transfer limit");
            }

            String fallbackName;
            if (format == EXPORT_FORMAT_PNG) {
                fallbackName = "DZP-Export.png";
            } else if (format == EXPORT_FORMAT_JPEG) {
                fallbackName = "DZP-Export.jpg";
            } else if (format == EXPORT_FORMAT_WEBP) {
                fallbackName = "DZP-Export.webp";
            } else {
                fallbackName = "DZP-Project.rpx";
            }
            String displayName = queryDisplayName(destination, fallbackName);

            try (ParcelFileDescriptor descriptor =
                    getContentResolver().openFileDescriptor(destination, "w")) {
                if (descriptor == null) {
                    throw new IOException("The selected destination could not be opened for writing");
                }
                int detachedFd = descriptor.detachFd();
                try {
                    nativeOnExportDescriptor(
                            detachedFd, source.getAbsolutePath(), format, displayName);
                } catch (UnsatisfiedLinkError error) {
                    closeDetachedDescriptor(detachedFd);
                    throw new IOException("Rust SAF transfer bridge is unavailable", error);
                }
            }
        } catch (Exception exception) {
            nativeOnFileOperationFailed("Android file export failed: " + safeMessage(exception));
        }
    }

    private static void closeDetachedDescriptor(int descriptor) {
        if (descriptor < 0) {
            return;
        }
        try (ParcelFileDescriptor ignored = ParcelFileDescriptor.adoptFd(descriptor)) {
            // Closing the adopted descriptor releases ownership after a failed JNI hand-off.
        } catch (IOException exception) {
            Log.w(TAG, "Could not close an unclaimed SAF descriptor", exception);
        }
    }

    private void decodeAndSend(Uri uri) {
        Bitmap bitmap = null;
        try {
            BitmapFactory.Options bounds = new BitmapFactory.Options();
            bounds.inJustDecodeBounds = true;
            try (InputStream input = getContentResolver().openInputStream(uri)) {
                if (input == null) {
                    throw new IOException("The selected document could not be opened");
                }
                BitmapFactory.decodeStream(input, null, bounds);
            }

            int width = bounds.outWidth;
            int height = bounds.outHeight;
            if (width <= 0 || height <= 0) {
                throw new IOException("The selected file is not a supported raster image");
            }
            if (width > MAX_DIMENSION || height > MAX_DIMENSION) {
                throw new IOException("Image dimensions exceed " + MAX_DIMENSION + " pixels");
            }
            long byteCount = (long) width * (long) height * 4L;
            if (byteCount <= 0L || byteCount > MAX_IMAGE_BYTES) {
                throw new IOException("Image exceeds the 64 MiB decoded import limit");
            }

            BitmapFactory.Options decode = new BitmapFactory.Options();
            decode.inJustDecodeBounds = false;
            decode.inPreferredConfig = Bitmap.Config.ARGB_8888;
            decode.inScaled = false;
            decode.inSampleSize = 1;
            decode.inPremultiplied = false;
            try (InputStream input = getContentResolver().openInputStream(uri)) {
                if (input == null) {
                    throw new IOException("The selected document could not be reopened");
                }
                bitmap = BitmapFactory.decodeStream(input, null, decode);
            }
            if (bitmap == null) {
                throw new IOException("Android could not decode this image");
            }
            if (bitmap.getWidth() != width || bitmap.getHeight() != height
                    || bitmap.getConfig() != Bitmap.Config.ARGB_8888
                    || bitmap.getAllocationByteCount() > MAX_IMAGE_BYTES) {
                throw new IOException("Decoded image does not fit the bounded RGBA8 format");
            }

            int expectedBytes = (int) byteCount;
            ByteBuffer rgba = ByteBuffer.allocateDirect(expectedBytes);
            int[] row = new int[width];
            for (int y = 0; y < height; y++) {
                bitmap.getPixels(row, 0, width, 0, y, width, 1);
                for (int x = 0; x < width; x++) {
                    int argb = row[x];
                    rgba.put((byte) ((argb >>> 16) & 0xff));
                    rgba.put((byte) ((argb >>> 8) & 0xff));
                    rgba.put((byte) (argb & 0xff));
                    rgba.put((byte) ((argb >>> 24) & 0xff));
                }
            }
            rgba.position(0);
            String displayName = queryDisplayName(uri);
            bitmap.recycle();
            bitmap = null;

            // The Rust callback copies the direct buffer into a try-reserved Vec
            // before this method returns. The Java pixel buffer is then collectible.
            nativeOnImagePicked(width, height, rgba, displayName);
        } catch (OutOfMemoryError error) {
            nativeOnImageFailed("Not enough memory to decode this image safely");
        } catch (Exception error) {
            nativeOnImageFailed("Image import failed: " + safeMessage(error));
        } finally {
            if (bitmap != null && !bitmap.isRecycled()) {
                bitmap.recycle();
            }
        }
    }

    @Override
    public void onWindowFocusChanged(boolean hasFocus) {
        super.onWindowFocusChanged(hasFocus);
        if (!hasFocus) {
            nativeOnPointerFocusLost();
        }
    }

    /**
     * Mirror raw pointer data to Rust before forwarding the original MotionEvent.
     * The NativeActivity/winit input path remains authoritative for UI routing;
     * this side-channel only preserves Android-specific tool and stylus metadata.
     */
    @Override
    public boolean dispatchTouchEvent(MotionEvent event) {
        forwardPointerEvent(event);
        return super.dispatchTouchEvent(event);
    }

    /**
     * Hover and stylus-button events are generic motion events rather than touch
     * events on Android. Mirror pen/eraser events without consuming them.
     */
    @Override
    public boolean dispatchGenericMotionEvent(MotionEvent event) {
        if (containsStylusTool(event)) {
            forwardPointerEvent(event);
        }
        return super.dispatchGenericMotionEvent(event);
    }

    private static int normalizedToolType(MotionEvent event, int pointerIndex) {
        int toolType = event.getToolType(pointerIndex);
        // Android 10+ marks ambiguous contact gestures. Treat ambiguous finger
        // contacts as non-drawing palm input; two-finger navigation is routed
        // separately by egui before the finger drawing path.
        if (toolType == MotionEvent.TOOL_TYPE_FINGER
                && Build.VERSION.SDK_INT >= 29
                && event.getClassification() == MotionEvent.CLASSIFICATION_AMBIGUOUS_GESTURE) {
            return NATIVE_TOOL_TYPE_PALM;
        }
        return toolType;
    }

    private static boolean containsStylusTool(MotionEvent event) {
        for (int index = 0; index < event.getPointerCount(); index++) {
            int toolType = event.getToolType(index);
            if (toolType == MotionEvent.TOOL_TYPE_STYLUS
                    || toolType == MotionEvent.TOOL_TYPE_ERASER) {
                return true;
            }
        }
        return false;
    }

    private void forwardPointerEvent(MotionEvent event) {
        final int action = event.getActionMasked();
        final int pointerCount = event.getPointerCount();
        if (pointerCount <= 0) {
            return;
        }

        // Android may batch several hardware samples into one UI frame. Forward
        // every historical point in timestamp order before the current sample.
        if (action == MotionEvent.ACTION_MOVE || action == MotionEvent.ACTION_HOVER_MOVE) {
            final int historySize = event.getHistorySize();
            for (int history = 0; history < historySize; history++) {
                final long eventTimeNanos = event.getHistoricalEventTime(history) * 1000000L;
                for (int pointer = 0; pointer < pointerCount; pointer++) {
                    sendPointerSample(
                            MotionEvent.ACTION_MOVE,
                            event.getPointerId(pointer),
                            normalizedToolType(event, pointer),
                            event.getHistoricalX(pointer, history),
                            event.getHistoricalY(pointer, history),
                            event.getHistoricalPressure(pointer, history),
                            event.getHistoricalAxisValue(MotionEvent.AXIS_TILT, pointer, history),
                            event.getHistoricalAxisValue(MotionEvent.AXIS_ORIENTATION, pointer, history),
                            event.getButtonState(),
                            eventTimeNanos);
                }
            }
        }

        final int actionIndex = Math.min(event.getActionIndex(), pointerCount - 1);
        final long eventTimeNanos = event.getEventTime() * 1000000L;
        for (int pointer = 0; pointer < pointerCount; pointer++) {
            int pointerAction = action;
            if ((action == MotionEvent.ACTION_POINTER_DOWN
                    || action == MotionEvent.ACTION_POINTER_UP)
                    && pointer != actionIndex) {
                pointerAction = MotionEvent.ACTION_MOVE;
            }
            sendPointerSample(
                    pointerAction,
                    event.getPointerId(pointer),
                    normalizedToolType(event, pointer),
                    event.getX(pointer),
                    event.getY(pointer),
                    event.getPressure(pointer),
                    event.getAxisValue(MotionEvent.AXIS_TILT, pointer),
                    event.getAxisValue(MotionEvent.AXIS_ORIENTATION, pointer),
                    event.getButtonState(),
                    eventTimeNanos);
        }
    }

    private static void sendPointerSample(
            int action,
            int pointerId,
            int toolType,
            float x,
            float y,
            float pressure,
            float tilt,
            float orientation,
            int buttonState,
            long eventTimeNanos) {
        // Keep native samples in window-local physical pixels. egui positions
        // its safe-area viewport in this same coordinate space using the
        // NativeActivity content rect; do not subtract the insets here.
        nativeOnPointerSample(
                action, pointerId, toolType, x, y, pressure,
                tilt, orientation, buttonState, eventTimeNanos);
    }

    private String queryDisplayName(Uri uri) {
        return queryDisplayName(uri, "Imported image");
    }

    private String queryDisplayName(Uri uri, String fallback) {
        try (Cursor cursor = getContentResolver().query(
                uri, new String[] { OpenableColumns.DISPLAY_NAME },
                null, null, null)) {
            if (cursor != null && cursor.moveToFirst()) {
                int column = cursor.getColumnIndex(OpenableColumns.DISPLAY_NAME);
                if (column >= 0) {
                    String value = cursor.getString(column);
                    if (value != null && !value.trim().isEmpty()) {
                        return value;
                    }
                }
            }
        } catch (RuntimeException exception) {
            Log.w(TAG, "Unable to read selected document display name", exception);
        }
        return fallback;
    }

    private static String safeMessage(Throwable throwable) {
        String message = throwable.getMessage();
        return message == null || message.trim().isEmpty()
                ? throwable.getClass().getSimpleName()
                : message;
    }
}
