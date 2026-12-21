package io.github.zakuro.android;

/**
 * Host unit tests for SaveSyncLogic (pure Java, no Android runtime required).
 */
public final class SaveSyncLogicCheck {
    private static void check(boolean cond, String msg) {
        if (!cond) throw new AssertionError(msg);
    }

    public static void main(String[] args) {
        String tidX = "0004000000055D00";

        // 1. sha256Hex
        String hEmpty = SaveSyncLogic.sha256Hex(new byte[0]);
        check("e3b0c44298fc1c149afbf4c8996fb92427ae41e4649b934ca495991b7852b855".equals(hEmpty),
                "empty sha256 mismatch: " + hEmpty);
        check(SaveSyncLogic.sha256Hex(null) == null, "null sha256 must be null");

        String shaA = SaveSyncLogic.utf8Sha256Hex("save-state-A");
        String shaB = SaveSyncLogic.utf8Sha256Hex("save-state-B");
        String shaC = SaveSyncLogic.utf8Sha256Hex("save-state-C");

        // 2. shouldUseRootMain
        check(!SaveSyncLogic.shouldUseRootMain("primary:Documents/PokemonZ", tidX, false, false),
                "Empty folder should use <titleId>/main");
        check(SaveSyncLogic.shouldUseRootMain("primary:Documents/PokemonZ/" + tidX, tidX, false, false),
                "Folder named <titleId> should use root main");
        check(SaveSyncLogic.shouldUseRootMain("primary:0004000000055d00/", tidX, false, false),
                "Case-insensitive trailing-slash <titleId> folder should use root main");
        check(SaveSyncLogic.shouldUseRootMain("primary:PKForge", tidX, false, true),
                "Existing folder with root main and no <titleId> subdir should use root main");
        check(!SaveSyncLogic.shouldUseRootMain("primary:PKForge", tidX, true, true),
                "Folder containing <titleId> subdir should keep <titleId>/main even if root main exists");

        // 3. decideSync
        check(SaveSyncLogic.decideSync(null, 0, null, 0, null) == SaveSyncLogic.Action.NONE,
                "Neither present -> NONE");
        check(SaveSyncLogic.decideSync(null, 0, shaA, 1000, null) == SaveSyncLogic.Action.PULL_EXTERNAL,
                "External only -> PULL_EXTERNAL");
        check(SaveSyncLogic.decideSync(shaA, 1000, null, 0, null) == SaveSyncLogic.Action.PUSH_LOCAL,
                "Local only -> PUSH_LOCAL");
        check(SaveSyncLogic.decideSync(shaA, 1000, shaA, 5000, shaB) == SaveSyncLogic.Action.NONE,
                "Identical bytes -> NONE even with diff mtimes");
        check(SaveSyncLogic.decideSync(shaA, 5000, shaB, 0, shaA) == SaveSyncLogic.Action.PULL_EXTERNAL,
                "Only PKForge changed (even with extMtime=0/skewed) -> PULL_EXTERNAL");
        check(SaveSyncLogic.decideSync(shaB, 1050, shaA, 1000, shaA) == SaveSyncLogic.Action.PUSH_LOCAL,
                "Only local changed within 50ms -> PUSH_LOCAL");
        check(SaveSyncLogic.decideSync(shaB, 2000, shaC, 2100, shaA) == SaveSyncLogic.Action.CONFLICT,
                "Both changed -> CONFLICT");
        check(SaveSyncLogic.decideSync(shaA, 2000, shaB, 2100, null) == SaveSyncLogic.Action.CONFLICT,
                "First link with differing saves -> CONFLICT");

        // 4. resolveAutomaticPull
        check(SaveSyncLogic.resolveAutomaticPull(shaA, 9000, shaB, 100, shaA) == SaveSyncLogic.Action.PULL_EXTERNAL,
                "Auto pull must import PKForge-only edit even when SAF mtime is stale/skewed");
        check(SaveSyncLogic.resolveAutomaticPull(shaB, 1000, shaA, 9000, shaA) == SaveSyncLogic.Action.NONE,
                "Auto pull must NOT overwrite newer local-only changes with base ext save");
        check(SaveSyncLogic.resolveAutomaticPull(shaB, 1000, shaC, 5000, shaA) == SaveSyncLogic.Action.PULL_EXTERNAL,
                "Conflict with strictly newer external mtime -> PULL_EXTERNAL");
        check(SaveSyncLogic.resolveAutomaticPull(shaB, 5000, shaC, 5500, null) == SaveSyncLogic.Action.NONE,
                "First-link conflict within slop -> NONE (require user choice)");
        check(SaveSyncLogic.resolveAutomaticPull(null, 0, shaA, 9000, null, true) == SaveSyncLogic.Action.NONE,
                "Pending fresh New Game must NEVER resurrect external save when local is absent");
        check(SaveSyncLogic.resolveAutomaticPull(shaB, 1000, shaA, 9000, null, true) == SaveSyncLogic.Action.NONE,
                "Pending fresh New Game must NEVER overwrite brand-new local save with old external save");

        // 5. resolveAutomaticPush
        check(SaveSyncLogic.resolveAutomaticPush(shaA, 5000, shaA, 1000, shaB, true) == SaveSyncLogic.Action.NONE,
                "Identical bytes -> NONE even when forced");
        check(SaveSyncLogic.resolveAutomaticPush(shaB, 1050, shaA, 1000, shaA, false) == SaveSyncLogic.Action.PUSH_LOCAL,
                "Local-only edit within slop -> PUSH_LOCAL (no silent skip)");
        check(SaveSyncLogic.resolveAutomaticPush(shaA, 9000, shaB, 100, shaA, false) == SaveSyncLogic.Action.NONE,
                "Auto push must NEVER clobber unimported PKForge-only edit");
        check(SaveSyncLogic.resolveAutomaticPush(shaA, 1000, shaB, 9000, shaA, true) == SaveSyncLogic.Action.PUSH_LOCAL,
                "Forced push must overwrite differing external save");
        check(SaveSyncLogic.resolveAutomaticPush(shaB, 1000, shaA, 9000, null, true) == SaveSyncLogic.Action.PUSH_LOCAL,
                "Fresh New Game forced push must export newly saved game over old external save");

        // 6. displaySavePath
        check("Documents/PokemonZ/0004000000055D00/main".equals(
                SaveSyncLogic.displaySavePath("Documents/PokemonZ/", tidX, false)),
                "displaySavePath subdir format");
        check("Documents/0004000000055D00/main".equals(
                SaveSyncLogic.displaySavePath("Documents/0004000000055D00", tidX, true)),
                "displaySavePath root format");

        System.out.println("SaveSyncLogicCheck: ALL TESTS PASSED");
    }
}
