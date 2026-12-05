package io.github.zakuro.android;

import android.content.Context;
import android.os.Build;
import android.os.StatFs;
import java.io.ByteArrayOutputStream;
import java.io.File;
import java.io.FileInputStream;
import java.io.FileOutputStream;
import java.io.InputStream;
import java.io.PrintWriter;
import java.io.StringWriter;
import java.nio.charset.StandardCharsets;
import java.util.Date;
import java.util.concurrent.TimeUnit;
import java.util.regex.Pattern;

/** A text report for bug reports: app/device facts, crash logs, builder logs, and logcat. No ROM, save or texture data leaves the device. */
final class Diagnostics {
    private static final int LOG_LINES = 3000, LOG_BYTES = 1 << 20, FILE_TAIL_BYTES = 64 << 10;
    static final String CRASH_LOG = "pokemon-z-crash.log";
    static final String BUILD_LOG = "pokemon-z-build.log";
    // Folder names inside document-picker URIs can be personal, so the whole URI goes (file:// paths carry the same names).
    private static final Pattern URI = Pattern.compile("(?:content|file)://\\S*");
    private static volatile boolean crashInstalled;
    private Diagnostics() {}

    private static native void nativeInitCrashLog(String internalPath, String externalPath);

    static String redact(String text) { return URI.matcher(text).replaceAll("<uri removed>"); }

    static File crashLogFile(Context context, boolean external) {
        if (external) {
            File dir = context.getExternalFilesDir(null);
            return dir == null ? null : new File(dir, CRASH_LOG);
        }
        return new File(context.getFilesDir(), CRASH_LOG);
    }

    static synchronized void installCrashHandler(Context context) {
        if (crashInstalled) return;
        crashInstalled = true;
        final File internal = crashLogFile(context, false);
        final File external = crashLogFile(context, true);
        try {
            System.loadLibrary("zakuro_android");
            nativeInitCrashLog(internal.getAbsolutePath(), external != null ? external.getAbsolutePath() : "");
        } catch (UnsatisfiedLinkError ignored) {
        }
        final Thread.UncaughtExceptionHandler previous = Thread.getDefaultUncaughtExceptionHandler();
        Thread.setDefaultUncaughtExceptionHandler((thread, throwable) -> {
            StringWriter sw = new StringWriter();
            throwable.printStackTrace(new PrintWriter(sw));
            String entry = "\n=== JAVA UNCAUGHT EXCEPTION ===\n"
                    + "time=" + new Date() + " thread=" + thread.getName() + "\n"
                    + sw + "\n";
            appendText(external, entry);
            appendText(internal, entry);
            if (previous != null) previous.uncaughtException(thread, throwable);
        });
    }

    private static void appendText(File file, String text) {
        if (file == null) return;
        try {
            File parent = file.getParentFile();
            if (parent != null && !parent.isDirectory()) parent.mkdirs();
            try (FileOutputStream out = new FileOutputStream(file, true)) {
                out.write(text.getBytes(StandardCharsets.UTF_8));
                out.getFD().sync();
            }
        } catch (Throwable ignored) {
        }
    }

    private static String readTail(File file, int maxBytes) {
        if (file == null || !file.isFile()) return null;
        try (FileInputStream in = new FileInputStream(file)) {
            long len = file.length();
            if (len > maxBytes) {
                long skip = len - maxBytes;
                while (skip > 0) {
                    long skipped = in.skip(skip);
                    if (skipped <= 0) break;
                    skip -= skipped;
                }
            }
            ByteArrayOutputStream out = new ByteArrayOutputStream(maxBytes);
            byte[] buf = new byte[8192];
            int n;
            while ((n = in.read(buf)) > 0) out.write(buf, 0, n);
            return out.toString("UTF-8");
        } catch (Exception e) {
            return "(Could not read " + file.getName() + ": " + e.getClass().getSimpleName() + ")\n";
        }
    }

    static String build(Context context) throws Exception {
        StringBuilder out = new StringBuilder("Pokémon Z diagnostics\n");
        android.content.pm.PackageInfo info = context.getPackageManager().getPackageInfo(context.getPackageName(), 0);
        out.append("App version: ").append(info.versionName).append(" (").append(info.getLongVersionCode()).append(")\n");
        out.append("Device: ").append(Build.MANUFACTURER).append(' ').append(Build.MODEL).append('\n');
        out.append("SoC: ").append(Build.VERSION.SDK_INT >= 31 ? Build.SOC_MANUFACTURER + " " + Build.SOC_MODEL : Build.HARDWARE).append('\n');
        out.append("Android: ").append(Build.VERSION.RELEASE).append(" (API ").append(Build.VERSION.SDK_INT).append(")\n");
        out.append("Free storage: ").append(StorageDialog.size(new StatFs(context.getFilesDir().getAbsolutePath()).getAvailableBytes())).append('\n');
        out.append("Imported title IDs: ").append(String.join(", ", GameImport.importedIds(context.getFilesDir()))).append('\n');

        File crashExt = crashLogFile(context, true);
        File crashInt = crashLogFile(context, false);
        String crashText = readTail(crashExt != null && crashExt.isFile() ? crashExt : crashInt, FILE_TAIL_BYTES);
        if (crashText != null && !crashText.trim().isEmpty()) {
            out.append("\n=== Crash Log (").append(CRASH_LOG).append(") ===\n").append(redact(crashText)).append('\n');
        }
        File buildExt = context.getExternalFilesDir(null) != null ? new File(context.getExternalFilesDir(null), BUILD_LOG) : null;
        File buildInt = new File(context.getFilesDir(), BUILD_LOG);
        String buildText = readTail(buildExt != null && buildExt.isFile() ? buildExt : buildInt, FILE_TAIL_BYTES);
        if (buildText != null && !buildText.trim().isEmpty()) {
            out.append("\n=== ROM Builder Log (").append(BUILD_LOG).append(") ===\n").append(redact(buildText)).append('\n');
        }

        out.append("\nThe log below is this app's own (library, builder and game processes). Document picker addresses are removed.\n"
                + "App file paths, game IDs and file names remain: read it before you share it.\n\n");
        return out.append(redact(log())).toString();
    }

    /** An app can read its own uid's log without any permission; all of our processes share that uid. */
    private static String log() {
        try {
            Process process = new ProcessBuilder("logcat", "-d", "-t", String.valueOf(LOG_LINES)).redirectErrorStream(true).start();
            ByteArrayOutputStream log = new ByteArrayOutputStream();
            try (InputStream in = process.getInputStream()) {
                byte[] buffer = new byte[8192]; int n;
                while (log.size() < LOG_BYTES && (n = in.read(buffer)) > 0) log.write(buffer, 0, n);
            }
            if (!process.waitFor(5, TimeUnit.SECONDS)) process.destroy();
            return log.toString("UTF-8");
        } catch (Exception e) { return "(Log unavailable: " + e.getClass().getSimpleName() + ")\n"; }
    }
}
