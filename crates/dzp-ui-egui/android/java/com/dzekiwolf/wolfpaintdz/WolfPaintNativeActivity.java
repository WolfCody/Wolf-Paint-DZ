package com.dzekiwolf.wolfpaintdz;

import android.app.NativeActivity;
import android.content.Intent;
import android.database.Cursor;
import android.graphics.Bitmap;
import android.graphics.BitmapFactory;
import android.net.Uri;
import android.os.Build;
import android.os.Bundle;
import android.provider.OpenableColumns;
import android.util.Log;
import android.view.MotionEvent;
import android.view.View;
import android.view.WindowInsets;

import java.io.File;
import java.io.FileInputStream;
import java.io.FileOutputStream;
import java.io.IOException;
import java.io.InputStream;
import java.io.OutputStream;
import java.nio.ByteBuffer;
import java.util.Locale;
import java.util.concurrent.ExecutorService;
import java.util.concurrent.Executors;

/**
 * NativeActivity adapter for the Pure Rust UI.
 *
 * The Android system owns SAF access and image decoding; Rust owns project parsing,
 * PNG generation, editor state and all file-format validation. Every transfer is
 * streamed through a bounded buffer and no INTERNET permission is used.
 */
public final class WolfPaintNativeActivity extends NativeActivity {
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
    private static final long MAX_RPX_TRANSFER_BYTES = 640L * 1024L * 1024L;
    private static final long MAX_PNG_TRANSFER_BYTES = 272L * 1024L * 1024L;
    private static final long MAX_JPEG_TRANSFER_BYTES = 272L * 1024L * 1024L;
    private static final long MAX_WEBP_TRANSFER_BYTES = 272L * 1024L * 1024L;
    private static final int COPY_BUFFER_BYTES = 64 * 1024;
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

    private static final ExecutorService FILE_EXCHANGE =
            Executors.newSingleThreadExecutor(runnable -> {
                Thread thread = new Thread(runnable, "wolf-paint-saf-files");
                thread.setDaemon(true);
                return thread;
            });

    // Accessed only on the Android UI thread.
    private String pendingProjectExportPath;
    private String pendingPngExportPath;
    // Decor/content insets are applied to the NativeActivity content container.
    // MotionEvents are mirrored before View dispatch, so mirror coordinates are
    // translated by the same left/top offsets to match the resized native surface.
    private int contentInsetLeftPx;
    private int contentInsetTopPx;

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
            contentInsetLeftPx = paddingLeft;
            contentInsetTopPx = paddingTop;
            int paddingRight = baseRight + right;
            int paddingBottom = baseBottom + bottom;
            if (view.getPaddingLeft() != paddingLeft
                    || view.getPaddingTop() != paddingTop
                    || view.getPaddingRight() != paddingRight
                    || view.getPaddingBottom() != paddingBottom) {
                view.setPadding(paddingLeft, paddingTop, paddingRight, paddingBottom);
            }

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
    private static native void nativeOnImageCancelled();
    private static native void nativeOnProjectOpened(String localPath, String displayName);
    private static native void nativeOnProjectSaved(String displayName);
    private static native void nativeOnPngExported(String displayName);
    private static native void nativeOnJpegExported(String displayName);
    private static native void nativeOnWebpExported(String displayName);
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
                    selectedUri, STAGING_RPX_NAME, MAX_RPX_TRANSFER_BYTES, "rpx"));
        } else if (requestCode == REQUEST_EXPORT_PNG) {
            BACKGROUND_IO.execute(() -> copyStagingToSaf(
                    selectedUri, STAGING_PNG_NAME, MAX_PNG_TRANSFER_BYTES, "png"));
        } else if (requestCode == REQUEST_EXPORT_JPEG) {
            BACKGROUND_IO.execute(() -> copyStagingToSaf(
                    selectedUri, STAGING_JPEG_NAME, MAX_JPEG_TRANSFER_BYTES, "jpeg"));
        } else {
            BACKGROUND_IO.execute(() -> copyStagingToSaf(
                    selectedUri, STAGING_WEBP_NAME, MAX_WEBP_TRANSFER_BYTES, "webp"));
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
            try (InputStream input = getContentResolver().openInputStream(uri);
                 FileOutputStream output = new FileOutputStream(staged, false)) {
                if (input == null) {
                    throw new IOException("The selected project could not be opened");
                }
                copyBounded(input, output, MAX_RPX_TRANSFER_BYTES);
                output.flush();
                output.getFD().sync();
            }

            // Rust takes ownership of this cache path and removes it after RPX validation.
            nativeOnProjectOpened(staged.getAbsolutePath(), displayName);
            staged = null;
        } catch (Exception exception) {
            if (staged != null) {
                //noinspection ResultOfMethodCallIgnored
                staged.delete();
            }
            nativeOnFileOperationFailed("RPX import failed: " + safeMessage(exception));
        } catch (OutOfMemoryError error) {
            if (staged != null) {
                //noinspection ResultOfMethodCallIgnored
                staged.delete();
            }
            nativeOnFileOperationFailed("Not enough memory to stage this RPX project");
        }
    }

    private void copyStagingToSaf(
            Uri destination, String stagingName, long maximumBytes, String format) {
        File source = new File(new File(getFilesDir(), STAGING_DIRECTORY), stagingName);
        try {
            if (!source.isFile()) {
                throw new IOException("The prepared export file is missing");
            }
            long fileLength = source.length();
            if (fileLength <= 0L || fileLength > maximumBytes) {
                throw new IOException("The export file is empty or exceeds the transfer limit");
            }

            try (InputStream input = new FileInputStream(source);
                 OutputStream output = getContentResolver().openOutputStream(destination, "w")) {
                if (output == null) {
                    throw new IOException("The selected destination could not be opened for writing");
                }
                copyBounded(input, output, maximumBytes);
                output.flush();
            }

            String fallbackName;
            if ("png".equals(format)) {
                fallbackName = "DZP-Export.png";
            } else if ("jpeg".equals(format)) {
                fallbackName = "DZP-Export.jpg";
            } else if ("webp".equals(format)) {
                fallbackName = "DZP-Export.webp";
            } else {
                fallbackName = "DZP-Project.rpx";
            }
            String displayName = queryDisplayName(destination, fallbackName);
            //noinspection ResultOfMethodCallIgnored
            source.delete();
            if ("png".equals(format)) {
                nativeOnPngExported(displayName);
            } else if ("jpeg".equals(format)) {
                nativeOnJpegExported(displayName);
            } else if ("webp".equals(format)) {
                nativeOnWebpExported(displayName);
            } else {
                nativeOnProjectSaved(displayName);
            }
        } catch (Exception exception) {
            nativeOnFileOperationFailed("Android file export failed: " + safeMessage(exception));
        }
    }

    private static long copyBounded(
            InputStream input, OutputStream output, long maximumBytes) throws IOException {
        byte[] buffer = new byte[COPY_BUFFER_BYTES];
        long total = 0L;
        int count;
        while ((count = input.read(buffer)) != -1) {
            total += count;
            if (total > maximumBytes) {
                throw new IOException("File exceeds the transfer size limit");
            }
            output.write(buffer, 0, count);
        }
        if (total == 0L) {
            throw new IOException("The selected file is empty");
        }
        return total;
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

    private void sendPointerSample(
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
        // Activity.dispatchTouchEvent sees coordinates in the window frame,
        // before the content container applies its safe-area padding. Translate
        // them to the same local physical-pixel space used by the native surface.
        nativeOnPointerSample(
                action, pointerId, toolType,
                x - contentInsetLeftPx, y - contentInsetTopPx, pressure,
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
