package io.github.zakuro.android;

import android.app.Activity;
import android.app.AlertDialog;
import android.content.ActivityNotFoundException;
import android.content.ContentResolver;
import android.content.Context;
import android.content.Intent;
import android.database.Cursor;
import android.net.Uri;
import android.os.Handler;
import android.os.Looper;
import android.provider.DocumentsContract;
import android.util.Log;
import android.widget.Toast;
import java.io.ByteArrayOutputStream;
import java.io.File;
import java.io.FileInputStream;
import java.io.FileOutputStream;
import java.io.IOException;
import java.io.InputStream;
import java.io.OutputStream;
import java.lang.ref.WeakReference;
import java.nio.charset.StandardCharsets;
import java.nio.file.AtomicMoveNotSupportedException;
import java.nio.file.Files;
import java.nio.file.StandardCopyOption;
import java.text.SimpleDateFormat;
import java.util.Date;
import java.util.Locale;
import org.json.JSONObject;

/**
 * PKForge-compatible raw Gen 6 save (`main`, 415,232 bytes / 0x65600) manager:
 * - Resolves the active raw `main` save file with zero wrapper containers.
 * - Provides 3 atomic local backup/restore slots (`backups/slot1..3/main`).
 * - Syncs two-way with a user-selected public SAF folder (`<tree>/<titleId>/main` or `<tree>/main`) for PKForge.
 * - Provides a unified Save Location Folder picker, conflict prompt, and management dialog.
 * - Exports the device-built `code/title.so` native library.
 */
final class SaveManager {
    private static final String TAG = "PokeZSave";
    private static final int COPY_BUF = 65536;
    static final int REQ_PICK_SAVE_FOLDER = 0x5A53;
    private static final String SYNC_META_FILE = "ext_sync_meta.json";
    private static final String FRESH_NEW_GAME_FLAG = "fresh_new_game.flag";

    private static volatile String sPendingTitleId;
    private static volatile boolean sPendingInGame;
    private static volatile WeakReference<Runnable> sPendingOnChanged;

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

    private static final class ExternalTarget {
        final DocEntry extMain;
        final boolean useRootMain;

        ExternalTarget(DocEntry extMain, boolean useRootMain) {
            this.extMain = extMain;
            this.useRootMain = useRootMain;
        }
    }

    private static final class SyncMeta {
        final String treeUri;
        final String lastSyncedSha;
        final boolean useRootMain;
        final long syncedAt;

        SyncMeta(String treeUri, String lastSyncedSha, boolean useRootMain, long syncedAt) {
            this.treeUri = treeUri == null ? "" : treeUri;
            this.lastSyncedSha = lastSyncedSha == null ? "" : lastSyncedSha;
            this.useRootMain = useRootMain;
            this.syncedAt = syncedAt;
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
            clearFreshNewGame(context, titleId);
        }
        String synced = syncToExternal(context, titleId, true);
        return synced != null ? "Restored Slot " + slot + " · " + synced : "Restored Slot " + slot;
    }

    private static File freshNewGameFlagFile(Context context, String titleId) {
        return new File(context.getFilesDir(), "savedata/" + titleId + "/" + FRESH_NEW_GAME_FLAG);
    }

    static boolean isFreshNewGamePending(Context context, String titleId) {
        return titleId != null && !titleId.isEmpty() && freshNewGameFlagFile(context, titleId).isFile();
    }

    static void markFreshNewGame(Context context, String titleId) {
        if (titleId == null || titleId.isEmpty()) return;
        deleteSyncMeta(context, titleId);
        try {
            writeFileAtomic(freshNewGameFlagFile(context, titleId),
                    "1".getBytes(StandardCharsets.UTF_8), System.currentTimeMillis());
        } catch (IOException e) {
            Log.w(TAG, "markFreshNewGame failed", e);
        }
    }

    static void clearFreshNewGame(Context context, String titleId) {
        if (titleId == null || titleId.isEmpty()) return;
        File flag = freshNewGameFlagFile(context, titleId);
        if (flag.isFile()) {
            //noinspection ResultOfMethodCallIgnored
            flag.delete();
        }
    }

    /**
     * Backs up and removes any local `main` save while `SaveArchive.Guard` is held,
     * and marks `fresh_new_game.flag` so external folder sync will not resurrect an old save
     * before the player creates & saves a brand-new game.
     */
    static void prepareNewGameLocked(Context context, String titleId) throws IOException {
        if (titleId == null || titleId.isEmpty()) return;
        SaveArchive.recover(context.getFilesDir(), titleId);
        File userDir = new File(context.getFilesDir(), "savedata/" + titleId + "/user");
        boolean backedUp = false;
        java.util.List<File> mains = new java.util.ArrayList<>();
        collectMainFiles(userDir, 0, mains);
        for (File main : mains) {
            if (!backedUp && main.length() > 0) {
                byte[] data = readFileBytes(main);
                File dst = new File(context.getFilesDir(),
                        "savedata/" + titleId + "/backups/pre_new_game_main");
                writeFileAtomic(dst, data, System.currentTimeMillis());
                backedUp = true;
            }
            if (!main.delete() && main.exists()) {
                throw new IOException("Could not remove existing save file: " + main.getAbsolutePath());
            }
        }
        markFreshNewGame(context, titleId);
    }

    private static void collectMainFiles(File dir, int depth, java.util.List<File> out) {
        if (depth > 8 || !dir.isDirectory()) return;
        File[] children = dir.listFiles();
        if (children == null) return;
        for (File child : children) {
            if (child.isFile() && "main".equals(child.getName())) {
                out.add(child);
            } else if (child.isDirectory()) {
                collectMainFiles(child, depth + 1, out);
            }
        }
    }

    // =========================================================================
    // SYNC METADATA & DISPLAY HELPERS
    // =========================================================================
    private static File syncMetaFile(Context context, String titleId) {
        return new File(context.getFilesDir(), "savedata/" + titleId + "/" + SYNC_META_FILE);
    }

    private static SyncMeta readSyncMeta(Context context, String titleId, String expectedTreeUri) {
        if (titleId == null || titleId.isEmpty()) return null;
        File f = syncMetaFile(context, titleId);
        if (!f.isFile()) return null;
        try {
            String raw = new String(readFileBytes(f), StandardCharsets.UTF_8);
            JSONObject obj = new JSONObject(raw);
            String uri = obj.optString("tree_uri", "");
            if (expectedTreeUri != null && !expectedTreeUri.isEmpty() && !expectedTreeUri.equals(uri)) {
                return null;
            }
            return new SyncMeta(
                    uri,
                    obj.optString("last_synced_sha256", ""),
                    obj.optBoolean("use_root_main", false),
                    obj.optLong("synced_at", 0L));
        } catch (Exception e) {
            return null;
        }
    }

    private static void writeSyncMeta(
            Context context, String titleId, String treeUri, String sha256, boolean useRootMain) {
        if (titleId == null || titleId.isEmpty() || treeUri == null || treeUri.isEmpty()) return;
        try {
            JSONObject obj = new JSONObject();
            obj.put("tree_uri", treeUri);
            obj.put("last_synced_sha256", sha256 == null ? "" : sha256);
            obj.put("use_root_main", useRootMain);
            obj.put("synced_at", System.currentTimeMillis());
            writeFileAtomic(syncMetaFile(context, titleId), obj.toString().getBytes(StandardCharsets.UTF_8), 0L);
        } catch (Exception e) {
            Log.w(TAG, "writeSyncMeta failed", e);
        }
    }

    private static void deleteSyncMeta(Context context, String titleId) {
        if (titleId == null || titleId.isEmpty()) return;
        File f = syncMetaFile(context, titleId);
        if (f.isFile()) {
            //noinspection ResultOfMethodCallIgnored
            f.delete();
        }
    }

    static String describeSyncedPath(Context context, String titleId) {
        PokeZConfig cfg = PokeZConfig.load(context);
        if (cfg.externalSaveUri.isEmpty()) {
            return "Internal app storage (private)";
        }
        String label = cfg.externalSaveLabel.isEmpty() ? "Public Folder" : cfg.externalSaveLabel;
        if (titleId == null || titleId.isEmpty()) {
            return label + "/<TitleID>/main";
        }
        boolean useRoot = false;
        SyncMeta meta = readSyncMeta(context, titleId, cfg.externalSaveUri);
        if (meta != null) {
            useRoot = meta.useRootMain;
        } else {
            try {
                String docId = DocumentsContract.getTreeDocumentId(Uri.parse(cfg.externalSaveUri));
                useRoot = SaveSyncLogic.shouldUseRootMain(docId, titleId, false, false);
            } catch (Exception ignored) {}
        }
        return SaveSyncLogic.displaySavePath(label, titleId, useRoot);
    }

    static String describeShortFolder(Context context) {
        PokeZConfig cfg = PokeZConfig.load(context);
        if (cfg.externalSaveUri.isEmpty()) return "Internal";
        if (cfg.externalSaveLabel == null || cfg.externalSaveLabel.isEmpty()) return "Public Folder";
        return cfg.externalSaveLabel;
    }

    // =========================================================================
    // EXTERNAL SAF TARGET RESOLUTION & TWO-WAY SYNC
    // =========================================================================
    private static ExternalTarget resolveExternalTarget(
            ContentResolver cr, Uri treeUri, String titleId, boolean createIfMissing) throws IOException {
        String treeDocId = DocumentsContract.getTreeDocumentId(treeUri);
        DocEntry gameDir = findChild(cr, treeUri, treeDocId, titleId);
        DocEntry rootMain = findChild(cr, treeUri, treeDocId, "main");
        boolean hasTitleSubdir = gameDir != null && gameDir.isDir;
        boolean hasRootMain = rootMain != null && !rootMain.isDir;
        boolean useRootMain = SaveSyncLogic.shouldUseRootMain(treeDocId, titleId, hasTitleSubdir, hasRootMain);

        if (useRootMain) {
            DocEntry extMain = hasRootMain
                    ? rootMain
                    : (createIfMissing ? findOrCreateFile(cr, treeUri, treeDocId, "main") : null);
            return new ExternalTarget(extMain, true);
        }

        if (!hasTitleSubdir) {
            if (!createIfMissing) return new ExternalTarget(null, false);
            gameDir = findOrCreateSubdir(cr, treeUri, treeDocId, titleId);
            if (gameDir == null) return new ExternalTarget(null, false);
        }
        DocEntry extMain = findChild(cr, treeUri, gameDir.docId, "main");
        if (extMain != null && extMain.isDir) extMain = null;
        if (extMain == null && createIfMissing) {
            extMain = findOrCreateFile(cr, treeUri, gameDir.docId, "main");
        }
        return new ExternalTarget(extMain, false);
    }

    /** Called from Launcher when the game is not running (acquires SaveArchive lock). */
    static String syncFromExternal(Context context, String titleId) {
        return syncFromExternal(context, titleId, false);
    }

    static String forcePullFromExternal(Context context, String titleId) {
        return syncFromExternal(context, titleId, true);
    }

    private static String syncFromExternal(Context context, String titleId, boolean force) {
        if (titleId == null || titleId.isEmpty()) return null;
        PokeZConfig cfg = PokeZConfig.load(context);
        if (cfg.externalSaveUri.isEmpty()) return null;
        try (SaveArchive.Guard ignored = SaveArchive.lock(context.getFilesDir(), titleId)) {
            SaveArchive.recover(context.getFilesDir(), titleId);
            return syncFromExternalLocked(context, titleId, cfg, force);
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
        return syncFromExternalLocked(context, titleId, cfg, false);
    }

    private static String syncFromExternalLocked(
            Context context, String titleId, PokeZConfig cfg, boolean force) {
        try {
            Uri treeUri = Uri.parse(cfg.externalSaveUri);
            ContentResolver cr = context.getContentResolver();
            ExternalTarget target = resolveExternalTarget(cr, treeUri, titleId, false);
            if (target.extMain == null || target.extMain.isDir || target.extMain.size <= 0) {
                return force ? "No 'main' save file found in chosen folder." : null;
            }

            byte[] extData;
            try (InputStream in = cr.openInputStream(target.extMain.uri)) {
                if (in == null) return "External save could not be opened.";
                extData = readAllStream(in);
            }
            if (extData.length == 0) return force ? "External 'main' save is empty." : null;
            String extSha = SaveSyncLogic.sha256Hex(extData);

            File localMain = findMainSaveFile(context, titleId);
            byte[] localData = (localMain.isFile() && localMain.length() > 0) ? readFileBytes(localMain) : null;
            String localSha = SaveSyncLogic.sha256Hex(localData);
            long localMtime = localData != null ? localMain.lastModified() : 0L;

            if (localSha != null && localSha.equals(extSha)) {
                writeSyncMeta(context, titleId, cfg.externalSaveUri, extSha, target.useRootMain);
                if (force) clearFreshNewGame(context, titleId);
                return null;
            }

            boolean freshPending = isFreshNewGamePending(context, titleId);
            if (force) {
                clearFreshNewGame(context, titleId);
                freshPending = false;
            } else {
                SyncMeta meta = readSyncMeta(context, titleId, cfg.externalSaveUri);
                String lastSha = meta != null ? meta.lastSyncedSha : null;
                SaveSyncLogic.Action decision = SaveSyncLogic.resolveAutomaticPull(
                        localSha, localMtime, extSha, target.extMain.lastModified, lastSha, freshPending);
                if (decision != SaveSyncLogic.Action.PULL_EXTERNAL) {
                    return null;
                }
            }

            if (localData != null && localData.length > 0) {
                File safety = new File(context.getFilesDir(),
                        "savedata/" + titleId + "/backups/pre_ext_pull_main");
                writeFileAtomic(safety, localData, localMtime > 0 ? localMtime : System.currentTimeMillis());
            }

            long stamp = target.extMain.lastModified > 0
                    ? target.extMain.lastModified
                    : System.currentTimeMillis();
            writeFileAtomic(localMain, extData, stamp);
            writeSyncMeta(context, titleId, cfg.externalSaveUri, extSha, target.useRootMain);
            return "Imported external save (" + (extData.length / 1024) + " KB)";
        } catch (Exception e) {
            Log.w(TAG, "syncFromExternalLocked failed", e);
            return "External save sync skipped: " + e.getMessage();
        }
    }

    /** Never acquires SaveArchive.lock (Game holds it while running). */
    static String syncToExternal(Context context, String titleId) {
        return syncToExternal(context, titleId, false);
    }

    static String forcePushToExternal(Context context, String titleId) {
        return syncToExternal(context, titleId, true);
    }

    static String syncToExternal(Context context, String titleId, boolean force) {
        if (titleId == null || titleId.isEmpty()) return null;
        PokeZConfig cfg = PokeZConfig.load(context);
        if (cfg.externalSaveUri.isEmpty()) return null;
        try {
            File localMain = findMainSaveFile(context, titleId);
            if (!localMain.isFile() || localMain.length() == 0) {
                return force ? "No in-game save (main) found yet. Save in-game first." : null;
            }
            byte[] localBytes = readFileBytes(localMain);
            String localSha = SaveSyncLogic.sha256Hex(localBytes);

            Uri treeUri = Uri.parse(cfg.externalSaveUri);
            ContentResolver cr = context.getContentResolver();
            ExternalTarget target = resolveExternalTarget(cr, treeUri, titleId, true);
            if (target.extMain == null) return "Could not create external main save file.";

            byte[] extBytes = null;
            if (target.extMain.size > 0) {
                try (InputStream in = cr.openInputStream(target.extMain.uri)) {
                    if (in != null) extBytes = readAllStream(in);
                } catch (Exception ignored) {}
            }
            String extSha = (extBytes != null && extBytes.length > 0) ? SaveSyncLogic.sha256Hex(extBytes) : null;
            boolean freshPending = isFreshNewGamePending(context, titleId);

            if (extSha != null && extSha.equals(localSha)) {
                writeSyncMeta(context, titleId, cfg.externalSaveUri, localSha, target.useRootMain);
                if (freshPending) clearFreshNewGame(context, titleId);
                return null;
            }

            SyncMeta meta = readSyncMeta(context, titleId, cfg.externalSaveUri);
            String lastSha = meta != null ? meta.lastSyncedSha : null;
            SaveSyncLogic.Action decision = SaveSyncLogic.resolveAutomaticPush(
                    localSha, localMain.lastModified(), extSha, target.extMain.lastModified,
                    lastSha, force || freshPending);
            if (decision != SaveSyncLogic.Action.PUSH_LOCAL) {
                return null;
            }

            writeStreamTruncate(cr, target.extMain.uri, localBytes);
            writeSyncMeta(context, titleId, cfg.externalSaveUri, localSha, target.useRootMain);
            if (freshPending) clearFreshNewGame(context, titleId);
            String label = cfg.externalSaveLabel.isEmpty() ? "external folder" : cfg.externalSaveLabel;
            return "Synced save to " + SaveSyncLogic.displaySavePath(label, titleId, target.useRootMain)
                    + " (" + (localBytes.length / 1024) + " KB)";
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
        new Thread(() -> syncToExternal(app, titleId, false), "pokez-save-sync").start();
    }

    // =========================================================================
    // UNIFIED FOLDER PICKER, ACTIVITY RESULT & SAVE LOCATION DIALOG
    // =========================================================================
    static void launchFolderPicker(Activity activity, String titleId, boolean inGame, Runnable onChanged) {
        sPendingTitleId = titleId == null ? "" : titleId;
        sPendingInGame = inGame;
        sPendingOnChanged = onChanged == null ? null : new WeakReference<>(onChanged);

        Intent intent = new Intent(Intent.ACTION_OPEN_DOCUMENT_TREE);
        intent.addFlags(Intent.FLAG_GRANT_READ_URI_PERMISSION
                | Intent.FLAG_GRANT_WRITE_URI_PERMISSION
                | Intent.FLAG_GRANT_PERSISTABLE_URI_PERMISSION
                | Intent.FLAG_GRANT_PREFIX_URI_PERMISSION);
        try {
            activity.startActivityForResult(intent, REQ_PICK_SAVE_FOLDER);
        } catch (ActivityNotFoundException e) {
            Toast.makeText(activity, "No folder picker is available on this device.", Toast.LENGTH_LONG).show();
        }
    }

    static boolean handleActivityResult(Activity activity, int requestCode, int resultCode, Intent data) {
        if (requestCode != REQ_PICK_SAVE_FOLDER) return false;
        if (resultCode != Activity.RESULT_OK || data == null || data.getData() == null) return true;

        final Uri treeUri = data.getData();
        String selfAuthority = activity.getPackageName() + ".saves";
        if (selfAuthority.equals(treeUri.getAuthority())) {
            Toast.makeText(activity,
                    "Pick a public folder (like Documents or Download), not Pokémon Z's internal saves.",
                    Toast.LENGTH_LONG).show();
            return true;
        }

        try {
            activity.getContentResolver().takePersistableUriPermission(
                    treeUri, Intent.FLAG_GRANT_READ_URI_PERMISSION | Intent.FLAG_GRANT_WRITE_URI_PERMISSION);
        } catch (SecurityException ignored) {}

        final PokeZConfig cfg;
        try {
            cfg = PokeZConfig.load(activity);
            cfg.externalSaveUri = treeUri.toString();
            cfg.externalSaveLabel = describeTreeUri(activity, treeUri);
            cfg.save(activity);
        } catch (Exception e) {
            Toast.makeText(activity, "Cannot save folder setting: " + e.getMessage(), Toast.LENGTH_LONG).show();
            return true;
        }

        final String titleId = sPendingTitleId != null ? sPendingTitleId : "";
        final boolean inGame = sPendingInGame;
        final WeakReference<Runnable> changedRef = sPendingOnChanged;
        notifyFolderChanged();

        if (titleId.isEmpty()) {
            Toast.makeText(activity, "Save location folder set: " + cfg.externalSaveLabel, Toast.LENGTH_LONG).show();
            runOnUi(activity, () -> {
                Runnable cb = changedRef != null ? changedRef.get() : null;
                if (cb != null) cb.run();
            });
            return true;
        }

        final Context app = activity.getApplicationContext();
        new Thread(() -> performInitialFolderSync(activity, app, cfg, titleId, inGame, changedRef),
                "pokez-folder-init").start();
        return true;
    }

    private static void performInitialFolderSync(
            Activity activity, Context app, PokeZConfig cfg, String titleId, boolean inGame,
            WeakReference<Runnable> changedRef) {
        try {
            File localMain = findMainSaveFile(app, titleId);
            byte[] localBytes = (localMain.isFile() && localMain.length() > 0) ? readFileBytes(localMain) : null;
            String localSha = SaveSyncLogic.sha256Hex(localBytes);
            long localMtime = localBytes != null ? localMain.lastModified() : 0L;

            Uri treeUri = Uri.parse(cfg.externalSaveUri);
            ContentResolver cr = app.getContentResolver();
            ExternalTarget existingTarget = resolveExternalTarget(cr, treeUri, titleId, false);
            byte[] extBytes = null;
            long extMtime = 0L;
            if (existingTarget.extMain != null && !existingTarget.extMain.isDir && existingTarget.extMain.size > 0) {
                extMtime = existingTarget.extMain.lastModified;
                try (InputStream in = cr.openInputStream(existingTarget.extMain.uri)) {
                    if (in != null) extBytes = readAllStream(in);
                } catch (Exception ignored) {}
            }
            String extSha = (extBytes != null && extBytes.length > 0) ? SaveSyncLogic.sha256Hex(extBytes) : null;
            String displayPath = SaveSyncLogic.displaySavePath(
                    cfg.externalSaveLabel, titleId, existingTarget.useRootMain);

            if (localSha == null && extSha == null) {
                runOnUi(activity, () -> {
                    Toast.makeText(activity,
                            "Save folder set: " + displayPath + " (saves here automatically)",
                            Toast.LENGTH_LONG).show();
                    notifyFolderChanged();
                    Runnable cb = changedRef != null ? changedRef.get() : null;
                    if (cb != null) cb.run();
                });
                return;
            }

            if (localSha != null && extSha == null) {
                String res = forcePushToExternal(app, titleId);
                String msg = (res != null && res.startsWith("Synced save to "))
                        ? "Save exported to " + SaveSyncLogic.displaySavePath(
                                cfg.externalSaveLabel, titleId,
                                readSyncMeta(app, titleId, cfg.externalSaveUri) != null
                                        && readSyncMeta(app, titleId, cfg.externalSaveUri).useRootMain)
                                + " (" + (localBytes.length / 1024) + " KB) — ready for PKForge!"
                        : (res != null ? res : "Save folder linked.");
                runOnUi(activity, () -> {
                    Toast.makeText(activity, msg, Toast.LENGTH_LONG).show();
                    notifyFolderChanged();
                    Runnable cb = changedRef != null ? changedRef.get() : null;
                    if (cb != null) cb.run();
                });
                return;
            }

            if (localSha == null && extSha != null) {
                if (!inGame) {
                    String res = forcePullFromExternal(app, titleId);
                    String msg = res != null ? res : "Imported save from " + displayPath;
                    runOnUi(activity, () -> {
                        Toast.makeText(activity, msg, Toast.LENGTH_LONG).show();
                        notifyFolderChanged();
                        Runnable cb = changedRef != null ? changedRef.get() : null;
                        if (cb != null) cb.run();
                    });
                } else {
                    runOnUi(activity, () -> {
                        Toast.makeText(activity,
                                "Linked " + displayPath + ". Exit to Title Screen to import folder save.",
                                Toast.LENGTH_LONG).show();
                        notifyFolderChanged();
                    });
                }
                return;
            }

            if (localSha.equals(extSha)) {
                writeSyncMeta(app, titleId, cfg.externalSaveUri, localSha, existingTarget.useRootMain);
                runOnUi(activity, () -> {
                    Toast.makeText(activity, "Folder linked: " + displayPath + " (already in sync)", Toast.LENGTH_LONG).show();
                    notifyFolderChanged();
                    Runnable cb = changedRef != null ? changedRef.get() : null;
                    if (cb != null) cb.run();
                });
                return;
            }

            // Both exist and differ: ask user before overwriting either side!
            final String fDisplayPath = displayPath;
            final String localStamp = formatStamp(localMtime, localBytes.length);
            final String extStamp = formatStamp(extMtime, extBytes.length);
            runOnUi(activity, () -> {
                notifyFolderChanged();
                if (activity.isFinishing() || activity.isDestroyed()) return;
                Palette pal = new Palette(activity);
                String body = "A save file already exists in:\n" + fDisplayPath
                        + "\n\n• App save: " + localStamp
                        + "\n• Folder save: " + extStamp
                        + (inGame
                                ? "\n\nNote: While a game is running you can export your current save or keep the folder linked (exit to Title Screen to import the folder save)."
                                : "\n\nChoose which save to keep:");
                AlertDialog.Builder b = new AlertDialog.Builder(activity, pal.dialogTheme())
                        .setTitle("Save Found in Chosen Folder")
                        .setMessage(body);
                if (!inGame) {
                    b.setPositiveButton("Use Folder Save (Import)", (d, w) ->
                            new Thread(() -> {
                                String msg = forcePullFromExternal(app, titleId);
                                runOnUi(activity, () -> {
                                    Toast.makeText(activity, msg != null ? msg : "Imported folder save.", Toast.LENGTH_LONG).show();
                                    notifyFolderChanged();
                                    Runnable cb = changedRef != null ? changedRef.get() : null;
                                    if (cb != null) cb.run();
                                });
                            }, "pokez-folder-pull").start());
                    b.setNeutralButton("Export App Save to Folder", (d, w) ->
                            new Thread(() -> {
                                String msg = forcePushToExternal(app, titleId);
                                runOnUi(activity, () -> {
                                    Toast.makeText(activity, msg != null ? msg : "Exported app save.", Toast.LENGTH_LONG).show();
                                    notifyFolderChanged();
                                    Runnable cb = changedRef != null ? changedRef.get() : null;
                                    if (cb != null) cb.run();
                                });
                            }, "pokez-folder-push").start());
                    b.setNegativeButton("Decide Later", (d, w) -> {
                        Runnable cb = changedRef != null ? changedRef.get() : null;
                        if (cb != null) cb.run();
                    });
                } else {
                    b.setPositiveButton("Export Current Save to Folder", (d, w) ->
                            new Thread(() -> {
                                String msg = forcePushToExternal(app, titleId);
                                runOnUi(activity, () -> {
                                    Toast.makeText(activity, msg != null ? msg : "Exported current save.", Toast.LENGTH_LONG).show();
                                    notifyFolderChanged();
                                });
                            }, "pokez-folder-push").start());
                    b.setNegativeButton("Keep Linked", null);
                }
                AlertDialog dlg = b.create();
                dlg.show();
                pal.dialog(dlg, false);
            });
        } catch (Exception e) {
            Log.w(TAG, "performInitialFolderSync failed", e);
            runOnUi(activity, () -> {
                Toast.makeText(activity, "Folder linked, initial sync note: " + e.getMessage(), Toast.LENGTH_LONG).show();
                notifyFolderChanged();
            });
        }
    }

    static void resetExternalFolder(Context context, String titleId, Runnable onChanged) {
        PokeZConfig cfg = PokeZConfig.load(context);
        String oldUri = cfg.externalSaveUri;
        cfg.externalSaveUri = "";
        cfg.externalSaveLabel = "";
        try {
            cfg.save(context);
        } catch (IOException e) {
            Log.w(TAG, "resetExternalFolder save failed", e);
        }
        deleteSyncMeta(context, titleId);
        if (oldUri != null && !oldUri.isEmpty()) {
            try {
                context.getContentResolver().releasePersistableUriPermission(
                        Uri.parse(oldUri),
                        Intent.FLAG_GRANT_READ_URI_PERMISSION | Intent.FLAG_GRANT_WRITE_URI_PERMISSION);
            } catch (Exception ignored) {}
        }
        notifyFolderChanged();
        if (onChanged != null) onChanged.run();
    }

    static void notifyFolderChanged() {
        PokeZCompanion.refreshSaveFolderUi();
        SettingsDialog.refreshSaveFolder();
        PokeZMenuHub.refreshSaveFolder();
    }

    static void showSaveLocationDialog(
            Activity activity, Palette p, String titleId, boolean inGame, Runnable onChanged) {
        PokeZConfig cfg = PokeZConfig.load(activity);
        boolean hasFolder = !cfg.externalSaveUri.isEmpty();
        String syncedPath = describeSyncedPath(activity, titleId);

        StringBuilder msg = new StringBuilder();
        if (hasFolder) {
            msg.append("Public folder: ").append(cfg.externalSaveLabel.isEmpty() ? "(selected)" : cfg.externalSaveLabel);
            msg.append("\nSynced file: ").append(syncedPath);
        } else {
            msg.append("Current location: Internal app storage (private)");
            msg.append("\n\nChoose a public folder (such as Documents/PokemonZ or Download/PokemonZ) so PKForge can directly open and edit your raw 415 KB Gen 6 'main' save.");
        }
        msg.append("\n\nTip: Saves auto-sync on launch, after saving, and on exit. Exit to the Title Screen before editing 'main' in PKForge so changes reload cleanly.");

        AlertDialog.Builder dlg = new AlertDialog.Builder(activity, p.dialogTheme())
                .setTitle("Save Location Folder (PKForge)")
                .setMessage(msg.toString());

        java.util.ArrayList<String> actions = new java.util.ArrayList<>();
        java.util.ArrayList<Runnable> handlers = new java.util.ArrayList<>();

        actions.add(hasFolder ? "Change Public Folder…" : "Choose Public Folder…");
        handlers.add(() -> launchFolderPicker(activity, titleId, inGame, onChanged));

        if (hasFolder && titleId != null && !titleId.isEmpty()) {
            actions.add("Sync Now (Two-Way)");
            handlers.add(() -> runManualSyncFromDialog(activity, titleId, inGame, onChanged));

            actions.add("Export App Save to Folder");
            handlers.add(() -> new Thread(() -> {
                String res = forcePushToExternal(activity.getApplicationContext(), titleId);
                runOnUi(activity, () -> {
                    Toast.makeText(activity, res != null ? res : "External save is already identical.", Toast.LENGTH_LONG).show();
                    notifyFolderChanged();
                    if (onChanged != null) onChanged.run();
                });
            }, "pokez-force-push").start());

            if (!inGame) {
                actions.add("Import Save from Folder");
                handlers.add(() -> confirmForceImport(activity, p, titleId, onChanged));
            }
        }

        if (hasFolder) {
            actions.add("Reset to Internal Storage");
            handlers.add(() -> {
                resetExternalFolder(activity, titleId, onChanged);
                Toast.makeText(activity, "Reverted to internal app save storage.", Toast.LENGTH_SHORT).show();
            });
        }

        dlg.setItems(actions.toArray(new String[0]), (d, which) -> handlers.get(which).run());
        dlg.setNegativeButton("Close", null);
        AlertDialog dialog = dlg.create();
        dialog.show();
        p.dialog(dialog, false);
    }

    private static void confirmForceImport(
            Activity activity, Palette p, String titleId, Runnable onChanged) {
        AlertDialog ask = new AlertDialog.Builder(activity, p.dialogTheme())
                .setTitle("Import Save from Folder?")
                .setMessage("This copies the 'main' save from your public folder into Pokémon Z.\n\nA backup of your current internal save will be saved automatically first.")
                .setPositiveButton("Import Save", (d, w) -> new Thread(() -> {
                    String res = forcePullFromExternal(activity.getApplicationContext(), titleId);
                    runOnUi(activity, () -> {
                        Toast.makeText(activity, res != null ? res : "Save already matches folder.", Toast.LENGTH_LONG).show();
                        notifyFolderChanged();
                        if (onChanged != null) onChanged.run();
                    });
                }, "pokez-force-pull").start())
                .setNegativeButton("Cancel", null)
                .create();
        ask.show();
        p.dialog(ask, false);
    }

    private static void runManualSyncFromDialog(
            Activity activity, String titleId, boolean inGame, Runnable onChanged) {
        final Context app = activity.getApplicationContext();
        new Thread(() -> {
            String msg;
            if (inGame) {
                String pushed = syncToExternal(app, titleId, true);
                msg = pushed != null ? pushed : "Public folder save is already up to date.";
            } else {
                String pulled = syncFromExternal(app, titleId, false);
                String pushed = pulled == null ? syncToExternal(app, titleId, false) : null;
                msg = pulled != null ? pulled : (pushed != null ? pushed : "External PKForge save already up to date.");
            }
            final String finalMsg = msg;
            runOnUi(activity, () -> {
                Toast.makeText(activity, finalMsg, Toast.LENGTH_LONG).show();
                notifyFolderChanged();
                if (onChanged != null) onChanged.run();
            });
        }, "pokez-manual-sync").start();
    }

    private static void runOnUi(Activity activity, Runnable r) {
        if (Looper.myLooper() == Looper.getMainLooper()) {
            r.run();
        } else if (activity != null && !activity.isFinishing()) {
            activity.runOnUiThread(r);
        } else {
            new Handler(Looper.getMainLooper()).post(r);
        }
    }

    private static String formatStamp(long mtimeMs, long bytes) {
        String sizeStr = (bytes / 1024) + " KB";
        if (mtimeMs <= 0) return sizeStr + " (timestamp unavailable)";
        String when = new SimpleDateFormat("yyyy-MM-dd HH:mm", Locale.getDefault()).format(new Date(mtimeMs));
        return when + " · " + sizeStr;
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

    private static void writeStreamTruncate(ContentResolver cr, Uri uri, byte[] data) throws IOException {
        OutputStream out;
        try {
            out = cr.openOutputStream(uri, "wt");
        } catch (IllegalArgumentException e) {
            out = cr.openOutputStream(uri, "w");
        }
        if (out == null) throw new IOException("External save stream could not be opened.");
        try (OutputStream stream = out) {
            stream.write(data);
            stream.flush();
        }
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

    static byte[] readFileBytes(File file) throws IOException {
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

    static void writeFileAtomic(File dest, byte[] data, long lastModifiedMs) throws IOException {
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
