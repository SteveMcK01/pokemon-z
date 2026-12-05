package io.github.zakuro.android;

import android.app.Notification;
import android.app.NotificationChannel;
import android.app.NotificationManager;
import android.app.PendingIntent;
import android.app.Service;
import android.content.ContentResolver;
import android.content.ContentValues;
import android.content.Intent;
import android.content.pm.ServiceInfo;
import android.net.Uri;
import android.os.Bundle;
import android.os.IBinder;
import android.os.ParcelFileDescriptor;
import android.os.PowerManager;
import android.os.ResultReceiver;
import android.os.StatFs;
import android.provider.MediaStore;
import java.io.File;
import java.io.FileInputStream;
import java.io.FileOutputStream;
import java.io.FileWriter;
import java.io.IOException;
import java.io.InputStream;
import java.io.OutputStream;
import java.io.Writer;

/**
 * Compiles a decrypted .3ds / .cci ROM into title.so directly on-device inside
 * a dedicated foreground service process (:builder), targeting upstream
 * fearkov/3dsrecomp ABI without fastmem.
 */
public final class Builder extends Service {
    static final int PROGRESS = 1, GAME_DONE = 2, FINISHED = 3;
    private static final String CHANNEL = "pokemonz_build";
    private static final int NOTIFICATION_ID = 1;
    private static final long LOG_LIMIT = 4L << 20;

    private static volatile boolean busy;
    private Notification.Builder shown;
    private long lastShown;
    private Writer log;
    private long logged;
    private ResultReceiver receiver;
    private volatile String activeName = "";

    private static native String nativeJudge();
    private static native String nativeBuild(String[] paths, int jobs, Builder listener);

    static String judge() {
        try {
            System.loadLibrary("zakuro_android");
            return nativeJudge();
        } catch (UnsatisfiedLinkError e) {
            return "blocked\n1\nnative builder library failed to load: " + e.getMessage();
        }
    }

    @Override public void onCreate() {
        super.onCreate();
        Diagnostics.installCrashHandler(this);
        try {
            System.loadLibrary("zakuro_android");
        } catch (UnsatisfiedLinkError ignored) {
        }
    }

    @Override public IBinder onBind(Intent intent) {
        return null;
    }

    @Override public int onStartCommand(Intent intent, int flags, int startId) {
        String romUriText = intent == null ? null : intent.getStringExtra("rom");
        if (busy || romUriText == null || romUriText.isEmpty()) {
            return START_NOT_STICKY;
        }
        busy = true;
        final Uri romUri = Uri.parse(romUriText);
        activeName = intent.getStringExtra("name");
        if (activeName == null || activeName.isEmpty()) activeName = "game.3ds";
        final int jobs = Math.max(1, intent.getIntExtra("jobs", 1));
        receiver = intent.getParcelableExtra("receiver");

        NotificationManager manager = getSystemService(NotificationManager.class);
        manager.createNotificationChannel(new NotificationChannel(CHANNEL, "Building ROM", NotificationManager.IMPORTANCE_LOW));
        PendingIntent open = PendingIntent.getActivity(this, 0, new Intent(this, Launcher.class), PendingIntent.FLAG_IMMUTABLE);
        shown = new Notification.Builder(this, CHANNEL)
                .setSmallIcon(android.R.drawable.stat_sys_download)
                .setContentTitle("Building " + activeName)
                .setContentText("Preparing compiler…")
                .setContentIntent(open)
                .setOngoing(true)
                .setOnlyAlertOnce(true);
        startForeground(NOTIFICATION_ID, shown.build(), ServiceInfo.FOREGROUND_SERVICE_TYPE_DATA_SYNC);

        PowerManager.WakeLock wakeLock = getSystemService(PowerManager.class)
                .newWakeLock(PowerManager.PARTIAL_WAKE_LOCK, "pokemonz:build");
        wakeLock.acquire(12L * 60 * 60 * 1000L);

        new Thread(() -> {
            File internalLog = new File(getFilesDir(), Diagnostics.BUILD_LOG);
            File extDir = getExternalFilesDir(null);
            File externalLog = extDir != null ? new File(extDir, Diagnostics.BUILD_LOG) : null;
            try {
                log = new FileWriter(internalLog, false);
            } catch (IOException ignored) {
            }

            String titleId = null;
            String error = null;
            try {
                note("== Preparing LLVM headers");
                File includeDir = prepareIncludes();
                File llvmBin = new File(getApplicationInfo().nativeLibraryDir, "libzakuro_llvm.so");
                if (!llvmBin.isFile()) {
                    throw new IOException("Bundled compiler binary missing: " + llvmBin.getName());
                }
                note("== Building " + activeName + " (jobs=" + jobs + ")");
                titleId = buildOne(romUri, activeName, llvmBin, includeDir, jobs);
            } catch (Throwable t) {
                error = t.getMessage() != null && !t.getMessage().isEmpty()
                        ? t.getMessage()
                        : t.getClass().getSimpleName();
                note("ERROR: " + error);
            } finally {
                try {
                    if (log != null) log.close();
                } catch (IOException ignored) {
                }
                log = null;
                if (externalLog != null) {
                    copyFileQuiet(internalLog, externalLog);
                }
                shareLogToDownloads(internalLog);
            }

            Bundle done = payload();
            done.putString("titleId", titleId);
            done.putString("error", error);
            tell(GAME_DONE, done);

            String title = error == null ? "Built " + activeName : "Build failed: " + activeName;
            String summary = error == null
                    ? "Open Pokémon Z to play."
                    : error + "\nLog saved to " + Diagnostics.BUILD_LOG + ".";
            shown.setOngoing(false)
                    .setProgress(0, 0, false)
                    .setSmallIcon(error == null ? android.R.drawable.stat_sys_download_done : android.R.drawable.stat_notify_error)
                    .setContentTitle(title)
                    .setContentText(summary)
                    .setStyle(new Notification.BigTextStyle().bigText(summary));
            stopForeground(STOP_FOREGROUND_DETACH);
            manager.notify(NOTIFICATION_ID, shown.build());

            Bundle finished = payload();
            finished.putInt("built", error == null ? 1 : 0);
            finished.putString("titleId", titleId);
            finished.putString("error", error);
            tell(FINISHED, finished);

            if (wakeLock.isHeld()) wakeLock.release();
            busy = false;
            stopSelf();
        }, "rom-builder").start();

        return START_NOT_STICKY;
    }

    private String buildOne(Uri romUri, String pickedName, File llvmBin, File includeDir, int jobs) throws Exception {
        File work = new File(getNoBackupFilesDir(), "build");
        GameImport.remove(work);
        if (!work.mkdirs()) throw new IOException("Could not create build working folder");
        try {
            String ext = pickedName.toLowerCase(java.util.Locale.ROOT).endsWith(".cci") ? ".cci" : ".3ds";
            File romFile = new File(work, "rom" + ext);
            try (ParcelFileDescriptor fd = getContentResolver().openFileDescriptor(romUri, "r")) {
                if (fd == null) throw new IOException("Could not open the selected ROM");
                long size = Math.max(0L, fd.getStatSize());
                long needed = 2L * size + (2L << 30);
                long freeWork = new StatFs(work.getPath()).getAvailableBytes();
                if (size > 0 && freeWork < needed) {
                    throw new IOException("Not enough free storage: building needs ~" + ((needed + (1L << 30) - 1) >> 30) + " GB free");
                }
                byte[] buffer = new byte[4 << 20];
                long copied = 0;
                try (InputStream in = new FileInputStream(fd.getFileDescriptor()); OutputStream out = new FileOutputStream(romFile)) {
                    int n;
                    while ((n = in.read(buffer)) > 0) {
                        out.write(buffer, 0, n);
                        copied += n;
                        show("Copying ROM…", (int) (copied >> 20), (int) Math.max(1L, size >> 20));
                    }
                }
            }

            File outSo = new File(work, "title.so");
            File nativeWork = new File(work, "native");
            if (!nativeWork.mkdirs()) throw new IOException("Could not create native work directory");

            show("Generating C code…", 0, 0);
            String err = nativeBuild(new String[]{
                    romFile.getPath(),
                    outSo.getPath(),
                    nativeWork.getPath(),
                    llvmBin.getPath(),
                    includeDir.getPath()
            }, jobs, this);
            if (err != null) throw new IOException(err);

            show("Installing game & title.so…", 0, 0);
            return GameImport.installBuilt(getApplicationContext(), romFile, outSo, pickedName);
        } finally {
            GameImport.remove(work);
        }
    }

    private File prepareIncludes() throws IOException {
        File dir = new File(getFilesDir(), "llvm-include");
        if (new File(dir, "stdint.h").isFile()) {
            return dir;
        }
        File part = new File(getFilesDir(), "llvm-include.part");
        GameImport.remove(part);
        if (!part.mkdirs()) throw new IOException("Could not create header directory");
        String[] entries = getAssets().list("llvm-include");
        if (entries == null || entries.length == 0) {
            throw new IOException("App is missing bundled clang freestanding headers (assets/llvm-include)");
        }
        byte[] buffer = new byte[32768];
        for (String name : entries) {
            File target = new File(part, name);
            try (InputStream in = getAssets().open("llvm-include/" + name);
                 OutputStream out = new FileOutputStream(target)) {
                int n;
                while ((n = in.read(buffer)) > 0) out.write(buffer, 0, n);
            }
            target.setReadOnly();
        }
        GameImport.remove(dir);
        if (!part.renameTo(dir)) {
            throw new IOException("Could not finalize clang header directory");
        }
        return dir;
    }

    private static void copyFileQuiet(File from, File to) {
        if (!from.isFile()) return;
        byte[] buffer = new byte[32768];
        try (InputStream in = new FileInputStream(from); OutputStream out = new FileOutputStream(to)) {
            int n;
            while ((n = in.read(buffer)) > 0) out.write(buffer, 0, n);
        } catch (IOException ignored) {
        }
    }

    private void shareLogToDownloads(File built) {
        if (!built.isFile()) return;
        ContentResolver resolver = getContentResolver();
        Uri downloads = MediaStore.Downloads.EXTERNAL_CONTENT_URI;
        try {
            resolver.delete(downloads, MediaStore.MediaColumns.DISPLAY_NAME + "=?", new String[]{Diagnostics.BUILD_LOG});
        } catch (SecurityException ignored) {
        }
        ContentValues values = new ContentValues();
        values.put(MediaStore.MediaColumns.DISPLAY_NAME, Diagnostics.BUILD_LOG);
        values.put(MediaStore.MediaColumns.MIME_TYPE, "text/plain");
        Uri copy = resolver.insert(downloads, values);
        if (copy == null) return;
        try (InputStream in = new FileInputStream(built); OutputStream out = resolver.openOutputStream(copy)) {
            if (out == null) return;
            byte[] buffer = new byte[32768];
            int n;
            while ((n = in.read(buffer)) > 0) out.write(buffer, 0, n);
        } catch (IOException ignored) {
        }
    }

    synchronized void note(String line) {
        try {
            if (log != null && logged < LOG_LIMIT) {
                log.write(line + "\n");
                log.flush();
                logged += line.length() + 1;
            }
        } catch (IOException ignored) {
        }
        if (line.startsWith("== ")) {
            show(line.substring(3), 0, 0);
        }
    }

    synchronized void compiled(int done, int total) {
        show("Compiling " + done + " / " + total + " files", done, total);
    }

    private void show(String text, int done, int total) {
        long now = System.currentTimeMillis();
        if (shown == null || (now - lastShown < 450 && done != total && total != 0)) {
            return;
        }
        lastShown = now;
        shown.setContentText(text).setProgress(total, done, total == 0);
        getSystemService(NotificationManager.class).notify(NOTIFICATION_ID, shown.build());
        Bundle data = payload();
        data.putInt("done", done);
        data.putInt("of", total);
        data.putString("note", text);
        tell(PROGRESS, data);
    }

    private Bundle payload() {
        Bundle data = new Bundle();
        data.putString("name", activeName);
        return data;
    }

    private void tell(int code, Bundle data) {
        if (receiver != null) {
            receiver.send(code, data);
        }
    }
}
