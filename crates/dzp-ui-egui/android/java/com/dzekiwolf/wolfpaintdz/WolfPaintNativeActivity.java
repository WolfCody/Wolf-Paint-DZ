package com.dzekiwolf.wolfpaintdz;

import android.app.NativeActivity;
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
import java.io.InputStream;
import java.io.IOException;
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

    private static final int MAX_IMAGE_BYTES = 64 * 1024 * 1024;
    private static final int MAX_DIMENSION = 32768;
    private static final long MAX_RPX_BYTES = 640L * 1024L * 1024L;
    private static final long MAX_PNG_BYTES = 256L * 1024L * 1024L;
    private static final int COPY_BUFFER_BYTES = 64 * 1024;

    private static final ExecutorService IMAGE_DECODER =
            Executors.newSingleThreadExecutor(runnable -> {
                Thread thread = new Thread(runnable, "wolf-paint-image-decoder");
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

    /** Opens an .rpx file via SAF, then streams it into a bounded private cache file. */
    public void launchProjectPicker() {
        runOnUiThread(() -> {
            try {
                Intent intent = new Intent(Intent.ACTION_OPEN_DOCUMENT);
                intent.addCategory(Intent.CATEGORY_OPENABLE);
                intent.setType("*/*");
                intent.putExtra(Intent.EXTRA_MIME_TYPES,
                        new String[] { "application/octet-stream", "application/x-wolf-rpx" });
                intent.addFlags(Intent.FLAG_GRANT_READ_URI_PERMISSION);
                startActivityForResult(intent, REQUEST_OPEN_PROJECT);
            } catch (RuntimeException exception) {
                nativeOnFileOperationFailed("Could not launch the project picker: "
                        + safeMessage(exception));
            }
        });
    }

    /** Exports a staged, already-validated RPX file to a user-selected SAF destination. */
    public void launchProjectSavePicker(String stagedPath, String suggestedName) {
        runOnUiThread(() -> {
            try {
                if (pendingProjectExportPath != null || pendingPngExportPath != null) {
                    throw new IOException("Another file export is already in progress");
                }
                requireStagingFile(stagedPath, ".rpx", MAX_RPX_BYTES);
                pendingProjectExportPath = stagedPath;
                Intent intent = new Intent(Intent.ACTION_CREATE_DOCUMENT);
                intent.addCategory(Intent.CATEGORY_OPENABLE);
                intent.setType("application/octet-stream");
                intent.putExtra(Intent.EXTRA_TITLE, ensureExtension(suggestedName, ".rpx"));
                intent.addFlags(Intent.FLAG_GRANT_WRITE_URI_PERMISSION
                        | Intent.FLAG_GRANT_READ_URI_PERMISSION);
                startActivityForResult(intent, REQUEST_SAVE_PROJECT);
            } catch (Exception exception) {
                if (stagedPath != null && stagedPath.equals(pendingProjectExportPath)) {
                    pendingProjectExportPath = null;
                }
                deleteQuietly(stagedPath);
                nativeOnFileOperationFailed("Could not launch RPX export: "
                        + safeMessage(exception));
            }
        });
    }

    /** Exports a staged PNG to a user-selected SAF destination. */
    public void launchPngExportPicker(String stagedPath, String suggestedName) {
        runOnUiThread(() -> {
            try {
                if (pendingProjectExportPath != null || pendingPngExportPath != null) {
                    throw new IOException("Another file export is already in progress");
                }
                requireStagingFile(stagedPath, ".png", MAX_PNG_BYTES);
                pendingPngExportPath = stagedPath;
                Intent intent = new Intent(Intent.ACTION_CREATE_DOCUMENT);
                intent.addCategory(Intent.CATEGORY_OPENABLE);
                intent.setType("image/png");
                intent.putExtra(Intent.EXTRA_TITLE, ensureExtension(suggestedName, ".png"));
                intent.addFlags(Intent.FLAG_GRANT_WRITE_URI_PERMISSION
                        | Intent.FLAG_GRANT_READ_URI_PERMISSION);
                startActivityForResult(intent, REQUEST_EXPORT_PNG);
            } catch (Exception exception) {
                if (stagedPath != null && stagedPath.equals(pendingPngExportPath)) {
                    pendingPngExportPath = null;
                }
                deleteQuietly(stagedPath);
                nativeOnFileOperationFailed("Could not launch PNG export: "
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

        if (requestCode == REQUEST_OPEN_PROJECT) {
            if (resultCode != RESULT_OK || data == null || data.getData() == null) {
                nativeOnFileOperationCancelled();
                return;
            }
            final Uri selectedUri = data.getData();
            FILE_EXCHANGE.execute(() -> stageProjectAndNotify(selectedUri));
            return;
        }

        if (requestCode == REQUEST_SAVE_PROJECT) {
            final String stagedPath = pendingProjectExportPath;
            pendingProjectExportPath = null;
            if (resultCode != RESULT_OK || data == null || data.getData() == null) {
                deleteQuietly(stagedPath);
                nativeOnFileOperationCancelled();
                return;
            }
            final Uri destination = data.getData();
            FILE_EXCHANGE.execute(() -> copyStagedFileAndNotify(
                    stagedPath, destination, MAX_RPX_BYTES, true));
            return;
        }

        if (requestCode == REQUEST_EXPORT_PNG) {
            final String stagedPath = pendingPngExportPath;
            pendingPngExportPath = null;
            if (resultCode != RESULT_OK || data == null || data.getData() == null) {
                deleteQuietly(stagedPath);
                nativeOnFileOperationCancelled();
                return;
            }
            final Uri destination = data.getData();
            FILE_EXCHANGE.execute(() -> copyStagedFileAndNotify(
                    stagedPath, destination, MAX_PNG_BYTES, false));
        }
    }

    private void stageProjectAndNotify(Uri uri) {
        File staged = null;
        try {
            String displayName = queryDisplayName(uri);
            staged = File.createTempFile("wolf-project-import-", ".rpx", getCacheDir());
            try (InputStream input = getContentResolver().openInputStream(uri);
                 OutputStream output = new FileOutputStream(staged, false)) {
                if (input == null) {
                    throw new IOException("The selected project could not be opened");
                }
                copyBounded(input, output, MAX_RPX_BYTES);
                output.flush();
            }
            if (!hasZipSignature(staged)) {
                throw new IOException("The selected file is not a valid RPX/ZIP archive");
            }
            nativeOnProjectOpened(staged.getAbsolutePath(), displayName);
            staged = null; // Rust owns cleanup after the synchronous validation call.
        } catch (OutOfMemoryError error) {
            nativeOnFileOperationFailed("Not enough memory to stage this project");
        } catch (Exception error) {
            nativeOnFileOperationFailed("Project import failed: " + safeMessage(error));
        } finally {
            if (staged != null) {
                deleteQuietly(staged.getAbsolutePath());
            }
        }
    }

    private void copyStagedFileAndNotify(
            String stagedPath, Uri destination, long maximumBytes, boolean project) {
        File staged = null;
        try {
            String extension = project ? ".rpx" : ".png";
            staged = requireStagingFile(stagedPath, extension, maximumBytes);
            String displayName = queryDisplayName(destination);
            try (InputStream input = new FileInputStream(staged);
                 OutputStream output = getContentResolver().openOutputStream(destination, "w")) {
                if (output == null) {
                    throw new IOException("The selected destination could not be opened");
                }
                long copied = copyBounded(input, output, maximumBytes);
                if (copied != staged.length()) {
                    throw new IOException("The staged export changed while it was being copied");
                }
                output.flush();
            }
            if (project) {
                nativeOnProjectSaved(displayName);
            } else {
                nativeOnPngExported(displayName);
            }
        } catch (OutOfMemoryError error) {
            nativeOnFileOperationFailed("Not enough memory to export this file");
        } catch (Exception error) {
            try {
                getContentResolver().delete(destination, null, null);
            } catch (RuntimeException ignored) {
                // Some document providers do not support deleting a partial target.
            }
            nativeOnFileOperationFailed("File export failed: " + safeMessage(error));
        } finally {
            if (stagedPath != null) {
                deleteQuietly(stagedPath);
            }
        }
    }

    private File requireStagingFile(String path, String extension, long maximumBytes)
            throws IOException {
        if (path == null || path.trim().isEmpty()) {
            throw new IOException("The staged export path is empty");
        }
        File file = new File(path).getCanonicalFile();
        File privateRoot = getFilesDir().getCanonicalFile();
        String rootPrefix = privateRoot.getPath() + File.separator;
        if (!file.getPath().startsWith(rootPrefix) || !file.isFile()) {
            throw new IOException("The staged export is not an app-private regular file");
        }
        if (!file.getName().toLowerCase(Locale.ROOT).endsWith(extension)) {
            throw new IOException("The staged export has an unexpected file extension");
        }
        long length = file.length();
        if (length <= 0L || length > maximumBytes) {
            throw new IOException("The staged export exceeds its configured size limit");
        }
        return file;
    }

    private static long copyBounded(InputStream input, OutputStream output, long maximumBytes)
            throws IOException {
        byte[] buffer = new byte[COPY_BUFFER_BYTES];
        long total = 0L;
        int read;
        while ((read = input.read(buffer)) != -1) {
            if (read == 0) {
                continue;
            }
            if (total > maximumBytes - read) {
                throw new IOException("File exceeds the configured transfer limit");
            }
            output.write(buffer, 0, read);
            total += read;
        }
        return total;
    }

    private static boolean hasZipSignature(File file) throws IOException {
        try (InputStream input = new FileInputStream(file)) {
            return input.read() == 'P' && input.read() == 'K'
                    && input.read() == 3 && input.read() == 4;
        }
    }

    private static String ensureExtension(String name, String extension) {
        String safe = name == null ? "" : name.trim();
        if (safe.isEmpty()) {
            safe = "Untitled";
        }
        return safe.toLowerCase(Locale.ROOT).endsWith(extension) ? safe : safe + extension;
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
            Log.w(TAG, "Unable to read selected document display name", exception);
        }
        return "Imported file";
    }

    private static void deleteQuietly(String path) {
        if (path != null && !path.trim().isEmpty()) {
            try {
                new File(path).delete();
            } catch (RuntimeException ignored) {
                // Cache cleanup is best-effort; the Android cache can be reclaimed later.
            }
        }
    }

    private static String safeMessage(Throwable throwable) {
        String message = throwable.getMessage();
        return message == null || message.trim().isEmpty()
                ? throwable.getClass().getSimpleName()
                : message;
    }
}
