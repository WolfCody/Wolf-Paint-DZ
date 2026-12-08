package com.dzekiwolf.wolfpaintdz;

import android.content.Intent;
import android.database.Cursor;
import android.graphics.Bitmap;
import android.graphics.BitmapFactory;
import android.net.Uri;
import android.os.Bundle;
import android.provider.OpenableColumns;
import android.util.Log;

import java.io.File;
import java.io.FileInputStream;
import java.io.FileOutputStream;
import java.io.OutputStream;
import java.util.Locale;

import android.app.NativeActivity;

import java.io.InputStream;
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
    private static final long MAX_RPX_TRANSFER_BYTES = 640L * 1024L * 1024L;
    private static final long MAX_PNG_TRANSFER_BYTES = 272L * 1024L * 1024L;
    private static final int MAX_DIMENSION = 32768;

    private static final ExecutorService IMAGE_DECODER =
            Executors.newSingleThreadExecutor(runnable -> {
                Thread thread = new Thread(runnable, "wolf-paint-image-decoder");
                thread.setDaemon(true);
                return thread;
            });

    private static final ExecutorService FILE_TRANSFER =
            Executors.newSingleThreadExecutor(runnable -> {
                Thread thread = new Thread(runnable, "wolf-paint-saf-transfer");
                thread.setDaemon(true);
                return thread;
            });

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

    /** Opens a user-selected RPX archive through Android's Storage Access Framework. */
    public void launchProjectPicker() {
        runOnUiThread(() -> {
            try {
                Intent intent = new Intent(Intent.ACTION_OPEN_DOCUMENT);
                intent.addCategory(Intent.CATEGORY_OPENABLE);
                intent.setType("*/*");
                intent.putExtra(Intent.EXTRA_MIME_TYPES, new String[] {
                    "application/x-wolf-paint-rpx",
                    "application/octet-stream",
                    "application/zip"
                });
                intent.addFlags(Intent.FLAG_GRANT_READ_URI_PERMISSION);
                startActivityForResult(intent, REQUEST_OPEN_PROJECT);
            } catch (RuntimeException exception) {
                nativeOnFileOperationFailed("Could not launch the RPX project picker: "
                        + safeMessage(exception));
            }
        });
    }

    /** Saves the Rust-generated RPX staging file to a user-selected SAF destination. */
    public void launchProjectSavePicker() {
        runOnUiThread(() -> {
            try {
                Intent intent = new Intent(Intent.ACTION_CREATE_DOCUMENT);
                intent.addCategory(Intent.CATEGORY_OPENABLE);
                intent.setType("application/octet-stream");
                intent.putExtra(Intent.EXTRA_TITLE, "DZP-Project.rpx");
                intent.putExtra(Intent.EXTRA_MIME_TYPES, new String[] {
                    "application/x-wolf-paint-rpx",
                    "application/octet-stream"
                });
                intent.addFlags(Intent.FLAG_GRANT_WRITE_URI_PERMISSION);
                startActivityForResult(intent, REQUEST_SAVE_PROJECT);
            } catch (RuntimeException exception) {
                nativeOnFileOperationFailed("Could not launch the RPX save dialog: "
                        + safeMessage(exception));
            }
        });
    }

    /** Exports the Rust-generated flattened PNG to a user-selected SAF destination. */
    public void launchPngExportPicker() {
        runOnUiThread(() -> {
            try {
                Intent intent = new Intent(Intent.ACTION_CREATE_DOCUMENT);
                intent.addCategory(Intent.CATEGORY_OPENABLE);
                intent.setType("image/png");
                intent.putExtra(Intent.EXTRA_TITLE, "DZP-Export.png");
                intent.addFlags(Intent.FLAG_GRANT_WRITE_URI_PERMISSION);
                startActivityForResult(intent, REQUEST_EXPORT_PNG);
            } catch (RuntimeException exception) {
                nativeOnFileOperationFailed("Could not launch the PNG export dialog: "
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
            IMAGE_DECODER.execute(() -> decodeAndSend(selectedUri));
            return;
        }

        if (requestCode != REQUEST_OPEN_PROJECT
                && requestCode != REQUEST_SAVE_PROJECT
                && requestCode != REQUEST_EXPORT_PNG) {
            return;
        }
        if (resultCode != RESULT_OK || data == null || data.getData() == null) {
            nativeOnFileOperationCancelled();
            return;
        }

        final Uri selectedUri = data.getData();
        if (requestCode == REQUEST_OPEN_PROJECT) {
            FILE_TRANSFER.execute(() -> stageProjectFromUri(selectedUri));
        } else if (requestCode == REQUEST_SAVE_PROJECT) {
            FILE_TRANSFER.execute(() -> copyStagedFileToUri(
                    stagedProjectFile(), selectedUri, MAX_RPX_TRANSFER_BYTES, true));
        } else {
            FILE_TRANSFER.execute(() -> copyStagedFileToUri(
                    stagedPngFile(), selectedUri, MAX_PNG_TRANSFER_BYTES, false));
        }
    }

    private File transferDirectory() throws IOException {
        File directory = new File(getFilesDir(), "saf-transfer");
        if (!directory.isDirectory() && !directory.mkdirs()) {
            throw new IOException("Unable to create app-private SAF transfer directory");
        }
        return directory;
    }

    private File stagedProjectFile() throws IOException {
        return new File(transferDirectory(), "outgoing-project.rpx");
    }

    private File stagedPngFile() throws IOException {
        return new File(transferDirectory(), "outgoing-image.png");
    }

    private void stageProjectFromUri(Uri uri) {
        File temporary = null;
        try {
            String displayName = queryDisplayName(uri);
            if ("Imported image".equals(displayName)) {
                displayName = "Imported project.rpx";
            }
            if (!displayName.toLowerCase(Locale.ROOT).endsWith(".rpx")) {
                throw new IOException("Select a Wolf Paint .rpx project file");
            }

            File directory = transferDirectory();
            temporary = new File(directory, "incoming-project.rpx.tmp");
            File destination = new File(directory, "incoming-project.rpx");
            try (InputStream input = getContentResolver().openInputStream(uri);
                 FileOutputStream output = new FileOutputStream(temporary, false)) {
                if (input == null) {
                    throw new IOException("The selected RPX document could not be opened");
                }
                long copied = copyBounded(input, output, MAX_RPX_TRANSFER_BYTES);
                if (copied == 0L) {
                    throw new IOException("The selected RPX project is empty");
                }
                output.getFD().sync();
            }

            if (destination.exists() && !destination.delete()) {
                throw new IOException("Unable to replace the previous staged RPX file");
            }
            if (!temporary.renameTo(destination)) {
                throw new IOException("Unable to finalize the staged RPX project");
            }
            temporary = null;
            nativeOnProjectOpened(destination.getAbsolutePath(), displayName);
        } catch (Exception exception) {
            nativeOnFileOperationFailed("Unable to read RPX project: " + safeMessage(exception));
        } finally {
            if (temporary != null) {
                temporary.delete();
            }
        }
    }

    private void copyStagedFileToUri(
            File stagedFile, Uri destination, long maximumBytes, boolean project) {
        try {
            if (!stagedFile.isFile() || stagedFile.length() <= 0L
                    || stagedFile.length() > maximumBytes) {
                throw new IOException("The staged export file is missing or exceeds its size limit");
            }
            String displayName = queryDisplayName(destination);
            if ("Imported image".equals(displayName)) {
                displayName = project ? "DZP-Project.rpx" : "DZP-Export.png";
            }
            try (FileInputStream input = new FileInputStream(stagedFile);
                 OutputStream output = getContentResolver().openOutputStream(destination, "w")) {
                if (output == null) {
                    throw new IOException("The selected destination could not be opened for writing");
                }
                copyBounded(input, output, maximumBytes);
                output.flush();
            }
            stagedFile.delete();
            if (project) {
                nativeOnProjectSaved(displayName);
            } else {
                nativeOnPngExported(displayName);
            }
        } catch (Exception exception) {
            nativeOnFileOperationFailed("Unable to write the selected document: "
                    + safeMessage(exception));
        }
    }

    private static long copyBounded(InputStream input, OutputStream output, long maximumBytes)
            throws IOException {
        byte[] buffer = new byte[64 * 1024];
        long total = 0L;
        int count;
        while ((count = input.read(buffer)) != -1) {
            if (count == 0) {
                continue;
            }
            if (total > maximumBytes - count) {
                throw new IOException("Selected document exceeds the "
                        + maximumBytes + " byte transfer limit");
            }
            output.write(buffer, 0, count);
            total += count;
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
