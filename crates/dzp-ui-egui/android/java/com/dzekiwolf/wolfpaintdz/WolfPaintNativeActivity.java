package com.dzekiwolf.wolfpaintdz;

import android.content.Intent;
import android.database.Cursor;
import android.graphics.Bitmap;
import android.graphics.BitmapFactory;
import android.net.Uri;
import android.os.Bundle;
import android.provider.OpenableColumns;
import android.util.Log;

import android.app.NativeActivity;

import java.io.BufferedInputStream;
import java.io.BufferedOutputStream;
import java.io.File;
import java.io.FileInputStream;
import java.io.FileOutputStream;
import java.io.InputStream;
import java.io.OutputStream;
import java.io.IOException;
import java.nio.ByteBuffer;
import java.util.concurrent.ExecutorService;
import java.util.concurrent.Executors;

/**
 * NativeActivity subclass that provides the system Storage Access Framework picker
 * and a strictly bounded image decoder for the Pure Rust UI.
 *
 * This is intentionally isolated from the legacy app/ Kotlin and JNI fallback.
 */
public final class WolfPaintNativeActivity extends NativeActivity {
    private static final String TAG = "WolfPaintSAF";
    private static final int REQUEST_OPEN_IMAGE = 0xD2F;
    private static final int REQUEST_OPEN_PROJECT = 0xD30;
    private static final int REQUEST_SAVE_PROJECT = 0xD31;
    private static final int REQUEST_EXPORT_PNG = 0xD32;

    private static final int MAX_IMAGE_BYTES = 64 * 1024 * 1024;
    private static final int MAX_DIMENSION = 32768;
    private static final long MAX_RPX_FILE_BYTES = 640L * 1024L * 1024L;
    private static final long MAX_PNG_FILE_BYTES = 272L * 1024L * 1024L;
    private static final int COPY_BUFFER_BYTES = 64 * 1024;

    private static final ExecutorService IMAGE_DECODER =
            Executors.newSingleThreadExecutor(runnable -> {
                Thread thread = new Thread(runnable, "wolf-paint-image-decoder");
                thread.setDaemon(true);
                return thread;
            });

    private static final ExecutorService FILE_IO =
            Executors.newSingleThreadExecutor(runnable -> {
                Thread thread = new Thread(runnable, "wolf-paint-document-io");
                thread.setDaemon(true);
                return thread;
            });

    private String pendingProjectStagingDirectory;
    private String pendingSourcePath;
    private boolean pendingPngExport;

    private static native void nativeOnImagePicked(
            int width, int height, ByteBuffer rgba, String displayName);
    private static native void nativeOnImageFailed(String message);
    private static native void nativeOnImageCancelled();

    private static native void nativeOnProjectOpened(String localPath, String displayName);
    private static native void nativeOnProjectSaved(String displayName);
    private static native void nativeOnPngExported(String displayName);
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

    /** Starts a bounded RPX import into an app-private staging directory. */
    public void launchProjectPicker(String stagingDirectory) {
        runOnUiThread(() -> {
            pendingProjectStagingDirectory = stagingDirectory;
            try {
                Intent intent = new Intent(Intent.ACTION_OPEN_DOCUMENT);
                intent.addCategory(Intent.CATEGORY_OPENABLE);
                intent.setType("*/*");
                intent.putExtra(Intent.EXTRA_MIME_TYPES, new String[] {
                        "application/vnd.dzekiwolf.dzp-rpx",
                        "application/zip",
                        "application/octet-stream"
                });
                intent.addFlags(Intent.FLAG_GRANT_READ_URI_PERMISSION);
                startActivityForResult(intent, REQUEST_OPEN_PROJECT);
            } catch (RuntimeException exception) {
                clearPendingFileOperation();
                nativeOnFileOperationFailed(
                        "Could not launch the project picker: " + safeMessage(exception));
            }
        });
    }

    /** Exports an already-written RPX snapshot to a user-selected SAF destination. */
    public void launchProjectSavePicker(String sourcePath, String suggestedName) {
        launchCreateDocument(REQUEST_SAVE_PROJECT,
                "application/vnd.dzekiwolf.dzp-rpx", sourcePath, suggestedName, false);
    }

    /** Exports an already-written flattened PNG to a user-selected SAF destination. */
    public void launchPngExportPicker(String sourcePath, String suggestedName) {
        launchCreateDocument(REQUEST_EXPORT_PNG, "image/png",
                sourcePath, suggestedName, true);
    }

    private void launchCreateDocument(
            int requestCode, String mimeType, String sourcePath,
            String suggestedName, boolean pngExport) {
        runOnUiThread(() -> {
            pendingSourcePath = sourcePath;
            pendingPngExport = pngExport;
            try {
                Intent intent = new Intent(Intent.ACTION_CREATE_DOCUMENT);
                intent.addCategory(Intent.CATEGORY_OPENABLE);
                intent.setType(mimeType);
                intent.putExtra(Intent.EXTRA_TITLE, suggestedName);
                intent.addFlags(Intent.FLAG_GRANT_WRITE_URI_PERMISSION);
                startActivityForResult(intent, requestCode);
            } catch (RuntimeException exception) {
                clearPendingFileOperation();
                nativeOnFileOperationFailed(
                        "Could not launch the save dialog: " + safeMessage(exception));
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
            IMAGE_DECODER.execute(() -> decodeAndSend(selectedUri));
            return;
        }

        if (requestCode == REQUEST_OPEN_PROJECT) {
            if (resultCode != RESULT_OK || data == null || data.getData() == null) {
                clearPendingFileOperation();
                nativeOnFileOperationCancelled();
                return;
            }
            final Uri selectedUri = data.getData();
            final String stagingDirectory = pendingProjectStagingDirectory;
            clearPendingFileOperation();
            FILE_IO.execute(() -> copyProjectToStaging(selectedUri, stagingDirectory));
            return;
        }

        if (requestCode == REQUEST_SAVE_PROJECT || requestCode == REQUEST_EXPORT_PNG) {
            if (resultCode != RESULT_OK || data == null || data.getData() == null) {
                clearPendingFileOperation();
                nativeOnFileOperationCancelled();
                return;
            }
            final Uri destinationUri = data.getData();
            final String sourcePath = pendingSourcePath;
            final boolean pngExport = requestCode == REQUEST_EXPORT_PNG;
            clearPendingFileOperation();
            FILE_IO.execute(() ->
                    copyStagedFileToUri(sourcePath, destinationUri, pngExport));
        }
    }

    private void clearPendingFileOperation() {
        pendingProjectStagingDirectory = null;
        pendingSourcePath = null;
        pendingPngExport = false;
    }

    private void copyProjectToStaging(Uri sourceUri, String stagingDirectory) {
        File temporary = null;
        try {
            if (stagingDirectory == null || stagingDirectory.trim().isEmpty()) {
                throw new IOException("The app-private staging directory is unavailable");
            }
            File directory = new File(stagingDirectory);
            if (!directory.isDirectory() && !directory.mkdirs()) {
                throw new IOException("Unable to create the project staging directory");
            }
            temporary = File.createTempFile("open-project-", ".part", directory);
            String displayName = queryDisplayName(sourceUri);
            try (InputStream input = getContentResolver().openInputStream(sourceUri);
                 FileOutputStream fileOutput = new FileOutputStream(temporary);
                 BufferedInputStream bufferedInput = new BufferedInputStream(input);
                 BufferedOutputStream output = new BufferedOutputStream(fileOutput)) {
                if (input == null) {
                    throw new IOException("The selected project could not be opened");
                }
                copyBounded(bufferedInput, output, MAX_RPX_FILE_BYTES, "RPX project");
                output.flush();
                fileOutput.getFD().sync();
            }

            String prefix = "import-" + Long.toUnsignedString(System.nanoTime()) + "-";
            File completed = new File(directory, prefix + ".rpx");
            if (!temporary.renameTo(completed)) {
                throw new IOException("Unable to finalize the staged project file");
            }
            temporary = null;
            nativeOnProjectOpened(completed.getAbsolutePath(), displayName);
        } catch (Exception exception) {
            nativeOnFileOperationFailed(
                    "Project import failed: " + safeMessage(exception));
        } finally {
            if (temporary != null) {
                //noinspection ResultOfMethodCallIgnored
                temporary.delete();
            }
        }
    }

    private void copyStagedFileToUri(
            String sourcePath, Uri destinationUri, boolean pngExport) {
        boolean complete = false;
        try {
            if (sourcePath == null || sourcePath.trim().isEmpty()) {
                throw new IOException("The staged export file is unavailable");
            }
            File source = new File(sourcePath);
            long limit = pngExport ? MAX_PNG_FILE_BYTES : MAX_RPX_FILE_BYTES;
            if (!source.isFile() || source.length() <= 0L || source.length() > limit) {
                throw new IOException("The staged file is missing or exceeds its export limit");
            }

            try (InputStream input = new BufferedInputStream(new FileInputStream(source));
                 OutputStream rawOutput = getContentResolver().openOutputStream(
                         destinationUri, "wt")) {
                if (rawOutput == null) {
                    throw new IOException("Android could not open the selected destination");
                }
                try (BufferedOutputStream output = new BufferedOutputStream(rawOutput)) {
                    copyBounded(input, output, limit, pngExport ? "PNG export" : "RPX export");
                    output.flush();
                }
            }
            complete = true;
            String displayName = queryDisplayName(destinationUri);
            if (pngExport) {
                nativeOnPngExported(displayName);
            } else {
                nativeOnProjectSaved(displayName);
            }
        } catch (Exception exception) {
            if (!complete) {
                try {
                    getContentResolver().delete(destinationUri, null, null);
                } catch (RuntimeException ignored) {
                    // Some document providers do not allow deleting a partially written item.
                }
            }
            nativeOnFileOperationFailed(
                    "File export failed: " + safeMessage(exception));
        }
    }

    private static long copyBounded(
            InputStream input, OutputStream output, long limit, String description)
            throws IOException {
        byte[] buffer = new byte[COPY_BUFFER_BYTES];
        long total = 0L;
        int read;
        while ((read = input.read(buffer)) != -1) {
            total += read;
            if (total > limit) {
                throw new IOException(description + " exceeds the " + limit + " byte limit");
            }
            output.write(buffer, 0, read);
        }
        if (total == 0L) {
            throw new IOException(description + " is empty");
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

    private String queryDisplayName(Uri uri) {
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
            Log.w(TAG, "Unable to read selected image display name", exception);
        }
        return "Imported image";
    }

    private static String safeMessage(Throwable throwable) {
        String message = throwable.getMessage();
        return message == null || message.trim().isEmpty()
                ? throwable.getClass().getSimpleName()
                : message;
    }
}
