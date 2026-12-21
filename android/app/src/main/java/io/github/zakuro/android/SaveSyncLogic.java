package io.github.zakuro.android;

import java.nio.charset.StandardCharsets;
import java.security.MessageDigest;
import java.security.NoSuchAlgorithmException;
import java.util.Locale;

/**
 * Pure-Java 3-way save sync decision logic for raw Gen 6 `main` saves (415,232 B).
 * Kept free of `android.*` imports so it can be unit tested directly on the host JVM.
 */
final class SaveSyncLogic {
    static final long MTIME_SLOP_MS = 1500L;
    private static final char[] HEX = "0123456789abcdef".toCharArray();

    enum Action {
        NONE,
        PULL_EXTERNAL,
        PUSH_LOCAL,
        CONFLICT
    }

    private SaveSyncLogic() {}

    static String sha256Hex(byte[] data) {
        if (data == null) return null;
        try {
            MessageDigest md = MessageDigest.getInstance("SHA-256");
            byte[] digest = md.digest(data);
            char[] out = new char[digest.length * 2];
            for (int i = 0; i < digest.length; i++) {
                int v = digest[i] & 0xFF;
                out[i * 2] = HEX[v >>> 4];
                out[i * 2 + 1] = HEX[v & 0x0F];
            }
            return new String(out);
        } catch (NoSuchAlgorithmException e) {
            throw new IllegalStateException("SHA-256 unavailable", e);
        }
    }

    static String utf8Sha256Hex(String text) {
        return text == null ? null : sha256Hex(text.getBytes(StandardCharsets.UTF_8));
    }

    /**
     * Determines whether `main` should live directly at the chosen folder root
     * (`<folder>/main`) vs inside `<folder>/<titleId>/main`.
     * Uses root `main` only when the chosen folder itself is named `<titleId>`,
     * or already contains a root `main` file without a `<titleId>` subfolder.
     */
    static boolean shouldUseRootMain(
            String treeDocId, String titleId, boolean hasTitleSubdir, boolean hasRootMain) {
        if (titleId == null || titleId.isEmpty()) return true;
        String cleanTitle = titleId.trim().toUpperCase(Locale.ROOT);
        if (treeDocId != null && !treeDocId.isEmpty()) {
            String tail = treeDocId;
            int colon = tail.lastIndexOf(':');
            if (colon >= 0) tail = tail.substring(colon + 1);
            while (tail.endsWith("/") || tail.endsWith("\\")) {
                tail = tail.substring(0, tail.length() - 1);
            }
            int slash = Math.max(tail.lastIndexOf('/'), tail.lastIndexOf('\\'));
            if (slash >= 0) tail = tail.substring(slash + 1);
            if (tail.trim().toUpperCase(Locale.ROOT).equals(cleanTitle)) {
                return true;
            }
        }
        return hasRootMain && !hasTitleSubdir;
    }

    /**
     * 3-way hash comparison between local `main`, external SAF `main`, and the
     * SHA-256 digest last known to be in sync between them.
     */
    static Action decideSync(
            String localSha, long localMtime, String extSha, long extMtime, String lastSyncedSha) {
        if (localSha == null && extSha == null) return Action.NONE;
        if (localSha == null) return Action.PULL_EXTERNAL;
        if (extSha == null) return Action.PUSH_LOCAL;
        if (localSha.equals(extSha)) return Action.NONE;

        if (lastSyncedSha != null && !lastSyncedSha.isEmpty()) {
            boolean localMatchesBase = localSha.equals(lastSyncedSha);
            boolean extMatchesBase = extSha.equals(lastSyncedSha);
            if (localMatchesBase && !extMatchesBase) return Action.PULL_EXTERNAL;
            if (!localMatchesBase && extMatchesBase) return Action.PUSH_LOCAL;
            return Action.CONFLICT;
        }
        return Action.CONFLICT;
    }

    /**
     * Decides whether an automatic pull (on Launcher resume / Game launch) should overwrite
     * the local `main` save with the external SAF `main` save.
     */
    static Action resolveAutomaticPull(
            String localSha, long localMtime, String extSha, long extMtime, String lastSyncedSha) {
        return resolveAutomaticPull(localSha, localMtime, extSha, extMtime, lastSyncedSha, false);
    }

    static Action resolveAutomaticPull(
            String localSha, long localMtime, String extSha, long extMtime,
            String lastSyncedSha, boolean freshNewGamePending) {
        if (freshNewGamePending) return Action.NONE;
        Action base = decideSync(localSha, localMtime, extSha, extMtime, lastSyncedSha);
        if (base == Action.PULL_EXTERNAL) return Action.PULL_EXTERNAL;
        if (base == Action.CONFLICT && extMtime > localMtime + MTIME_SLOP_MS) {
            return Action.PULL_EXTERNAL;
        }
        return Action.NONE;
    }

    /**
     * Decides whether an automatic or forced push should write local `main` out to SAF.
     * Never clobbers unimported PKForge edits during an unforced automatic push.
     */
    static Action resolveAutomaticPush(
            String localSha, long localMtime, String extSha, long extMtime,
            String lastSyncedSha, boolean force) {
        if (localSha == null) return Action.NONE;
        if (extSha != null && localSha.equals(extSha)) return Action.NONE;
        if (force) return Action.PUSH_LOCAL;

        Action base = decideSync(localSha, localMtime, extSha, extMtime, lastSyncedSha);
        if (base == Action.PUSH_LOCAL) return Action.PUSH_LOCAL;
        if (base == Action.PULL_EXTERNAL) return Action.NONE;
        if (base == Action.CONFLICT && !(extMtime > localMtime + MTIME_SLOP_MS)) {
            return Action.PUSH_LOCAL;
        }
        return Action.NONE;
    }

    static String displaySavePath(String folderLabel, String titleId, boolean useRootMain) {
        String label = (folderLabel == null || folderLabel.trim().isEmpty())
                ? "Chosen Folder"
                : folderLabel.trim();
        while (label.endsWith("/") && label.length() > 1) {
            label = label.substring(0, label.length() - 1);
        }
        if (useRootMain || titleId == null || titleId.trim().isEmpty()) {
            return label + "/main";
        }
        return label + "/" + titleId.trim() + "/main";
    }
}
