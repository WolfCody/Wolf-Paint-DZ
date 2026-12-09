package com.dzekiwolf.wolfpaintdz;

import android.app.NativeActivity;
import android.content.Intent;
import android.database.Cursor;
import android.net.Uri;
import android.os.Build;
import android.os.Bundle;
import android.os.ParcelFileDescriptor;
import android.provider.OpenableColumns;
import android.util.Log;
import android.view.MotionEvent;
import android.view.View;
import android.view.WindowInsets;

import java.io.IOException;
import java.util.Locale;
import java.util.concurrent.ExecutorService;
import java.util.concurrent.Executors;

/**
 * Minimal Android framework adapter for the Pure Rust UI.
 *
 * This class launches SAF intents and forwards Activity results, system insets and
 * raw MotionEvent metadata. It detaches selected ParcelFileDescriptors and transfers
 * ownership to Rust, where bounded project import and RPX/PNG/JPEG/WebP export run.
 * Bounded image staging, platform decoding and pixel conversion run from Rust through JNI.
 * No INTERNET permission is used.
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
    // Application-only sentinel; Android MotionEvent has no TOOL_TYPE_PALM value.
    // Rust maps this negative value to PointerToolType::Palm.
    private static final int NATIVE_TOOL_TYPE_PALM = -1;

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

    private static native void nativeOnImageDescriptor(
            int detachedFileDescriptor, String displayName);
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
    private static native void nativeOnProjectPicked(int detachedFileDescriptor, String displayName);
    private static native void nativeOnFileExportDestination(
            int requestCode, int detachedFileDescriptor, String displayName);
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
            BACKGROUND_IO.execute(() -> openImageDescriptor(selectedUri));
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
            BACKGROUND_IO.execute(() -> openProjectDescriptor(selectedUri));
        } else {
            BACKGROUND_IO.execute(() -> openExportDescriptor(selectedUri, requestCode));
        }
    }

    /**
     * Detaches the SAF descriptor and transfers ownership to Rust. Rust performs
     * bounded streaming to the app-private staging area on a worker thread.
     */
    private void openProjectDescriptor(Uri uri) {
        ParcelFileDescriptor descriptor = null;
        try {
            String displayName = queryDisplayName(uri, "Imported project.rpx");
            if (!displayName.toLowerCase(Locale.ROOT).endsWith(".rpx")) {
                throw new IOException("Choose an RPX project file (.rpx)");
            }
            descriptor = getContentResolver().openFileDescriptor(uri, "r");
            if (descriptor == null) {
                throw new IOException("The selected project could not be opened");
            }
            int detachedFd = descriptor.detachFd();
            nativeOnProjectPicked(detachedFd, displayName);
        } catch (Exception exception) {
            nativeOnFileOperationFailed("RPX import failed: " + safeMessage(exception));
        } finally {
            if (descriptor != null) {
                try {
                    descriptor.close();
                } catch (IOException ignored) {
                    // detachFd transfers descriptor ownership to Rust; close is then a no-op.
                }
            }
        }
    }

    /**
     * Opens the SAF destination for sequential writing and transfers its descriptor
     * to Rust. Export staging files and byte limits are handled by the Rust side.
     */
    private void openExportDescriptor(Uri uri, int requestCode) {
        ParcelFileDescriptor descriptor = null;
        try {
            descriptor = getContentResolver().openFileDescriptor(uri, "wt");
            if (descriptor == null) {
                throw new IOException("The selected destination could not be opened for writing");
            }
            String fallbackName = requestCode == REQUEST_SAVE_PROJECT
                    ? "DZP-Project.rpx"
                    : requestCode == REQUEST_EXPORT_PNG
                            ? "DZP-Export.png"
                            : requestCode == REQUEST_EXPORT_JPEG
                                    ? "DZP-Export.jpg"
                                    : "DZP-Export.webp";
            String displayName = queryDisplayName(uri, fallbackName);
            int detachedFd = descriptor.detachFd();
            nativeOnFileExportDestination(requestCode, detachedFd, displayName);
        } catch (Exception exception) {
            nativeOnFileOperationFailed("Android file export failed: " + safeMessage(exception));
        } finally {
            if (descriptor != null) {
                try {
                    descriptor.close();
                } catch (IOException ignored) {
                    // detachFd transfers descriptor ownership to Rust; close is then a no-op.
                }
            }
        }
    }

    /**
     * Transfers the SAF image descriptor to Rust. Rust stages the bounded source,
     * validates decoded dimensions and performs platform codec and pixel conversion.
     */
    private void openImageDescriptor(Uri uri) {
        ParcelFileDescriptor descriptor = null;
        try {
            String displayName = queryDisplayName(uri);
            descriptor = getContentResolver().openFileDescriptor(uri, "r");
            if (descriptor == null) {
                throw new IOException("The selected image could not be opened");
            }
            int detachedFd = descriptor.detachFd();
            nativeOnImageDescriptor(detachedFd, displayName);
        } catch (OutOfMemoryError error) {
            nativeOnImageFailed("Not enough memory to transfer this image safely");
        } catch (Exception error) {
            nativeOnImageFailed("Image import failed: " + safeMessage(error));
        } finally {
            if (descriptor != null) {
                try {
                    descriptor.close();
                } catch (IOException ignored) {
                    // detachFd transfers descriptor ownership to Rust; close is then a no-op.
                }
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
