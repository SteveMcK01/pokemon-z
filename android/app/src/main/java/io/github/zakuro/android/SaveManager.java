package io.github.zakuro.android;

import android.content.ContentResolver;
import android.content.Context;
import android.database.Cursor;
import android.net.Uri;
import android.provider.DocumentsContract;
import android.util.Log;
import java.io.ByteArrayOutputStream;
import java.io.File;
import java.io.FileInputStream;
import java.io.FileOutputStream;
import java.io.IOException;
import java.io.InputStream;
import java.io.OutputStream;
import java.nio.file.AtomicMoveNotSupportedException;
import java.nio.file.Files;
import java.nio.file.StandardCopyOption;
import java.text.SimpleDateFormat;
import java.util.Date;
import java.util.Locale;

/**
 * PKForge-compatible raw Gen 6 save (`main`, 415,232 bytes / 0x65600) manager:
 * - Resolves the active raw `main` save file with zero wrapper containers.
 * - Provides 3 atomic local backup/restore slots (`backups/slot1..3/main`).
 * - Syncs two-way with a user-selected SAF folder (`<tree>/<titleId>/main`) for PKForge.
 * - Exports the device-built `code/title.so` native library.
 */
final class SaveManager {
    private static final String TAG = "PokeZSave";
    private static final int COPY_BUF = 65536;
    private static final long MTIME_SLOP_MS = 1500L;

    private static final class DocEntry {
        final String docId;
        final Uri uri;
        final boolean isDir;
        final long lastModified;
        final long size;

        DocEntry(String docId, Uri uri, boolean isDir, long lastModified, long size) {
            this.docId = docId;
            this.uri = uri;
            this.isDir = isDir;
            this.lastModified = lastModified;
            this.size = size;
        }
    }

    private SaveManager() {}

    static File findMainSaveFile(Context context, String titleId) {
        File userDir = new File(context.getFilesDir(), "savedata/" + titleId + "/user");
        File primary = new File(userDir, "savedata/" + titleId + "/main");
        if (primary.isFile()) return primary;
        File found = walkForMain(userDir, 0);
        return found != null ? found : primary;
    }

    private static File walkForMain(File dir, int depth) {
        if (depth > 8 || !dir.isDirectory()) return null;
        File[] children = dir.listFiles();
        if (children == null) return null;
        for (File child : children) {
            if (child.isFile() && "main".equals(child.getName())) return child;
        }
        for (File child : children) {
            if (child.isDirectory()) {
                File found = walkForMain(child, depth + 1);
                if (found != null) return found;
            }
        }
        return null;
    }

    static File slotFile(Context context, String titleId, int slot) {
        if (slot < 1 || slot > 3) throw new IllegalArgumentException("Invalid slot: " + slot);
        return new File(context.getFilesDir(), "savedata/" + titleId + "/backups/slot" + slot + "/main");
    }

    static String slotInfo(Context context, String titleId, int slot) {
        File f = slotFile(context, titleId, slot);
        if (!f.isFile()) return "Empty";
        String when = new SimpleDateFormat("yyyy-MM-dd HH:mm", Locale.getDefault())
                .format(new Date(f.lastModified()));
        return when + " · " + (f.length() / 1024) + " KB";
    }

    static String backupSlot(Context context, String titleId, int slot) throws IOException {
        try (SaveArchive.Guard ignored = SaveArchive.lock(context.getFilesDir(), titleId)) {
            SaveArchive.recover(context.getFilesDir(), titleId);
            File src = findMainSaveFile(context, titleId);
            if (!src.isFile() || src.length() == 0) {
                throw new IOException("No in-game save (main) found yet. Save in-game first.");
            }
            byte[] data = readFileBytes(src);
            File dst = slotFile(context, titleId, slot);
            writeFileAtomic(dst, data, src.lastModified());
            return "Saved Slot " + slot + " (" + data.length + " B)";
        }
    }

    static String restoreSlot(Context context, String titleId, int slot) throws IOException {
        try (SaveArchive.Guard ignored = SaveArchive.lock(context.getFilesDir(), titleId)) {
            SaveArchive.recover(context.getFilesDir(), titleId);
            File src = slotFile(context, titleId, slot);
            if (!src.isFile() || src.length() == 0) {
                throw new IOException("Backup Slot " + slot + " is empty.");
            }
            byte[] data = readFileBytes(src);
            File dst = findMainSaveFile(context, titleId);
            writeFileAtomic(dst, data, System.currentTimeMillis());
        }
        String synced = syncToExternal(context, titleId);
        return synced != null ? "Restored Slot " + slot + " · " + synced : "Restored Slot " + slot;
    }

    /** Called from Launcher when the game is not running (acquires SaveArchive lock). */
    static String syncFromExternal(Context context, String titleId) {
        if (titleId == null || titleId.isEmpty()) return null;
        PokeZConfig cfg = PokeZConfig.load(context);
        if (cfg.externalSaveUri.isEmpty()) return null;
        try (SaveArchive.Guard ignored = SaveArchive.lock(context.getFilesDir(), titleId)) {
            SaveArchive.recover(context.getFilesDir(), titleId);
            return syncFromExternalLocked(context, titleId, cfg);
        } catch (Exception e) {
            Log.w(TAG, "syncFromExternal failed", e);
            return "External save sync skipped: " + e.getMessage();
        }
    }

    /** Called from Game.prepareSaves() while saveGuard is already held. */
    static String syncFromExternalLocked(Context context, String titleId) {
        if (titleId == null || titleId.isEmpty()) return null;
        PokeZConfig cfg = PokeZConfig.load(context);
        if (cfg.externalSaveUri.isEmpty()) return null;
        return syncFromExternalLocked(context, titleId, cfg);
    }

    private static String syncFromExternalLocked(Context context, String titleId, PokeZConfig cfg) {
        try {
            Uri treeUri = Uri.parse(cfg.externalSaveUri);
            ContentResolver cr = context.getContentResolver();
            String treeDocId = DocumentsContract.getTreeDocumentId(treeUri);
            DocEntry gameDir = findChild(cr, treeUri, treeDocId, titleId);
            if (gameDir == null || !gameDir.isDir) return null;
            DocEntry extMain = findChild(cr, treeUri, gameDir.docId, "main");
            if (extMain == null || extMain.isDir || extMain.size <= 0) return null;

            File localMain = findMainSaveFile(context, titleId);
            boolean shouldPull = !localMain.isFile()
                    || extMain.lastModified > localMain.lastModified() + MTIME_SLOP_MS;
            if (!shouldPull) return null;

            byte[] data;
            try (InputStream in = cr.openInputStream(extMain.uri)) {
                if (in == null) return "External save could not be opened.";
                data = readAllStream(in);
            }
            if (data.length == 0) return null;
            long stamp = extMain.lastModified > 0 ? extMain.lastModified : System.currentTimeMillis();
            writeFileAtomic(localMain, data, stamp);
            return "Imported newer external save (" + data.length + " B)";
        } catch (Exception e) {
            Log.w(TAG, "syncFromExternalLocked failed", e);
            return "External save sync skipped: " + e.getMessage();
        }
    }

    static String syncToExternal(Context context, String titleId) {
        if (titleId == null || titleId.isEmpty()) return null;
        PokeZConfig cfg = PokeZConfig.load(context);
        if (cfg.externalSaveUri.isEmpty()) return null;
        try {
            File localMain = findMainSaveFile(context, titleId);
            if (!localMain.isFile() || localMain.length() == 0) return null;

            Uri treeUri = Uri.parse(cfg.externalSaveUri);
            ContentResolver cr = context.getContentResolver();
            String treeDocId = DocumentsContract.getTreeDocumentId(treeUri);
            DocEntry gameDir = findOrCreateSubdir(cr, treeUri, treeDocId, titleId);
            if (gameDir == null) return "Could not create external save subfolder.";
            DocEntry extMain = findOrCreateFile(cr, treeUri, gameDir.docId, "main");
            if (extMain == null) return "Could not create external main save file.";

            if (extMain.size > 0 && extMain.lastModified >= localMain.lastModified() - MTIME_SLOP_MS
                    && extMain.size == localMain.length()) {
                return null;
            }

            byte[] data = readFileBytes(localMain);
            try (OutputStream out = cr.openOutputStream(extMain.uri, "wt")) {
                if (out == null) return "External save stream could not be opened.";
                out.write(data);
                out.flush();
            }
            return "Synced save to " + (cfg.externalSaveLabel.isEmpty() ? "external folder" : cfg.externalSaveLabel)
                    + " (" + data.length + " B)";
        } catch (Exception e) {
            Log.w(TAG, "syncToExternal failed", e);
            return "External save sync failed: " + e.getMessage();
        }
    }

    static void syncToExternalAsync(Context context, String titleId) {
        if (titleId == null || titleId.isEmpty()) return;
        PokeZConfig cfg = PokeZConfig.load(context);
        if (cfg.externalSaveUri.isEmpty()) return;
        final Context app = context.getApplicationContext();
        new Thread(() -> syncToExternal(app, titleId), "pokez-save-sync").start();
    }

    static String describeTreeUri(Context context, Uri treeUri) {
        try {
            String docId = DocumentsContract.getTreeDocumentId(treeUri);
            int colon = docId.indexOf(':');
            String path = colon >= 0 ? docId.substring(colon + 1) : docId;
            return path.isEmpty() ? docId : path;
        } catch (Exception e) {
            return treeUri.toString();
        }
    }

    static long exportNativeCode(Context context, String titleId, Uri destUri) throws IOException {
        File versionDir = GameImport.active(context, titleId);
        File soFile = new File(versionDir, "code/title.so");
        if (!soFile.isFile() || soFile.length() == 0) {
            throw new IOException("No compiled title.so found for this game.");
        }
        ContentResolver cr = context.getContentResolver();
        long total = 0;
        byte[] buf = new byte[COPY_BUF];
        try (FileInputStream in = new FileInputStream(soFile);
             OutputStream out = cr.openOutputStream(destUri, "wt")) {
            if (out == null) throw new IOException("Cannot open destination file for writing.");
            int n;
            while ((n = in.read(buf)) > 0) {
                out.write(buf, 0, n);
                total += n;
            }
            out.flush();
        }
        return total;
    }

    private static DocEntry findChild(ContentResolver cr, Uri treeUri, String parentDocId, String name) {
        Uri childrenUri = DocumentsContract.buildChildDocumentsUriUsingTree(treeUri, parentDocId);
        String[] cols = {
            DocumentsContract.Document.COLUMN_DOCUMENT_ID,
            DocumentsContract.Document.COLUMN_DISPLAY_NAME,
            DocumentsContract.Document.COLUMN_MIME_TYPE,
            DocumentsContract.Document.COLUMN_LAST_MODIFIED,
            DocumentsContract.Document.COLUMN_SIZE
        };
        try (Cursor c = cr.query(childrenUri, cols, null, null, null)) {
            if (c == null) return null;
            while (c.moveToNext()) {
                String docId = c.getString(0);
                String displayName = c.getString(1);
                String mime = c.getString(2);
                long lastModified = c.isNull(3) ? 0L : c.getLong(3);
                long size = c.isNull(4) ? 0L : c.getLong(4);
                if (name.equals(displayName)) {
                    boolean isDir = DocumentsContract.Document.MIME_TYPE_DIR.equals(mime);
                    Uri docUri = DocumentsContract.buildDocumentUriUsingTree(treeUri, docId);
                    return new DocEntry(docId, docUri, isDir, lastModified, size);
                }
            }
        } catch (Exception e) {
            Log.w(TAG, "query child " + name + " failed", e);
        }
        return null;
    }

    private static DocEntry findOrCreateSubdir(ContentResolver cr, Uri treeUri, String parentDocId, String name)
            throws IOException {
        DocEntry existing = findChild(cr, treeUri, parentDocId, name);
        if (existing != null && existing.isDir) return existing;
        Uri parentUri = DocumentsContract.buildDocumentUriUsingTree(treeUri, parentDocId);
        try {
            Uri created = DocumentsContract.createDocument(
                    cr, parentUri, DocumentsContract.Document.MIME_TYPE_DIR, name);
            if (created == null) return null;
            String docId = DocumentsContract.getDocumentId(created);
            return new DocEntry(docId, created, true, System.currentTimeMillis(), 0L);
        } catch (Exception e) {
            throw new IOException("Cannot create folder " + name + ": " + e.getMessage(), e);
        }
    }

    private static DocEntry findOrCreateFile(ContentResolver cr, Uri treeUri, String parentDocId, String name)
            throws IOException {
        DocEntry existing = findChild(cr, treeUri, parentDocId, name);
        if (existing != null && !existing.isDir) return existing;
        Uri parentUri = DocumentsContract.buildDocumentUriUsingTree(treeUri, parentDocId);
        try {
            Uri created = DocumentsContract.createDocument(cr, parentUri, "application/x-pokez-save", name);
            if (created == null) return null;
            String docId = DocumentsContract.getDocumentId(created);
            return new DocEntry(docId, created, false, 0L, 0L);
        } catch (Exception e) {
            throw new IOException("Cannot create file " + name + ": " + e.getMessage(), e);
        }
    }

    private static byte[] readFileBytes(File file) throws IOException {
        try (FileInputStream in = new FileInputStream(file)) {
            return readAllStream(in);
        }
    }

    private static byte[] readAllStream(InputStream in) throws IOException {
        ByteArrayOutputStream out = new ByteArrayOutputStream();
        byte[] buf = new byte[COPY_BUF];
        int n;
        while ((n = in.read(buf)) > 0) {
            out.write(buf, 0, n);
        }
        return out.toByteArray();
    }

    private static void writeFileAtomic(File dest, byte[] data, long lastModifiedMs) throws IOException {
        File parent = dest.getParentFile();
        if (parent != null && !parent.exists() && !parent.mkdirs()) {
            throw new IOException("Cannot create directory " + parent);
        }
        File tmp = new File(dest.getParentFile(), dest.getName() + ".tmp." + System.nanoTime());
        try (FileOutputStream out = new FileOutputStream(tmp)) {
            out.write(data);
            out.getFD().sync();
        } catch (IOException e) {
            tmp.delete();
            throw e;
        }
        try {
            Files.move(tmp.toPath(), dest.toPath(),
                    StandardCopyOption.ATOMIC_MOVE, StandardCopyOption.REPLACE_EXISTING);
        } catch (AtomicMoveNotSupportedException e) {
            Files.move(tmp.toPath(), dest.toPath(), StandardCopyOption.REPLACE_EXISTING);
        }
        if (lastModifiedMs > 0) {
            dest.setLastModified(lastModifiedMs);
        }
    }
}
