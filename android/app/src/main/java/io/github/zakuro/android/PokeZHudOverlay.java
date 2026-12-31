package io.github.zakuro.android;

import android.app.Activity;
import android.app.AlertDialog;
import android.app.Dialog;
import android.content.Context;
import android.graphics.Bitmap;
import android.graphics.Canvas;
import android.graphics.Color;
import android.graphics.Paint;
import android.graphics.Rect;
import android.graphics.RectF;
import android.graphics.Typeface;
import android.graphics.drawable.ColorDrawable;
import android.graphics.drawable.GradientDrawable;
import android.os.Handler;
import android.os.Looper;
import android.os.SystemClock;
import android.text.Editable;
import android.text.InputFilter;
import android.text.TextUtils;
import android.text.TextWatcher;
import android.util.SparseArray;
import android.view.Gravity;
import android.view.KeyEvent;
import android.view.MotionEvent;
import android.view.View;
import android.view.Window;
import android.view.WindowManager;
import android.view.inputmethod.EditorInfo;
import android.view.inputmethod.InputMethodManager;
import android.widget.Button;
import android.widget.EditText;
import android.widget.FrameLayout;
import android.widget.ImageView;
import android.widget.LinearLayout;
import android.widget.ScrollView;
import android.widget.TextView;
import android.widget.Toast;
import java.io.File;
import java.nio.charset.StandardCharsets;
import java.util.ArrayList;
import java.util.HashSet;
import java.util.LinkedHashMap;
import java.util.List;
import java.util.Locale;
import java.util.Map;
import java.util.Set;
import org.json.JSONArray;
import org.json.JSONObject;

/**
 * Runtime overlay manager for:
 * 1) Top-left collapsible 3-screen PiP HUD (Radar / Eggs / Party), and
 * 2) Non-touchable Gen 6 Battle Type-Effectiveness Dock in the combat bottom band.
 */
final class PokeZHudOverlay {
    private static final int KALOS_NAVY = 0xff18325a;
    private static final int KALOS_BLUE = 0xff2563eb;
    private static final int KALOS_GOLD = 0xffeab308;

    private static final String[] TYPE_SHORT = {
        "NRM", "FGT", "FLY", "POI", "GRD", "RCK", "BUG", "GHS", "STL",
        "FIR", "WTR", "GRS", "ELC", "PSY", "ICE", "DRG", "DRK", "FRY"
    };

    private static final int[] TYPE_COLORS = {
        0xffa8a77a, 0xffc22e28, 0xffa98ff3, 0xffa33ea1, 0xffe2bf65, 0xffb6a136,
        0xffa6b91a, 0xff735797, 0xffb7b7ce, 0xffee8130, 0xff6390f0, 0xff7ac74c,
        0xfff7d02c, 0xfff95587, 0xff96d9d6, 0xff6f35fc, 0xff705746, 0xffd685ad
    };

    private static final String[] NATURES = {
        "Hardy", "Lonely", "Brave", "Adamant", "Naughty",
        "Bold", "Docile", "Relaxed", "Impish", "Lax",
        "Timid", "Hasty", "Serious", "Jolly", "Naive",
        "Modest", "Mild", "Quiet", "Bashful", "Rash",
        "Calm", "Gentle", "Sassy", "Careful", "Quirky"
    };

    private static boolean isFacilityRestrictedSpecies(int sp) {
        return sp == 150 || sp == 249 || sp == 250 || sp == 382 || sp == 383 || sp == 384
                || sp == 483 || sp == 484 || sp == 487 || sp == 643 || sp == 644 || sp == 646
                || sp == 716 || sp == 717 || sp == 718;
    }

    interface HostActions {
        void openCompanion(int initialTab);
        void openWardrobe();
        void openEmulatorSettings();
        void openMenuHub(int initialTab, boolean openedByXButton);
        void setShieldHeld(boolean held);
    }

    private final Activity activity;
    private final String titleId;
    private final HostActions hostActions;

    private PokeZConfig cfg;
    private final SparseArray<JSONObject> speciesById = new SparseArray<>();
    private final SparseArray<JSONObject> moveById = new SparseArray<>();
    private final SparseArray<JSONObject> zoneById = new SparseArray<>();
    private final SparseArray<String> zoneNames = new SparseArray<>();
    private final SparseArray<String> itemNames = new SparseArray<>();
    private final SparseArray<String> itemDescs = new SparseArray<>();
    private final SparseArray<String> moveDescs = new SparseArray<>();
    private final SparseArray<String> abilityNames = new SparseArray<>();
    private final Handler handler = new Handler(Looper.getMainLooper());
    private final Set<Integer> caughtSet = new HashSet<>();
    private final Set<Integer> seenSet = new HashSet<>();
    private volatile boolean dexReady = false;
    private long lastDexCheckMs = 0L;

    private final LinearLayout locationRoot;
    private final LinearLayout pipRoot;
    private final LinearLayout battleTopRoot;
    private final LinearLayout battleRoot;
    private final LinearLayout repelRoot;
    private final LinearLayout xMenuRoot;
    private final LinearLayout townMapTopRoot;
    private final LinearLayout townMapRightRoot;
    private final LinearLayout townMapBottomRoot;
    private final TownMapRingView townMapRingView;
    private int pipScreen = 0; // 0=MINI-MAP, 1=RADAR, 2=DAY CARE / EGGS
    private int selectedBallId = 4;
    private String lastLiveJson = "";
    private JSONObject lastLiveObj;
    private final PokeZMapView pipMapView;
    private TextView pipMapTitleTv;
    private String lastMapJson = "";
    private JSONObject lastMapObj;
    private int lastPipShellState = -1;
    private int lastPipRepelBadge = -1;
    private int fastMapTickCount = 0;
    private final float[] fastPoseBuf = new float[5];
    private final float[] fastNpcBuf = new float[128 * 6];
    private final float[] fastWildBuf = new float[16 * 5];
    private final byte[] fastEventFlagsBuf = new byte[416];

    private int lastUiBits = 0;
    private boolean uiInBattle = false;
    private boolean uiXMenuOpen = false;
    private boolean uiRawBottomVisible = false;
    private boolean uiMacroBusy = false;
    private boolean uiInTownMap = false;
    private boolean uiTownMapFlyMode = false;
    private int uiSceneCode = 0;
    private boolean uiOverworldReady = false;
    private int uiBattlePromptState = 0;
    private boolean uiAmieStitched = false;
    private boolean uiArenaTopHud = true;
    private boolean uiRawOverworld = false;
    private boolean uiAmieSwitchScreen = false;
    private boolean uiPssSubscreen = false;
    private boolean uiDualPreviewExpanded = false;
    private boolean amieShowStats = false;
    private int sheet3PartySlot = 0;
    private int townMapFilter = KalosTownMapData.FILTER_ALL;
    private KalosTownMapData.KalosNode selectedTownNode = null;
    private final int[] lastTownMapRect = new int[]{-1, -1, -1, -1, -1, -1};
    private final int[] lastTopRect = new int[]{-1, -1, -1, -1};
    private int lastTownTouchSeq = -1;
    private boolean megaArmed = false;
    private int pendingTargetMoveSlot = -1;
    private boolean pendingTargetMega = false;
    private int pendingTargetActorPos = -1;
    private int pendingTargetActorSpecies = 0;
    private boolean battlePartyOpen = false;
    private boolean battleDeckCollapsed = false;
    private boolean battleTopShown = true;
    private String lastBattleDockSig = null;
    private int battleTickCount = 0;
    private boolean xMenuHmOpen = false;
    private float pipSwipeStartX = 0f;
    private Dialog strInputDialog = null;
    private int lastStrInputSessionId = 0;
    private Dialog introOverlayDialog = null;
    private String lastIntroOverlayKey = "";
    private int confirmedLangSession = -1;
    private long confirmedLangAtMs = 0L;
    private int introSelectedStarterIdx = -1;
    private int introSelectedLangId = 2;
    private int introSelectedSkin = 0;
    private Dialog facilityOverlayDialog = null;
    private int uiFacilityKind = 0;
    private String lastFacilityOverlayKey = "";
    private int facilitySelectedIdx = 0;
    private Dialog battlePartyDialog = null;
    private int battlePartySelectedIdx = 0;
    private boolean battlePartySummaryOpen = false;
    private String lastBattlePartyKey = "";
    private Dialog battleBagDialog = null;
    private int battleBagPocket = 0; // 0=HP/PP, 1=Status, 2=Balls, 3=Battle Items
    private int salonSwatchIdx = 0;
    private int battleBagSelectedItemId = -1;
    private int battleBagTargetMode = 0; // 0=Browse, 1=Party Picker, 2=Move PP Picker
    private int battleBagTargetSlot = 0;
    private JSONObject lastBattleBagObj = null;
    private String lastBattleBagKey = "";
    private boolean uiWazaForgetLive = false;
    private Dialog battleMoveForgetDialog = null;
    private String lastMoveForgetKey = "";
    private int moveForgetSelectedIdx = 0;
    private long wazaForgetSentAtMs = 0L;
    private boolean hudSoftPauseActive = false;
    private boolean replacingOverlayDialog = false;

    private void setHudSoftPause(boolean active) {
        if (hudSoftPauseActive == active) return;
        hudSoftPauseActive = active;
        if (activity instanceof Game) {
            ((Game) activity).setHudSoftPause(active);
        }
    }

    private void syncOverlaySoftPause() {
        if (replacingOverlayDialog) return;
        boolean anyOpen = (battlePartyDialog != null && battlePartyDialog.isShowing())
                || (battleBagDialog != null && battleBagDialog.isShowing())
                || (battleMoveForgetDialog != null && battleMoveForgetDialog.isShowing())
                || (facilityOverlayDialog != null && facilityOverlayDialog.isShowing());
        setHudSoftPause(anyOpen);
    }

    PokeZHudOverlay(Activity activity, String titleId, HostActions hostActions) {
        this.activity = activity;
        this.titleId = titleId == null ? "" : titleId.toUpperCase(Locale.ROOT);
        this.hostActions = hostActions;
        this.cfg = PokeZConfig.load(activity);
        this.selectedBallId = this.cfg.lastPokeballId;

        this.locationRoot = new LinearLayout(activity);
        this.locationRoot.setOrientation(LinearLayout.HORIZONTAL);
        this.locationRoot.setVisibility(View.GONE);

        this.pipRoot = new LinearLayout(activity);
        this.pipRoot.setOrientation(LinearLayout.VERTICAL);
        this.pipRoot.setGravity(Gravity.END);
        this.pipRoot.setVisibility(View.GONE);

        this.battleTopRoot = new LinearLayout(activity);
        this.battleTopRoot.setOrientation(LinearLayout.HORIZONTAL);
        this.battleTopRoot.setGravity(Gravity.TOP);
        this.battleTopRoot.setVisibility(View.GONE);

        this.pipMapView = new PokeZMapView(activity);
        this.pipMapView.setMiniMode(true);

        this.battleRoot = new LinearLayout(activity);
        this.battleRoot.setOrientation(LinearLayout.VERTICAL);
        this.battleRoot.setGravity(Gravity.CENTER_HORIZONTAL);
        this.battleRoot.setVisibility(View.GONE);

        this.repelRoot = new LinearLayout(activity);
        this.repelRoot.setOrientation(LinearLayout.VERTICAL);
        this.repelRoot.setVisibility(View.GONE);

        this.xMenuRoot = new LinearLayout(activity);
        this.xMenuRoot.setOrientation(LinearLayout.VERTICAL);
        this.xMenuRoot.setVisibility(View.GONE);

        this.townMapTopRoot = new LinearLayout(activity);
        this.townMapTopRoot.setOrientation(LinearLayout.VERTICAL);
        this.townMapTopRoot.setVisibility(View.GONE);

        this.townMapRightRoot = new LinearLayout(activity);
        this.townMapRightRoot.setOrientation(LinearLayout.VERTICAL);
        this.townMapRightRoot.setVisibility(View.GONE);

        this.townMapBottomRoot = new LinearLayout(activity);
        this.townMapBottomRoot.setOrientation(LinearLayout.VERTICAL);
        this.townMapBottomRoot.setVisibility(View.GONE);

        this.townMapRingView = new TownMapRingView(activity);
        this.townMapRingView.setVisibility(View.GONE);

        loadStaticDataAsync();
    }

    View locationView() {
        return locationRoot;
    }

    View pipView() {
        return pipRoot;
    }

    View battleTopView() {
        return battleTopRoot;
    }

    View battleDockView() {
        return battleRoot;
    }

    View repelBannerView() {
        return repelRoot;
    }

    View xMenuView() {
        return xMenuRoot;
    }

    View townMapTopView() {
        return townMapTopRoot;
    }

    View townMapRightView() {
        return townMapRightRoot;
    }

    View townMapBottomView() {
        return townMapBottomRoot;
    }

    View townMapRingView() {
        return townMapRingView;
    }

    void reloadConfig() {
        cfg = PokeZConfig.load(activity);
        selectedBallId = cfg.lastPokeballId;
        lastPipShellState = -1;
        lastBattleDockSig = null;
        renderLocationPill();
        renderPip();
        renderBattleTopBar();
        renderBattleDock();
        renderXMenu();
        renderRepelBanner();
        renderTownMapOverlay();
    }

    /** Fast UI state poll (160 ms) for Battle Command Deck, X-Menu, Town Map & Sheet 3 scenes. */
    void tickFastUi() {
        int bits = PokeZCompanion.nativeUiStateBits();
        if (bits != lastUiBits) {
            lastUiBits = bits;
            boolean nextInBattle = (bits & (1 << 0)) != 0;
            boolean nextXMenu = (bits & (1 << 1)) != 0;
            int sceneCode = ((bits >> 4) & 0xF) | (((bits >> 21) & 0x3) << 4);
            boolean nextTownMap = (sceneCode == 5);
            uiSceneCode = sceneCode;
            uiInBattle = nextInBattle;
            uiXMenuOpen = nextXMenu;
            uiRawBottomVisible = (bits & (1 << 2)) != 0;
            uiMacroBusy = (bits & (1 << 3)) != 0;
            uiTownMapFlyMode = (bits & (1 << 8)) != 0;
            uiAmieStitched = (bits & (1 << 9)) != 0;
            uiArenaTopHud = (bits & (1 << 10)) != 0;
            uiRawOverworld = (bits & (1 << 11)) != 0;
            uiAmieSwitchScreen = (bits & (1 << 12)) != 0;
            uiPssSubscreen = (bits & (1 << 13)) != 0;
            uiDualPreviewExpanded = (bits & (1 << 14)) != 0;
            uiOverworldReady = (bits & (1 << 15)) != 0;
            int prevPrompt = uiBattlePromptState;
            int nextPrompt = (bits >> 16) & 0x7;
            uiFacilityKind = (bits >> 19) & 0x3;
            boolean nextWazaForget = (bits & (1 << 23)) != 0;
            boolean justOpenedBattleParty = false;
            if (nextPrompt != prevPrompt) {
                uiBattlePromptState = nextPrompt;
                if (nextPrompt != 0) {
                    pendingTargetMoveSlot = -1;
                }
                if (nextPrompt == 3 || nextPrompt == 4) {
                    battlePartyOpen = true;
                    battleDeckCollapsed = false;
                    battlePartySummaryOpen = false;
                    justOpenedBattleParty = true;
                    dismissBattleBagOverlay();
                } else if (nextPrompt == 0 && (prevPrompt == 3 || prevPrompt == 4)) {
                    battlePartyOpen = false;
                    dismissBattlePartyOverlay();
                } else if (nextPrompt != 0) {
                    dismissBattleBagOverlay();
                }
            }
            if (nextWazaForget != uiWazaForgetLive) {
                uiWazaForgetLive = nextWazaForget;
                if (nextWazaForget) {
                    pendingTargetMoveSlot = -1;
                    wazaForgetSentAtMs = 0L;
                    moveForgetSelectedIdx = 0;
                    lastMoveForgetKey = "";
                    battlePartyOpen = false;
                    dismissBattleBagOverlay();
                    dismissBattlePartyOverlay();
                } else {
                    dismissBattleMoveForgetOverlay();
                }
            }
            if (sceneCode != 8) {
                amieShowStats = false;
            }
            if (!nextTownMap) {
                selectedTownNode = null;
                lastTownTouchSeq = -1;
            }
            uiInTownMap = nextTownMap;
            boolean moveLearnScene = nextInBattle || sceneCode == 18;
            if (!nextInBattle || uiRawBottomVisible || sceneCode == 12 || sceneCode == 19) {
                megaArmed = false;
                pendingTargetMoveSlot = -1;
                battlePartyOpen = false;
                dismissBattlePartyOverlay();
                dismissBattleBagOverlay();
            }
            if (!moveLearnScene || uiRawBottomVisible || sceneCode == 12 || sceneCode == 19) {
                dismissBattleMoveForgetOverlay();
            }
            if (!nextInBattle) {
                battleDeckCollapsed = false;
                battleTickCount = 0;
                dismissBattlePartyOverlay();
                dismissBattleBagOverlay();
            }
            if (!moveLearnScene) {
                uiBattlePromptState = 0;
                uiWazaForgetLive = false;
                dismissBattleMoveForgetOverlay();
            }
            if (!nextXMenu) {
                xMenuHmOpen = false;
            }
            String raw = PokeZCompanion.nativeLiveHudJson();
            if (raw != null && !raw.equals(lastLiveJson)) {
                lastLiveJson = raw;
                try {
                    lastLiveObj = new JSONObject(raw);
                    mergeLiveDexSets(lastLiveObj);
                } catch (Exception ignored) {
                }
            }
            if (justOpenedBattleParty) {
                battlePartySelectedIdx = pickFirstConsciousBenchIdx(lastLiveObj);
            }
            renderLocationPill();
            renderPip();
            renderBattleTopBar();
            renderBattleDock();
            if (moveLearnScene && !uiRawBottomVisible && sceneCode != 12 && sceneCode != 19
                    && (nextWazaForget || battleMoveForgetDialog != null)) {
                showBattleMoveForgetOverlay();
            } else if (nextInBattle && !uiRawBottomVisible && sceneCode != 12 && sceneCode != 19
                    && (nextPrompt == 3 || nextPrompt == 4 || battlePartyDialog != null)) {
                showBattlePartyOverlay();
            }
            renderXMenu();
            renderRepelBanner();
            pollTownMapAndSync(true);
            pollStrInput();
            pollIntroOverlay();
            pollFacilityOverlay();
        } else if (uiSceneCode == 12 || strInputDialog != null) {
            pollStrInput();
            if (introOverlayDialog != null) dismissIntroOverlay();
            if (facilityOverlayDialog != null) dismissFacilityOverlay();
        } else if (uiFacilityKind != 0 || facilityOverlayDialog != null) {
            pollFacilityOverlay();
        } else if (uiSceneCode >= 13 && uiSceneCode <= 15 || introOverlayDialog != null) {
            pollIntroOverlay();
        } else if ((uiInBattle || (uiSceneCode == 18 && (uiWazaForgetLive
                || uiBattlePromptState == 6 || uiBattlePromptState == 7
                || (battleMoveForgetDialog != null && battleMoveForgetDialog.isShowing()))))
                && !uiRawBottomVisible && uiSceneCode != 19) {
            if (uiWazaForgetLive
                    && (battleMoveForgetDialog == null || !battleMoveForgetDialog.isShowing())
                    && (SystemClock.uptimeMillis() - wazaForgetSentAtMs >= 700L)) {
                battlePartyOpen = false;
                dismissBattleBagOverlay();
                dismissBattlePartyOverlay();
                showBattleMoveForgetOverlay();
            } else if (uiInBattle && !uiWazaForgetLive && (uiBattlePromptState == 3 || uiBattlePromptState == 4)
                    && (battlePartyDialog == null || !battlePartyDialog.isShowing())) {
                String raw = PokeZCompanion.nativeLiveHudJson();
                if (raw != null && !raw.equals(lastLiveJson)) {
                    lastLiveJson = raw;
                    try {
                        lastLiveObj = new JSONObject(raw);
                        mergeLiveDexSets(lastLiveObj);
                    } catch (Exception ignored) {
                    }
                }
                battlePartyOpen = true;
                battleDeckCollapsed = false;
                battlePartySummaryOpen = false;
                battlePartySelectedIdx = pickFirstConsciousBenchIdx(lastLiveObj);
                dismissBattleBagOverlay();
                showBattlePartyOverlay();
            }
            if (++battleTickCount % 2 == 0) {
                String raw = PokeZCompanion.nativeLiveHudJson();
                if (raw != null && !raw.equals(lastLiveJson)) {
                    lastLiveJson = raw;
                    try {
                        lastLiveObj = new JSONObject(raw);
                        if (mergeLiveDexSets(lastLiveObj)) {
                            renderPip();
                        }
                    } catch (Exception ignored) {
                    }
                    renderBattleTopBar();
                    renderBattleDock();
                    if (battleMoveForgetDialog != null && battleMoveForgetDialog.isShowing()) {
                        showBattleMoveForgetOverlay();
                    } else if (battlePartyDialog != null && battlePartyDialog.isShowing()) {
                        showBattlePartyOverlay();
                    }
                }
            }
        } else if (uiSceneCode >= 5) {
            boolean liveChanged = false;
            if ((uiSceneCode == 7 || uiSceneCode == 8 || uiSceneCode == 10 || uiSceneCode == 11
                    || uiSceneCode == 22 || uiSceneCode == 23 || uiSceneCode == 26 || uiSceneCode == 27)
                    && (++battleTickCount % 2 == 0)) {
                String raw = PokeZCompanion.nativeLiveHudJson();
                if (raw != null && !raw.equals(lastLiveJson)) {
                    lastLiveJson = raw;
                    try {
                        lastLiveObj = new JSONObject(raw);
                        mergeLiveDexSets(lastLiveObj);
                        liveChanged = true;
                    } catch (Exception ignored) {
                    }
                }
            }
            pollTownMapAndSync(liveChanged);
        }
    }

    boolean isLiveMapActive() {
        boolean inBattle = uiInBattle || (lastLiveObj != null && lastLiveObj.optBoolean("in_battle"));
        int zoneId = lastLiveObj != null ? lastLiveObj.optInt("zone_id", -1) : -1;
        return cfg.pipEnabled && !cfg.pipCollapsed && pipScreen == 0 && dexReady
                && uiSceneCode == 1 && uiOverworldReady && zoneId >= 0 && !inBattle && !uiXMenuOpen;
    }

    /** Zero-allocation vsync-rate minimap pose poll from Rust LIVE_POSE. */
    boolean tickMapPoseFrame() {
        if (!isLiveMapActive()) return false;
        if (!PokeZCompanion.nativeLivePlayerPose(fastPoseBuf)) return false;
        int zoneId = Math.round(fastPoseBuf[3]);
        if (zoneId < 0) return false;
        int srcCode = Math.round(fastPoseBuf[4]);
        String src = srcCode == 3 ? "Field" : srcCode == 2 ? "Cam" : srcCode == 1 ? "Sit6" : "";
        pipMapView.updatePlayer(fastPoseBuf[0], fastPoseBuf[1], Math.round(fastPoseBuf[2]), true, src);
        int npcCnt = PokeZCompanion.nativeLiveNpcPoses(zoneId, fastNpcBuf);
        if (npcCnt > 0) {
            pipMapView.updateLiveNpcs(fastNpcBuf, npcCnt);
        }
        int wildCnt = PokeZCompanion.nativeLiveWildPoses(zoneId, fastWildBuf);
        pipMapView.updateLiveWilds(fastWildBuf, wildCnt);
        if (PokeZCompanion.nativeLiveEventFlags(fastEventFlagsBuf)) {
            pipMapView.updateEventFlags(fastEventFlagsBuf);
        }
        return true;
    }

    /** High-frequency minimap update (~160 ms) while MAP PiP tab is open so dot & chunks follow smoothly. */
    void tickMapFast() {
        if (!isLiveMapActive()) return;
        String raw = PokeZCompanion.nativeLiveHudJson();
        boolean liveChanged = raw != null && !raw.equals(lastLiveJson);
        boolean dexGrew = false;
        if (liveChanged) {
            lastLiveJson = raw;
            try {
                lastLiveObj = new JSONObject(raw);
                dexGrew = mergeLiveDexSets(lastLiveObj);
            } catch (Exception ignored) {
            }
        }
        int zoneId = lastLiveObj != null ? lastLiveObj.optInt("zone_id", -1) : -1;
        boolean needMapPoll = lastMapObj == null
                || (zoneId >= 0 && lastMapObj.optInt("zone_id", -1) != zoneId)
                || (fastMapTickCount++ % 5 == 0);
        boolean mapChanged = false;
        if (needMapPoll) {
            String mapRaw = PokeZCompanion.nativeZoneMapJson();
            if (mapRaw != null && !mapRaw.equals(lastMapJson)) {
                lastMapJson = mapRaw;
                mapChanged = true;
                try {
                    lastMapObj = new JSONObject(mapRaw);
                    pipMapView.setMapData(lastMapObj);
                } catch (Exception ignored) {
                }
            }
        }
        if (zoneId >= 0 && (lastMapObj == null || lastMapObj.optInt("zone_id", -1) != zoneId)) {
            PokeZCompanion.nativeRequestZoneMap(zoneId);
        }
        if (!tickMapPoseFrame() && liveChanged && lastLiveObj != null) {
            pipMapView.updatePlayer(
                    (float) lastLiveObj.optDouble("player_tx"),
                    (float) lastLiveObj.optDouble("player_ty"),
                    lastLiveObj.optInt("player_rot"),
                    zoneId >= 0,
                    lastLiveObj.optString("pos_src", ""));
        }
        if (dexGrew) {
            renderBattleDock();
        }
        if (liveChanged || mapChanged) {
            updatePipMapHeader();
        }
    }

    /** Merges live RAM Pokédex caught/seen IDs, active party species, and battle capture state into UI sets. */
    private boolean mergeLiveDexSets(JSONObject live) {
        if (live == null) return false;
        boolean grew = false;
        JSONArray ca = live.optJSONArray("caught_ids");
        if (ca != null) {
            for (int i = 0; i < ca.length(); i++) {
                int sp = ca.optInt(i);
                if (sp > 0) {
                    if (caughtSet.add(sp)) grew = true;
                    if (seenSet.add(sp)) grew = true;
                }
            }
        }
        JSONArray sa = live.optJSONArray("seen_ids");
        if (sa != null) {
            for (int i = 0; i < sa.length(); i++) {
                int sp = sa.optInt(i);
                if (sp > 0 && seenSet.add(sp)) grew = true;
            }
        }
        JSONArray pa = live.optJSONArray("party");
        if (pa != null) {
            for (int i = 0; i < pa.length(); i++) {
                JSONObject mon = pa.optJSONObject(i);
                if (mon != null && !mon.optBoolean("is_egg")) {
                    int sp = mon.optInt("species");
                    if (sp > 0) {
                        if (caughtSet.add(sp)) grew = true;
                        if (seenSet.add(sp)) grew = true;
                    }
                }
            }
        }
        if (!live.isNull("enemy_caught") && live.optBoolean("enemy_caught")) {
            JSONObject eb = live.optJSONObject("enemy_battler");
            int sp = eb != null ? eb.optInt("species") : 0;
            if (sp > 0) {
                if (caughtSet.add(sp)) grew = true;
                if (seenSet.add(sp)) grew = true;
            }
        }
        return grew;
    }

    void tick() {
        if (!dexReady && System.currentTimeMillis() - lastDexCheckMs > 3000L) {
            lastDexCheckMs = System.currentTimeMillis();
            loadStaticDataAsync();
        }
        String raw = PokeZCompanion.nativeLiveHudJson();
        boolean liveChanged = raw != null && !raw.equals(lastLiveJson);
        boolean dexGrew = false;
        if (liveChanged) {
            lastLiveJson = raw;
            try {
                lastLiveObj = new JSONObject(raw);
                dexGrew = mergeLiveDexSets(lastLiveObj);
            } catch (Exception ignored) {
            }
        }

        boolean inBattle = lastLiveObj != null && lastLiveObj.optBoolean("in_battle");
        if (cfg.pipEnabled && !cfg.pipCollapsed && pipScreen == 0 && uiSceneCode == 1 && uiOverworldReady && !inBattle && dexReady) {
            int zoneId = lastLiveObj != null ? lastLiveObj.optInt("zone_id", -1) : -1;
            String mapRaw = PokeZCompanion.nativeZoneMapJson();
            if (mapRaw != null && !mapRaw.equals(lastMapJson)) {
                lastMapJson = mapRaw;
                try {
                    lastMapObj = new JSONObject(mapRaw);
                    pipMapView.setMapData(lastMapObj);
                } catch (Exception ignored) {
                }
            }
            if (zoneId >= 0 && (lastMapObj == null || lastMapObj.optInt("zone_id", -1) != zoneId)) {
                PokeZCompanion.nativeRequestZoneMap(zoneId);
            }
            if (!tickMapPoseFrame() && lastLiveObj != null) {
                pipMapView.updatePlayer(
                        (float) lastLiveObj.optDouble("player_tx"),
                        (float) lastLiveObj.optDouble("player_ty"),
                        lastLiveObj.optInt("player_rot"),
                        zoneId >= 0,
                        lastLiveObj.optString("pos_src", ""));
            }
        }

        if (liveChanged || dexGrew) {
            int repelSteps = lastLiveObj != null ? lastLiveObj.optInt("repel_steps", 0) : 0;
            renderLocationPill();
            if (!dexGrew
                    && !cfg.pipCollapsed && pipScreen == 0 && lastPipShellState == 0
                    && pipRoot.getVisibility() == View.VISIBLE
                    && !uiXMenuOpen
                    && (repelSteps > 0 ? 1 : 0) == (lastPipRepelBadge > 0 ? 1 : 0)
                    && (repelSteps == 0 || repelSteps == lastPipRepelBadge)) {
                updatePipMapHeader();
            } else {
                renderPip();
            }
            renderBattleTopBar();
            renderBattleDock();
            renderXMenu();
            renderRepelBanner();
            if (dexGrew && uiSceneCode == 5) {
                renderTownMapOverlay();
            }
        } else {
            int zoneId = lastLiveObj != null ? lastLiveObj.optInt("zone_id", -1) : -1;
            if (pipRoot.getVisibility() == View.GONE && cfg.pipEnabled && uiSceneCode == 1 && uiOverworldReady
                    && zoneId >= 0 && !uiXMenuOpen && !uiInBattle) {
                renderPip();
            }
            if (repelRoot.getVisibility() == View.VISIBLE
                    && (cfg.repelMode != 1 || lastLiveObj == null || !lastLiveObj.optBoolean("repel_prompt"))) {
                renderRepelBanner();
            }
        }
    }

    private void loadStaticDataAsync() {
        new Thread(() -> {
            File cacheFile = new File(activity.getFilesDir(), "companion/" + titleId + "/dex_cache.json");
            if (!cacheFile.isFile()) return;
            try {
                byte[] raw = SaveManager.readFileBytes(cacheFile);
                JSONObject root = new JSONObject(new String(raw, StandardCharsets.UTF_8));
                SparseArray<JSONObject> spMap = new SparseArray<>();
                SparseArray<JSONObject> mvMap = new SparseArray<>();
                SparseArray<JSONObject> znMap = new SparseArray<>();
                SparseArray<String> nameMap = new SparseArray<>();
                SparseArray<String> itemMap = new SparseArray<>();
                SparseArray<String> descMap = new SparseArray<>();
                SparseArray<String> mvDescMap = new SparseArray<>();
                SparseArray<String> ablMap = new SparseArray<>();

                JSONArray spArr = root.optJSONArray("species");
                if (spArr != null) {
                    for (int i = 0; i < spArr.length(); i++) {
                        JSONObject s = spArr.getJSONObject(i);
                        spMap.put(s.optInt("id"), s);
                    }
                }
                JSONArray mvArr = root.optJSONArray("moves");
                if (mvArr != null) {
                    for (int i = 0; i < mvArr.length(); i++) {
                        JSONObject m = mvArr.getJSONObject(i);
                        mvMap.put(m.optInt("id"), m);
                    }
                }
                JSONArray znArr = root.optJSONArray("zones");
                if (znArr != null) {
                    for (int i = 0; i < znArr.length(); i++) {
                        JSONObject z = znArr.getJSONObject(i);
                        znMap.put(z.optInt("id"), z);
                    }
                }
                JSONArray names = root.optJSONArray("zone_names");
                if (names != null) {
                    for (int i = 0; i < names.length(); i++) {
                        nameMap.put(i, names.optString(i, ""));
                    }
                }
                JSONArray items = root.optJSONArray("items");
                if (items != null) {
                    for (int i = 0; i < items.length(); i++) {
                        itemMap.put(i, items.optString(i, ""));
                    }
                }
                JSONArray descs = root.optJSONArray("item_descs");
                if (descs != null) {
                    for (int i = 0; i < descs.length(); i++) {
                        descMap.put(i, descs.optString(i, ""));
                    }
                }
                JSONArray mvDescs = root.optJSONArray("move_descs");
                if (mvDescs != null) {
                    for (int i = 0; i < mvDescs.length(); i++) {
                        mvDescMap.put(i, mvDescs.optString(i, ""));
                    }
                }
                JSONArray abls = root.optJSONArray("abilities");
                if (abls != null) {
                    for (int i = 0; i < abls.length(); i++) {
                        ablMap.put(i, abls.optString(i, ""));
                    }
                }

                Set<Integer> cSet = new HashSet<>();
                Set<Integer> sSet = new HashSet<>();
                File main = SaveManager.findMainSaveFile(activity, titleId);
                if (main.isFile()) {
                    String savJson = PokeZCompanion.nativeInspectSaveJson(main.getAbsolutePath());
                    if (savJson != null && !savJson.isEmpty()) {
                        JSONObject sav = new JSONObject(savJson);
                        JSONArray ca = sav.optJSONArray("caught_ids");
                        if (ca != null) for (int i = 0; i < ca.length(); i++) cSet.add(ca.optInt(i));
                        JSONArray sa = sav.optJSONArray("seen_ids");
                        if (sa != null) for (int i = 0; i < sa.length(); i++) sSet.add(sa.optInt(i));
                    }
                }

                activity.runOnUiThread(() -> {
                    speciesById.clear();
                    for (int i = 0; i < spMap.size(); i++) speciesById.put(spMap.keyAt(i), spMap.valueAt(i));
                    moveById.clear();
                    for (int i = 0; i < mvMap.size(); i++) moveById.put(mvMap.keyAt(i), mvMap.valueAt(i));
                    zoneById.clear();
                    for (int i = 0; i < znMap.size(); i++) zoneById.put(znMap.keyAt(i), znMap.valueAt(i));
                    zoneNames.clear();
                    for (int i = 0; i < nameMap.size(); i++) zoneNames.put(nameMap.keyAt(i), nameMap.valueAt(i));
                    itemNames.clear();
                    for (int i = 0; i < itemMap.size(); i++) itemNames.put(itemMap.keyAt(i), itemMap.valueAt(i));
                    itemDescs.clear();
                    for (int i = 0; i < descMap.size(); i++) itemDescs.put(descMap.keyAt(i), descMap.valueAt(i));
                    moveDescs.clear();
                    for (int i = 0; i < mvDescMap.size(); i++) moveDescs.put(mvDescMap.keyAt(i), mvDescMap.valueAt(i));
                    abilityNames.clear();
                    for (int i = 0; i < ablMap.size(); i++) abilityNames.put(ablMap.keyAt(i), ablMap.valueAt(i));
                    caughtSet.clear();
                    caughtSet.addAll(cSet);
                    seenSet.clear();
                    seenSet.addAll(sSet);
                    mergeLiveDexSets(lastLiveObj);
                    dexReady = true;
                    renderLocationPill();
                    renderPip();
                    renderBattleTopBar();
                    renderBattleDock();
                    renderXMenu();
                    if (uiSceneCode >= 5) {
                        renderTownMapOverlay();
                    }
                });
            } catch (Exception ignored) {
            }
        }, "pokez-hud-load").start();
    }

    private int dp(float v) {
        return Math.round(v * activity.getResources().getDisplayMetrics().density);
    }

    private GradientDrawable boxBg(int fill, int stroke, int strokeDp, int radiusDp) {
        GradientDrawable d = new GradientDrawable();
        d.setColor(fill);
        d.setCornerRadius(dp(radiusDp));
        if (strokeDp > 0) d.setStroke(dp(strokeDp), stroke);
        return d;
    }

    private TextView txt(String s, float sp, int color, boolean bold) {
        TextView tv = new TextView(activity);
        tv.setText(s);
        tv.setTextColor(color);
        PokeZTheme.applyFont(activity, tv, sp, bold);
        if (bold && sp >= 11.5f && (color & 0x00FFFFFF) == 0x00FFFFFF) {
            PokeZTheme.applyTextShadow(activity, tv);
        }
        return tv;
    }

    private TextView badge(String s, int color) {
        TextView tv = txt(s, 10.5f, 0xffffffff, true);
        tv.setPadding(dp(6), dp(2), dp(6), dp(2));
        tv.setBackground(PokeZTheme.glossButton(
                activity,
                blendColor(color, 0xffffffff, 0.14f),
                blendColor(color, 0xff000000, 0.24f),
                0x55ffffff,
                5));
        PokeZTheme.applyTextShadow(activity, tv);
        LinearLayout.LayoutParams lp = new LinearLayout.LayoutParams(-2, -2);
        lp.setMarginEnd(dp(3));
        tv.setLayoutParams(lp);
        return tv;
    }

    private void syncTouchable(View v, boolean touchable) {
        if (!(v.getLayoutParams() instanceof WindowManager.LayoutParams) || !v.isAttachedToWindow()) return;
        WindowManager.LayoutParams lp = (WindowManager.LayoutParams) v.getLayoutParams();
        int next = touchable
                ? ((lp.flags & ~WindowManager.LayoutParams.FLAG_NOT_TOUCHABLE)
                        | WindowManager.LayoutParams.FLAG_NOT_TOUCH_MODAL)
                : ((lp.flags | WindowManager.LayoutParams.FLAG_NOT_TOUCHABLE)
                        & ~WindowManager.LayoutParams.FLAG_NOT_TOUCH_MODAL);
        if (next != lp.flags) {
            lp.flags = next;
            try {
                activity.getWindowManager().updateViewLayout(v, lp);
            } catch (RuntimeException ignored) {
            }
        }
    }

    private void syncBattleDockWindow(boolean fullWidth) {
        syncBattleDockWindow(fullWidth, false, 0);
    }

    private void syncBattleDockWindow(boolean fullWidth, boolean alignRight, int bottomMarginDp) {
        if (!(battleRoot.getLayoutParams() instanceof WindowManager.LayoutParams) || !battleRoot.isAttachedToWindow()) {
            return;
        }
        WindowManager.LayoutParams lp = (WindowManager.LayoutParams) battleRoot.getLayoutParams();
        int wantWidth = alignRight ? -2 : (fullWidth ? -1 : -2);
        int wantGravity = alignRight
                ? (Gravity.BOTTOM | Gravity.END)
                : (Gravity.BOTTOM | (fullWidth ? Gravity.FILL_HORIZONTAL : Gravity.CENTER_HORIZONTAL));
        int wantX = alignRight ? dp(18) : 0;
        int wantY = alignRight ? dp(bottomMarginDp) : 0;
        if (lp.width != wantWidth || lp.gravity != wantGravity || lp.x != wantX || lp.y != wantY) {
            lp.width = wantWidth;
            lp.gravity = wantGravity;
            lp.x = wantX;
            lp.y = wantY;
            try {
                activity.getWindowManager().updateViewLayout(battleRoot, lp);
            } catch (RuntimeException ignored) {
            }
        }
    }

    private void renderLocationPill() {
        locationRoot.removeAllViews();
        boolean inBattle = uiInBattle || (lastLiveObj != null && lastLiveObj.optBoolean("in_battle"));
        int sceneCode = (lastUiBits >> 4) & 0xF;
        boolean inOverworld = sceneCode == 1;
        int zoneId = lastLiveObj != null ? lastLiveObj.optInt("zone_id", -1) : -1;
        if (!cfg.oneScreenMode || !cfg.nativeGen6Ui || !inOverworld || inBattle || uiRawBottomVisible || !dexReady || zoneId < 0) {
            locationRoot.setVisibility(View.GONE);
            syncTouchable(locationRoot, false);
            return;
        }
        String loc = zoneNames.get(zoneId);
        if (loc == null || loc.isEmpty()) {
            JSONObject zo = zoneById.get(zoneId);
            loc = zo != null ? zo.optString("loc", "Zone #" + zoneId) : ("Zone #" + zoneId);
        }
        TextView locTv = txt(loc, 11, 0xffffffff, true);
        locTv.setSingleLine(true);
        locTv.setEllipsize(TextUtils.TruncateAt.END);
        locTv.setMaxWidth(dp(220));
        LinearLayout pill = new LinearLayout(activity);
        pill.setOrientation(LinearLayout.HORIZONTAL);
        pill.setGravity(Gravity.CENTER_VERTICAL);
        pill.setPadding(dp(10), dp(6), dp(12), dp(6));
        pill.setBackground(PokeZTheme.glassPanel(activity, 0xea0d192b, 0xea08111f, 0x887dd3fc, 1, 16));
        View pin = PokeZTheme.iconView(activity, PokeZTheme.ICON_MAP_PIN, 13, 0xff00d4ff);
        LinearLayout.LayoutParams plp = (LinearLayout.LayoutParams) pin.getLayoutParams();
        plp.setMarginEnd(dp(6));
        pill.addView(pin, plp);
        pill.addView(locTv);
        locationRoot.addView(pill);
        locationRoot.setVisibility(View.VISIBLE);
        syncTouchable(locationRoot, false);
    }

    private void attachPipSwipe(View v) {
        v.setOnTouchListener((view, ev) -> {
            if (ev.getActionMasked() == MotionEvent.ACTION_DOWN) {
                pipSwipeStartX = ev.getX();
                return false;
            }
            if (ev.getActionMasked() == MotionEvent.ACTION_UP) {
                float dx = ev.getX() - pipSwipeStartX;
                if (Math.abs(dx) > dp(34)) {
                    pipScreen = (dx < 0) ? ((pipScreen + 1) % 3) : ((pipScreen + 2) % 3);
                    renderPip();
                    return true;
                }
            }
            return false;
        });
    }

    private void renderPip() {
        pipRoot.removeAllViews();
        pipMapTitleTv = null;
        if (pipMapView.getParent() instanceof android.view.ViewGroup) {
            ((android.view.ViewGroup) pipMapView.getParent()).removeView(pipMapView);
        }
        boolean inBattle = uiInBattle || (lastLiveObj != null && lastLiveObj.optBoolean("in_battle"));
        int sceneCode = (lastUiBits >> 4) & 0xF;
        boolean inOverworld = sceneCode == 1;
        int zoneId = lastLiveObj != null ? lastLiveObj.optInt("zone_id", -1) : -1;
        if (!cfg.pipEnabled || !inOverworld || !uiOverworldReady || zoneId < 0
                || inBattle || uiXMenuOpen || uiRawBottomVisible || !dexReady) {
            lastPipShellState = -1;
            pipRoot.setVisibility(View.GONE);
            syncTouchable(pipRoot, false);
            return;
        }
        pipRoot.setVisibility(View.VISIBLE);
        syncTouchable(pipRoot, true);

        int outerBorder = (cfg.uiTheme == 0) ? 0xffdc2626 : 0xff64748b;
        int repelSteps = lastLiveObj != null ? lastLiveObj.optInt("repel_steps", 0) : 0;
        lastPipRepelBadge = repelSteps;

        // Top-Right Container:
        // Collapsed: [Repel] [Eye] [Gear]
        // Expanded (Sheet 5): [PiP Shell] [Gear (+ optional Repel badge)] — Eye hidden since header "−" minimizes
        LinearLayout rightCol = new LinearLayout(activity);
        rightCol.setOrientation(LinearLayout.VERTICAL);
        rightCol.setGravity(Gravity.END);

        LinearLayout gearBtn = new LinearLayout(activity);
        gearBtn.setGravity(Gravity.CENTER);
        gearBtn.setBackground(PokeZTheme.glassPanel(activity, 0xe8182e54, 0xe80b162a, 0xff5b7db1, 1, 17));
        gearBtn.addView(PokeZTheme.iconView(activity, PokeZTheme.ICON_SETTINGS, 18, 0xffe2e8f0));
        gearBtn.setOnClickListener(v -> {
            PokeZSfx.playDecide();
            if (hostActions != null) hostActions.openEmulatorSettings();
        });

        if (cfg.pipCollapsed) {
            LinearLayout utilRow = new LinearLayout(activity);
            utilRow.setOrientation(LinearLayout.HORIZONTAL);
            utilRow.setGravity(Gravity.CENTER_VERTICAL | Gravity.END);
            if (repelSteps > 0) {
                utilRow.addView(badge("R:" + repelSteps, 0xff0284c7));
            }
            LinearLayout eyeBtn = new LinearLayout(activity);
            eyeBtn.setGravity(Gravity.CENTER);
            eyeBtn.setBackground(PokeZTheme.glassPanel(activity, 0xe8182e54, 0xe80b162a, 0xff5b7db1, 1, 17));
            eyeBtn.addView(PokeZTheme.iconView(activity, PokeZTheme.ICON_EYE_OFF, 18, 0xffe2e8f0));
            eyeBtn.setOnClickListener(v -> {
                PokeZSfx.playSelect();
                cfg.pipCollapsed = false;
                try { cfg.save(activity); } catch (Exception ignored) {}
                renderPip();
            });
            utilRow.addView(eyeBtn, new LinearLayout.LayoutParams(dp(34), dp(34)));
            LinearLayout.LayoutParams glp = new LinearLayout.LayoutParams(dp(34), dp(34));
            glp.setMarginStart(dp(6));
            utilRow.addView(gearBtn, glp);
            pipRoot.addView(utilRow);
            PokeZTheme.makeClickablesInteractive(pipRoot);
            lastPipShellState = 100;
            return;
        }

        rightCol.addView(gearBtn, new LinearLayout.LayoutParams(dp(34), dp(34)));
        if (repelSteps > 0) {
            TextView rb = badge("R:" + repelSteps, 0xff0284c7);
            LinearLayout.LayoutParams rblp = new LinearLayout.LayoutParams(-2, -2);
            rblp.topMargin = dp(4);
            rightCol.addView(rb, rblp);
        }

        pipScreen = Math.max(0, Math.min(2, pipScreen));
        lastPipShellState = pipScreen;

        int pipW = activity.getResources().getDisplayMetrics().widthPixels >= dp(600) ? dp(268) : dp(224);

        LinearLayout shell = new LinearLayout(activity);
        shell.setOrientation(LinearLayout.VERTICAL);
        shell.setBackground(PokeZTheme.glassPanel(activity, 0xf0132544, 0xf00a1426, 0xaa6495c9, 1, 12));
        shell.setPadding(dp(7), dp(6), dp(7), dp(7));
        LinearLayout.LayoutParams shlp = new LinearLayout.LayoutParams(pipW, -2);
        shlp.setMarginEnd(dp(6));

        // Sheet 5 Swipeable Header: [◀]  [TITLE / ● ○ ○]  [▶]  [−]
        LinearLayout top = new LinearLayout(activity);
        top.setGravity(Gravity.CENTER_VERTICAL);
        top.setBackground(PokeZTheme.glassPanel(activity, 0xff1c3663, 0xff122444, 0xff4b6a9b, 1, 9));
        top.setPadding(dp(5), dp(4), dp(5), dp(4));
        attachPipSwipe(top);

        String[] titles = {"MINI-MAP", "ROUTE RADAR", "DAY CARE / EGGS"};
        TextView prevArrow = actionPill("◀", KALOS_NAVY, 0xff3b598a, () -> {
            pipScreen = (pipScreen + 2) % 3;
            renderPip();
        });
        prevArrow.setPadding(dp(6), dp(3), dp(6), dp(3));
        top.addView(prevArrow);

        LinearLayout titleCol = new LinearLayout(activity);
        titleCol.setOrientation(LinearLayout.VERTICAL);
        titleCol.setGravity(Gravity.CENTER_HORIZONTAL);
        TextView titleTv = txt(titles[pipScreen], 10f, 0xffffffff, true);
        titleTv.setSingleLine(true);
        titleTv.setGravity(Gravity.CENTER);
        titleCol.addView(titleTv);

        LinearLayout dotsRow = new LinearLayout(activity);
        dotsRow.setOrientation(LinearLayout.HORIZONTAL);
        dotsRow.setGravity(Gravity.CENTER);
        dotsRow.setPadding(0, dp(2), 0, 0);
        for (int i = 0; i < 3; i++) {
            View dot = new View(activity);
            dot.setBackground(boxBg(i == pipScreen ? 0xff38bdf8 : 0xff475569, 0, 0, 3));
            LinearLayout.LayoutParams dlp = new LinearLayout.LayoutParams(dp(5), dp(5));
            if (i < 2) dlp.setMarginEnd(dp(4));
            dotsRow.addView(dot, dlp);
        }
        titleCol.addView(dotsRow);
        top.addView(titleCol, new LinearLayout.LayoutParams(0, -2, 1f));

        TextView nextArrow = actionPill("▶", KALOS_NAVY, 0xff3b598a, () -> {
            pipScreen = (pipScreen + 1) % 3;
            renderPip();
        });
        nextArrow.setPadding(dp(6), dp(3), dp(6), dp(3));
        top.addView(nextArrow);

        TextView minBtn = actionPill("−", KALOS_NAVY, 0xff4b6a9b, () -> {
            cfg.pipCollapsed = true;
            try { cfg.save(activity); } catch (Exception ignored) {}
            renderPip();
        });
        minBtn.setPadding(dp(7), dp(3), dp(7), dp(3));
        LinearLayout.LayoutParams mlp = new LinearLayout.LayoutParams(-2, -2);
        mlp.setMarginStart(dp(4));
        top.addView(minBtn, mlp);
        shell.addView(top);

        if (pipScreen == 0) {
            LinearLayout mapBox = new LinearLayout(activity);
            mapBox.setOrientation(LinearLayout.VERTICAL);
            mapBox.setPadding(0, dp(5), 0, 0);
            fillPipMap(mapBox);
            shell.addView(mapBox, new LinearLayout.LayoutParams(-1, -2));
        } else {
            ScrollView scroller = new ScrollView(activity);
            scroller.setVerticalScrollBarEnabled(false);
            attachPipSwipe(scroller);
            LinearLayout content = new LinearLayout(activity);
            content.setOrientation(LinearLayout.VERTICAL);
            content.setPadding(0, dp(6), 0, 0);
            scroller.addView(content);
            shell.addView(scroller, new LinearLayout.LayoutParams(-1, dp(164)));

            if (pipScreen == 1) {
                fillPipRadar(content);
            } else {
                fillPipEggs(content);
            }
        }
        LinearLayout expandedRow = new LinearLayout(activity);
        expandedRow.setOrientation(LinearLayout.HORIZONTAL);
        expandedRow.setGravity(Gravity.TOP | Gravity.END);
        expandedRow.addView(shell, shlp);
        expandedRow.addView(rightCol);
        pipRoot.addView(expandedRow);
        PokeZTheme.makeClickablesInteractive(pipRoot);
    }

    private void updatePipMapHeader() {
        if (pipMapTitleTv == null) return;
        int zoneId = lastLiveObj != null ? lastLiveObj.optInt("zone_id", -1) : -1;
        String loc = "Waiting for zone...";
        if (lastMapObj != null && lastMapObj.optInt("zone_id", -1) >= 0) {
            loc = lastMapObj.optString("name", "Zone #" + zoneId);
        } else if (zoneId >= 0) {
            String known = zoneNames.get(zoneId);
            loc = (known != null && !known.isEmpty()) ? known : ("Zone #" + zoneId);
        }
        pipMapTitleTv.setText(loc);
    }

    private void fillPipMap(LinearLayout content) {
        int zoneId = lastLiveObj != null ? lastLiveObj.optInt("zone_id", -1) : -1;
        try {
            String mapRaw = PokeZCompanion.nativeZoneMapJson();
            if (mapRaw != null && !mapRaw.equals(lastMapJson)) {
                lastMapJson = mapRaw;
                lastMapObj = new JSONObject(mapRaw);
                pipMapView.setMapData(lastMapObj);
            }
        } catch (Exception ignored) {
        }
        if (zoneId >= 0 && (lastMapObj == null || lastMapObj.optInt("zone_id", -1) != zoneId)) {
            PokeZCompanion.nativeRequestZoneMap(zoneId);
        }
        if (!tickMapPoseFrame() && lastLiveObj != null) {
            pipMapView.updatePlayer(
                    (float) lastLiveObj.optDouble("player_tx"),
                    (float) lastLiveObj.optDouble("player_ty"),
                    lastLiveObj.optInt("player_rot"),
                    zoneId >= 0,
                    lastLiveObj.optString("pos_src", ""));
        }

        LinearLayout hdr = new LinearLayout(activity);
        hdr.setGravity(Gravity.CENTER_VERTICAL);
        hdr.setPadding(0, 0, 0, dp(4));

        pipMapTitleTv = txt("", 10, 0xffffffff, true);
        pipMapTitleTv.setSingleLine(true);
        pipMapTitleTv.setEllipsize(TextUtils.TruncateAt.END);
        hdr.addView(pipMapTitleTv, new LinearLayout.LayoutParams(0, -2, 1f));
        updatePipMapHeader();

        TextView minusBtn = txt("−", 10, 0xffe2e8f0, true);
        minusBtn.setPadding(dp(7), dp(1), dp(7), dp(1));
        minusBtn.setBackground(boxBg(KALOS_NAVY, 0xff334155, 1, 5));
        minusBtn.setOnClickListener(v -> {
            PokeZSfx.playSelect();
            pipMapView.zoomBy(0.77f);
        });
        LinearLayout.LayoutParams mlp = new LinearLayout.LayoutParams(-2, -2);
        mlp.setMarginStart(dp(4));
        hdr.addView(minusBtn, mlp);

        TextView plusBtn = txt("+", 10, 0xffe2e8f0, true);
        plusBtn.setPadding(dp(7), dp(1), dp(7), dp(1));
        plusBtn.setBackground(boxBg(KALOS_NAVY, 0xff334155, 1, 5));
        plusBtn.setOnClickListener(v -> {
            PokeZSfx.playSelect();
            pipMapView.zoomBy(1.3f);
        });
        LinearLayout.LayoutParams plp = new LinearLayout.LayoutParams(-2, -2);
        plp.setMarginStart(dp(3));
        hdr.addView(plusBtn, plp);

        content.addView(hdr);

        pipMapView.setBackground(boxBg(0xff0b1324, 0xff334155, 1, 8));
        content.addView(pipMapView, new LinearLayout.LayoutParams(-1, dp(126)));
    }

    private static int xySlotWeight(String method, int slotPosInMethod) {
        if ("Grass".equals(method) || "Yellow Flowers".equals(method)
                || "Purple Flowers".equals(method) || "Red Flowers".equals(method)
                || "Rough Terrain".equals(method)) {
            int[] w12 = {20, 20, 10, 10, 10, 10, 5, 5, 4, 4, 1, 1};
            return slotPosInMethod < w12.length ? w12[slotPosInMethod] : 1;
        }
        if ("Surf".equals(method) || "Rock Smash".equals(method)) {
            int[] w5 = {60, 30, 5, 4, 1};
            return slotPosInMethod < w5.length ? w5[slotPosInMethod] : 5;
        }
        int[] w3 = {60, 35, 5};
        return slotPosInMethod < w3.length ? w3[slotPosInMethod] : 5;
    }

    private void fillPipRadar(LinearLayout content) {
        LinearLayout lightCard = new LinearLayout(activity);
        lightCard.setOrientation(LinearLayout.VERTICAL);
        lightCard.setBackground(PokeZTheme.frostedLightCard(activity, 9));
        lightCard.setPadding(dp(6), dp(6), dp(6), dp(6));

        int zoneId = lastLiveObj != null ? lastLiveObj.optInt("zone_id", -1) : -1;
        if (zoneId < 0) {
            lightCard.addView(txt("Waiting for Kalos zone...", 11, 0xff475569, false));
            content.addView(lightCard);
            return;
        }
        String loc = zoneNames.get(zoneId);
        if (loc == null || loc.isEmpty()) {
            JSONObject zo = zoneById.get(zoneId);
            loc = zo != null ? zo.optString("loc", "Zone #" + zoneId) : "Zone #" + zoneId;
        }
        JSONObject z = zoneById.get(zoneId);
        JSONArray slots = z != null ? z.optJSONArray("slots") : null;
        if (slots == null || slots.length() == 0) {
            TextView locTv = txt(loc, 11, 0xff0f172a, true);
            locTv.setGravity(Gravity.CENTER);
            lightCard.addView(locTv);
            TextView emptyTv = txt("Town / Interior (no wild spawns)", 10, 0xff64748b, false);
            emptyTv.setGravity(Gravity.CENTER);
            emptyTv.setPadding(0, dp(4), 0, dp(2));
            lightCard.addView(emptyTv);
            content.addView(lightCard);
            return;
        }

        // Aggregate per (species, method) with Gen 6 encounter weights and Caught count
        Map<String, int[]> grouped = new LinkedHashMap<>(); // key -> [sp, pct, min, max]
        Map<String, String> keyMethod = new LinkedHashMap<>();
        Map<String, Integer> methodSlotIdx = new LinkedHashMap<>();
        Set<Integer> uniqueSpecies = new HashSet<>();
        Set<Integer> caughtInZone = new HashSet<>();

        for (int i = 0; i < slots.length(); i++) {
            JSONObject sl = slots.optJSONObject(i);
            if (sl == null) continue;
            int sp = sl.optInt("sp");
            if (sp <= 0) continue;
            String method = sl.optString("method", "Grass");
            int pos = methodSlotIdx.containsKey(method) ? methodSlotIdx.get(method) : 0;
            methodSlotIdx.put(method, pos + 1);
            int w = xySlotWeight(method, pos);

            uniqueSpecies.add(sp);
            if (caughtSet.contains(sp)) caughtInZone.add(sp);

            String key = sp + "|" + method;
            int[] cur = grouped.get(key);
            if (cur == null) {
                grouped.put(key, new int[]{sp, w, sl.optInt("min"), sl.optInt("max")});
                keyMethod.put(key, method);
            } else {
                cur[1] += w;
                cur[2] = Math.min(cur[2], sl.optInt("min"));
                cur[3] = Math.max(cur[3], sl.optInt("max"));
            }
        }

        LinearLayout hdrRow = new LinearLayout(activity);
        hdrRow.setGravity(Gravity.CENTER_VERTICAL);
        hdrRow.setPadding(dp(2), 0, dp(2), dp(4));
        TextView locTv = txt(loc, 11, 0xff0f172a, true);
        locTv.setSingleLine(true);
        locTv.setEllipsize(TextUtils.TruncateAt.END);
        hdrRow.addView(locTv, new LinearLayout.LayoutParams(0, -2, 1f));
        TextView caughtBadge = badge("Caught: " + caughtInZone.size() + "/" + uniqueSpecies.size(), 0xff15803d);
        caughtBadge.setBackground(PokeZTheme.glossButton(activity, 0xff22c55e, 0xff15803d, 0xff86efac, 6));
        hdrRow.addView(caughtBadge);
        lightCard.addView(hdrRow);

        View divider = new View(activity);
        divider.setBackgroundColor(0xffcbd5e1);
        LinearLayout.LayoutParams dvp = new LinearLayout.LayoutParams(-1, dp(1));
        dvp.bottomMargin = dp(4);
        lightCard.addView(divider, dvp);

        int rowIdx = 0;
        for (Map.Entry<String, int[]> e : grouped.entrySet()) {
            int[] v = e.getValue();
            int sp = v[0];
            int pct = v[1];
            String method = keyMethod.get(e.getKey());
            JSONObject spObj = speciesById.get(sp);
            String name = spObj != null ? spObj.optString("name", "#" + sp) : "#" + sp;

            LinearLayout row = new LinearLayout(activity);
            row.setGravity(Gravity.CENTER_VERTICAL);
            row.setPadding(dp(4), dp(3), dp(5), dp(3));
            int rowFill = (rowIdx++ % 2 == 0) ? 0xffffffff : 0xfff1f5f9;
            row.setBackground(boxBg(rowFill, 0xffe2e8f0, 1, 6));

            View spIcon = PokeZSprites.pokemonIconView(activity, sp, 24, KALOS_BLUE);
            LinearLayout.LayoutParams silp = (LinearLayout.LayoutParams) spIcon.getLayoutParams();
            silp.setMarginEnd(dp(4));
            row.addView(spIcon, silp);

            TextView nmTv = txt(name, 10, 0xff0f172a, true);
            nmTv.setSingleLine(true);
            nmTv.setEllipsize(TextUtils.TruncateAt.END);
            row.addView(nmTv, new LinearLayout.LayoutParams(0, -2, 1f));

            View bIv = caughtSet.contains(sp)
                    ? PokeZSprites.pokeballIconView(activity, 4, 14)
                    : PokeZTheme.iconView(activity, PokeZTheme.ICON_UNCAUGHT_RING, 13,
                            seenSet.contains(sp) ? 0xffd97706 : 0xff94a3b8);
            LinearLayout.LayoutParams bilp = (LinearLayout.LayoutParams) bIv.getLayoutParams();
            bilp.setMarginEnd(dp(5));
            row.addView(bIv, bilp);

            int habIcon = PokeZTheme.ICON_GRASS;
            if (method != null) {
                String ml = method.toLowerCase(Locale.ROOT);
                if (ml.contains("flower")) habIcon = PokeZTheme.ICON_FLOWERS;
                else if (ml.contains("surf") || ml.contains("rod")) habIcon = PokeZTheme.ICON_WATER;
                else if (ml.contains("rock") || ml.contains("cave")) habIcon = PokeZTheme.ICON_CAVE;
            }
            View hIv = PokeZTheme.iconView(activity, habIcon, 12, 0);
            LinearLayout.LayoutParams hilp = (LinearLayout.LayoutParams) hIv.getLayoutParams();
            hilp.setMarginEnd(dp(3));
            row.addView(hIv, hilp);

            TextView mTv = txt(String.format(Locale.ROOT, "%s %d%%", method, Math.min(100, pct)),
                    9, 0xff334155, true);
            mTv.setGravity(Gravity.END);
            row.addView(mTv);

            LinearLayout.LayoutParams rlp = new LinearLayout.LayoutParams(-1, -2);
            rlp.bottomMargin = dp(3);
            lightCard.addView(row, rlp);
        }
        content.addView(lightCard);
    }

    private void fillPipEggs(LinearLayout content) {
        LinearLayout lightCard = new LinearLayout(activity);
        lightCard.setOrientation(LinearLayout.VERTICAL);
        lightCard.setBackground(PokeZTheme.frostedLightCard(activity, 9));
        lightCard.setPadding(dp(6), dp(6), dp(6), dp(6));

        boolean eggReady = lastLiveObj != null && lastLiveObj.optBoolean("egg_available");
        LinearLayout dcHdr = new LinearLayout(activity);
        dcHdr.setGravity(Gravity.CENTER_VERTICAL);
        dcHdr.addView(txt("DAY CARE", 10, 0xff1e3a8a, true), new LinearLayout.LayoutParams(0, -2, 1f));
        if (eggReady) {
            TextView eggPill = badge("EGG WAITING!", 0xffd97706);
            eggPill.setBackground(PokeZTheme.glossButton(activity, 0xfffbbf24, 0xffd97706, 0xfffef08a, 7));
            eggPill.setTextColor(0xff0f172a);
            dcHdr.addView(eggPill);
        }
        lightCard.addView(dcHdr);

        JSONArray dc = lastLiveObj != null ? lastLiveObj.optJSONArray("daycare") : null;
        LinearLayout pairRow = new LinearLayout(activity);
        pairRow.setOrientation(LinearLayout.HORIZONTAL);
        pairRow.setGravity(Gravity.CENTER_VERTICAL);
        pairRow.setPadding(0, dp(4), 0, dp(5));
        int occ = 0;
        if (dc != null) {
            for (int i = 0; i < dc.length(); i++) {
                JSONObject s = dc.optJSONObject(i);
                if (s == null || !s.optBoolean("occupied")) continue;
                occ++;
                int sp = s.optInt("species");
                JSONObject spObj = speciesById.get(sp);
                String name = spObj != null ? spObj.optString("name", "#" + sp) : "#" + sp;

                LinearLayout parentChip = new LinearLayout(activity);
                parentChip.setOrientation(LinearLayout.HORIZONTAL);
                parentChip.setGravity(Gravity.CENTER_VERTICAL);
                parentChip.setBackground(boxBg(0xffffffff, 0xffcbd5e1, 1, 6));
                parentChip.setPadding(dp(4), dp(3), dp(6), dp(3));

                View icon = PokeZSprites.pokemonIconView(activity, sp, 28, KALOS_BLUE);
                LinearLayout.LayoutParams ilp = (LinearLayout.LayoutParams) icon.getLayoutParams();
                ilp.setMarginEnd(dp(4));
                parentChip.addView(icon, ilp);

                TextView pNameTv = txt(name, 10, 0xff0f172a, true);
                pNameTv.setSingleLine(true);
                pNameTv.setEllipsize(TextUtils.TruncateAt.END);
                parentChip.addView(pNameTv, new LinearLayout.LayoutParams(0, -2, 1f));

                LinearLayout.LayoutParams pclp = new LinearLayout.LayoutParams(0, -2, 1f);
                if (occ > 1) {
                    TextView plusTv = txt("+", 13f, 0xff1e3a8a, true);
                    plusTv.setPadding(dp(4), 0, dp(4), 0);
                    pairRow.addView(plusTv);
                }
                pairRow.addView(parentChip, pclp);
            }
        }
        if (occ > 0) {
            lightCard.addView(pairRow);
        } else {
            TextView emptyDc = txt("Day Care is empty (Route 7)", 10, 0xff64748b, false);
            emptyDc.setPadding(0, dp(3), 0, dp(5));
            lightCard.addView(emptyDc);
        }

        View divider = new View(activity);
        divider.setBackgroundColor(0xffcbd5e1);
        LinearLayout.LayoutParams dvp = new LinearLayout.LayoutParams(-1, dp(1));
        dvp.bottomMargin = dp(4);
        lightCard.addView(divider, dvp);

        TextView peHdr = txt("PARTY EGGS", 10, 0xff1e3a8a, true);
        peHdr.setPadding(0, 0, 0, dp(3));
        lightCard.addView(peHdr);

        int eggs = 0;
        JSONArray party = lastLiveObj != null ? lastLiveObj.optJSONArray("party") : null;
        if (party != null) {
            for (int i = 0; i < party.length(); i++) {
                JSONObject mon = party.optJSONObject(i);
                if (mon == null || !mon.optBoolean("is_egg")) continue;
                eggs++;
                int sp = mon.optInt("species");
                JSONObject spObj = speciesById.get(sp);
                String name = spObj != null ? spObj.optString("name", "#" + sp) : "#" + sp;
                int cycles = mon.optInt("egg_cycles");
                int steps = mon.optInt("egg_steps");
                int flame = mon.optInt("egg_steps_flame");

                LinearLayout eggChip = new LinearLayout(activity);
                eggChip.setOrientation(LinearLayout.VERTICAL);
                eggChip.setBackground(boxBg(0xffffffff, 0xffe2e8f0, 1, 6));
                eggChip.setPadding(dp(5), dp(4), dp(5), dp(4));

                LinearLayout er = new LinearLayout(activity);
                er.setGravity(Gravity.CENTER_VERTICAL);
                er.setPadding(0, 0, 0, dp(3));
                View eIcon = PokeZSprites.pokemonIconView(activity, sp, 24, 0xff22c55e);
                LinearLayout.LayoutParams eilp = (LinearLayout.LayoutParams) eIcon.getLayoutParams();
                eilp.setMarginEnd(dp(4));
                er.addView(eIcon, eilp);

                TextView eTxt = txt(String.format(Locale.ROOT, "Egg #%d (%s) · %d steps left",
                        eggs, name, steps), 9, 0xff0f172a, true);
                eTxt.setSingleLine(true);
                eTxt.setEllipsize(TextUtils.TruncateAt.END);
                er.addView(eTxt, new LinearLayout.LayoutParams(0, -2, 1f));

                TextView flamePill = badge(flame + "⚡", 0xffea580c);
                er.addView(flamePill);
                eggChip.addView(er);

                int hatchMax = (spObj != null && spObj.optInt("hatch", 0) > 0) ? spObj.optInt("hatch") : 20;
                int doneCycles = Math.max(0, hatchMax - cycles);
                LinearLayout bar = makeHpBar(doneCycles, Math.max(1, hatchMax), 5);
                eggChip.addView(bar, new LinearLayout.LayoutParams(-1, dp(5)));

                LinearLayout.LayoutParams eclp = new LinearLayout.LayoutParams(-1, -2);
                eclp.bottomMargin = dp(3);
                lightCard.addView(eggChip, eclp);
            }
        }
        if (eggs == 0) lightCard.addView(txt("No Eggs in party", 10, 0xff64748b, false));
        content.addView(lightCard);
    }

    private int blendColor(int base, int tint, float alpha) {
        float inv = 1f - alpha;
        int r = Math.round(Color.red(base) * inv + Color.red(tint) * alpha);
        int g = Math.round(Color.green(base) * inv + Color.green(tint) * alpha);
        int b = Math.round(Color.blue(base) * inv + Color.blue(tint) * alpha);
        return Color.argb(Color.alpha(base), r, g, b);
    }

    private int hpBarColor(int hp, int hpMax) {
        if (hp <= 0 || hpMax <= 0) return 0xffdc2626;
        float frac = (float) hp / (float) hpMax;
        if (frac > 0.50f) return 0xff22c55e;
        if (frac > 0.20f) return 0xfff59e0b;
        return 0xffef4444;
    }

    private LinearLayout makeHpBar(int hp, int hpMax, int heightDp) {
        return PokeZTheme.hpBarView(activity, hp, hpMax, heightDp);
    }

    private LinearLayout glossCmdBtn(String label, int iconId, int topC, int midC, int botC, int strokeC, Runnable onTap) {
        LinearLayout btn = new LinearLayout(activity);
        btn.setOrientation(LinearLayout.HORIZONTAL);
        btn.setGravity(Gravity.CENTER);
        btn.setPadding(dp(8), dp(5), dp(8), dp(5));
        btn.setBackground(PokeZTheme.battlePillCmd(activity, topC, midC, botC, strokeC));
        View ic = PokeZTheme.iconView(activity, iconId, 14, 0xffffffff);
        LinearLayout.LayoutParams ilp = (LinearLayout.LayoutParams) ic.getLayoutParams();
        ilp.setMarginEnd(dp(5));
        btn.addView(ic, ilp);
        TextView tv = txt(label, 11f, 0xffffffff, true);
        tv.setSingleLine(true);
        tv.setShadowLayer(2f, 0f, dp(1), 0xaa000000);
        btn.addView(tv);
        if (onTap != null) btn.setOnClickListener(v -> {
            PokeZSfx.playForLabel(label);
            onTap.run();
        });
        return btn;
    }

    private void renderBattleTopBar() {
        if (!battleTopShown && battleTopRoot.getVisibility() == View.GONE) {
            return;
        }
        battleTopShown = false;
        battleTopRoot.removeAllViews();
        battleTopRoot.setVisibility(View.GONE);
        syncTouchable(battleTopRoot, false);
    }

    private TextView actionPill(String label, int bg, int border, Runnable onTap) {
        TextView tv = txt(label, 12f, 0xffffffff, true);
        tv.setGravity(Gravity.CENTER);
        tv.setPadding(dp(10), dp(6), dp(10), dp(6));
        tv.setBackground(boxBg(bg, border, border != 0 ? 1 : 0, 8));
        PokeZTheme.applyTextShadow(activity, tv);
        if (onTap != null) {
            tv.setOnClickListener(v -> {
                PokeZSfx.playForLabel(label);
                onTap.run();
            });
        }
        return PokeZTheme.makeInteractive(tv);
    }

    private String computeBattleDockSignature() {
        android.util.DisplayMetrics dm = activity.getResources().getDisplayMetrics();
        boolean inBattleLive = lastLiveObj != null && lastLiveObj.optBoolean("in_battle");
        if (!uiInBattle && !inBattleLive && uiBattlePromptState != 6 && uiBattlePromptState != 7) {
            return "IDLE|" + uiSceneCode + "|" + uiRawBottomVisible + "|" + uiBattlePromptState
                    + "|" + uiWazaForgetLive + "|" + uiFacilityKind + "|" + cfg.oneScreenMode
                    + "|" + cfg.nativeGen6Ui + "|" + cfg.uiTheme;
        }
        JSONObject pBtl = lastLiveObj != null ? lastLiveObj.optJSONObject("player_battler") : null;
        JSONObject eBtl = lastLiveObj != null ? lastLiveObj.optJSONObject("enemy_battler") : null;
        int eSp = eBtl != null ? eBtl.optInt("species", 0) : 0;
        StringBuilder sb = new StringBuilder(512);
        sb.append(uiSceneCode).append('|')
                .append(uiInBattle).append('|')
                .append(inBattleLive).append('|')
                .append(uiRawBottomVisible).append('|')
                .append(uiBattlePromptState).append('|')
                .append(uiWazaForgetLive).append('|')
                .append(uiFacilityKind).append('|')
                .append(uiMacroBusy).append('|')
                .append(battleDeckCollapsed).append('|')
                .append(cfg.uiTheme).append('|')
                .append(cfg.oneScreenMode).append('|')
                .append(cfg.nativeGen6Ui).append('|')
                .append(cfg.lastPokeballId).append('|')
                .append(dexReady).append('|')
                .append(megaArmed).append('|')
                .append(pendingTargetMoveSlot).append('|')
                .append(pendingTargetMega).append('|')
                .append(pendingTargetActorPos).append('|')
                .append(pendingTargetActorSpecies).append('|')
                .append(selectedBallId).append('|')
                .append(dm.widthPixels).append('x').append(dm.heightPixels).append('|')
                .append(caughtSet.size()).append('/').append(seenSet.size()).append('|')
                .append(eSp > 0 && caughtSet.contains(eSp)).append('/')
                .append(eSp > 0 && seenSet.contains(eSp)).append('|');
        if (lastLiveObj != null) {
            sb.append(lastLiveObj.optInt("pending_learn_move_id", 0)).append('|')
                    .append(lastLiveObj.optBoolean("hard_level_cap")).append('|')
                    .append(lastLiveObj.optInt("level_cap", 12)).append('|')
                    .append(lastLiveObj.isNull("enemy_caught")
                            ? "n"
                            : (lastLiveObj.optBoolean("enemy_caught") ? "1" : "0"))
                    .append('|')
                    .append(lastLiveObj.optInt("battle_rule", 0)).append(':')
                    .append(lastLiveObj.optInt("active_battle_pos", 0)).append(':')
                    .append(lastLiveObj.optInt("active_battle_slot_idx", 0)).append('|')
                    .append(String.valueOf(pBtl)).append('|')
                    .append(String.valueOf(eBtl)).append('|')
                    .append(String.valueOf(lastLiveObj.optJSONArray("battle_field"))).append('|')
                    .append(String.valueOf(lastLiveObj.optJSONArray("pokeballs")));
        }
        return sb.toString();
    }

    private void renderBattleDock() {
        String startSig = computeBattleDockSignature();
        if (startSig.equals(lastBattleDockSig)) {
            return;
        }
        battleRoot.removeAllViews();
        boolean evolutionMoveLearnPrompt = uiSceneCode == 18
                && !uiRawBottomVisible
                && (uiBattlePromptState == 6 || uiBattlePromptState == 7);
        boolean battleAllowedScene = uiSceneCode == 3 || uiSceneCode == 1 || uiSceneCode == 4;
        boolean inBattle = battleAllowedScene
                && (uiInBattle || (lastLiveObj != null && lastLiveObj.optBoolean("in_battle")));
        if ((!inBattle && !evolutionMoveLearnPrompt) || uiFacilityKind == 1) {
            battleRoot.setBackground(null);
            syncBattleDockWindow(false, false, 0);
            battleRoot.setVisibility(View.GONE);
            syncTouchable(battleRoot, false);
            lastBattleDockSig = startSig;
            return;
        }

        boolean eidosMode = cfg.oneScreenMode && cfg.nativeGen6Ui;
        if (!eidosMode) {
            battleRoot.setBackground(null);
            syncBattleDockWindow(false, false, 0);
            if (!inBattle) {
                battleRoot.setVisibility(View.GONE);
                syncTouchable(battleRoot, false);
                lastBattleDockSig = startSig;
                return;
            }
            renderLegacyBattleDock();
            lastBattleDockSig = computeBattleDockSignature();
            return;
        }

        // Screens 33 & 37: Floating lower-right Archetype A Shift / Move Learn / Give Up Prompts (deck hidden)
        if (!uiRawBottomVisible && (uiBattlePromptState == 1 || uiBattlePromptState == 2
                || uiBattlePromptState == 6 || uiBattlePromptState == 7)) {
            battleRoot.setBackground(null);
            android.util.DisplayMetrics dm = activity.getResources().getDisplayMetrics();
            float aspect = (float) dm.widthPixels / Math.max(1, dm.heightPixels);
            int bottomMarginDp = (dm.widthPixels >= dp(520) && aspect >= 1.55f) ? 74 : 24;
            syncBattleDockWindow(false, true, bottomMarginDp);

            int cardWidthDp = (uiBattlePromptState == 6 || uiBattlePromptState == 7) ? 292
                    : (uiBattlePromptState == 1 ? 256 : 248);
            LinearLayout card = new LinearLayout(activity);
            card.setOrientation(LinearLayout.VERTICAL);
            card.setBackground(PokeZTheme.glassPanel(activity, 0xf2112240, 0xf6081224, 0xbb38bdf8, 1, 13));
            card.setPadding(dp(12), dp(10), dp(12), dp(10));

            if (uiBattlePromptState == 6 || uiBattlePromptState == 7) {
                int pendingMv = lastLiveObj != null ? lastLiveObj.optInt("pending_learn_move_id", 0) : 0;
                if (pendingMv > 0) {
                    JSONObject mvMeta = (dexReady && pendingMv > 0) ? moveById.get(pendingMv) : null;
                    String mvName = mvMeta != null ? mvMeta.optString("name", "Move #" + pendingMv) : ("Move #" + pendingMv);
                    int mvType = mvMeta != null ? mvMeta.optInt("t", 0) : 0;
                    int mvCat = mvMeta != null ? mvMeta.optInt("cat", 1) : 1;
                    int pwr = mvMeta != null ? mvMeta.optInt("pwr", 0) : 0;
                    int acc = mvMeta != null ? mvMeta.optInt("acc", 0) : 0;
                    int pp = mvMeta != null ? mvMeta.optInt("pp", 0) : 0;
                    int tCol = (mvType >= 0 && mvType < TYPE_COLORS.length) ? TYPE_COLORS[mvType] : KALOS_BLUE;
                    String tShort = (mvType >= 0 && mvType < TYPE_SHORT.length) ? TYPE_SHORT[mvType] : "---";

                    LinearLayout mvCard = new LinearLayout(activity);
                    mvCard.setOrientation(LinearLayout.VERTICAL);
                    mvCard.setBackground(PokeZTheme.battleMoveCard(activity, tCol));
                    mvCard.setPadding(dp(9), dp(7), dp(9), dp(7));

                    LinearLayout mvTop = new LinearLayout(activity);
                    mvTop.setOrientation(LinearLayout.HORIZONTAL);
                    mvTop.setGravity(Gravity.CENTER_VERTICAL);
                    View emblem = PokeZTheme.typeEmblemView(activity, mvType, 18);
                    LinearLayout.LayoutParams elp = (LinearLayout.LayoutParams) emblem.getLayoutParams();
                    elp.setMarginEnd(dp(6));
                    mvTop.addView(emblem, elp);
                    TextView nmTv = txt(mvName, 12.5f, 0xffffffff, true);
                    nmTv.setSingleLine(true);
                    nmTv.setEllipsize(TextUtils.TruncateAt.END);
                    mvTop.addView(nmTv, new LinearLayout.LayoutParams(0, -2, 1f));
                    mvTop.addView(badge(tShort, 0x88081224));
                    ImageView catIv = PokeZTheme.moveCategoryIconView(activity, mvCat, 13);
                    LinearLayout.LayoutParams cilp = (LinearLayout.LayoutParams) catIv.getLayoutParams();
                    cilp.setMarginStart(dp(3));
                    mvTop.addView(catIv, cilp);
                    mvCard.addView(mvTop);

                    TextView stTv = txt(
                            "POW " + (pwr > 0 ? pwr : "—")
                                    + "  ·  ACC " + (acc > 0 ? acc : "—")
                                    + "  ·  PP " + (pp > 0 ? (pp + "/" + pp) : "—"),
                            10f, 0xffe2e8f0, true);
                    stTv.setPadding(0, dp(3), 0, 0);
                    mvCard.addView(stTv);

                    LinearLayout.LayoutParams mclp = new LinearLayout.LayoutParams(-1, -2);
                    mclp.bottomMargin = dp(6);
                    card.addView(mvCard, mclp);
                }
                card.addView(txt(uiBattlePromptState == 6
                                ? "Replace a move?"
                                : "Give up on learning this move?",
                        11.5f, 0xfff8fafc, true));
            } else {
                card.addView(txt(uiBattlePromptState == 1 ? "Switch Pokémon?" : "Confirm choice?",
                        11.5f, 0xfff8fafc, true));
            }

            String yesLbl = uiBattlePromptState == 1 ? "SWITCH POKÉMON  (A)"
                    : uiBattlePromptState == 6 ? "YES — REPLACE  (A)"
                    : uiBattlePromptState == 7 ? "YES — GIVE UP  (A)"
                    : "YES  (A)";
            TextView yesBtn = actionPill(yesLbl, 0xff16a34a, 0xff86efac,
                    () -> PokeZCompanion.nativeUiAction(77));
            yesBtn.setGravity(Gravity.CENTER);
            yesBtn.setPadding(dp(14), dp(8), dp(14), dp(8));
            yesBtn.setBackground(PokeZTheme.battleGlossCmd(activity, 0xff22c55e, 0xff16a34a, 0xff14532d, 0xff86efac, 8));
            if (uiBattlePromptState == 1) {
                PokeZTheme.setLeftIcon(activity, yesBtn, PokeZTheme.ICON_SWAP, 16, 6);
            }
            LinearLayout.LayoutParams ylp = new LinearLayout.LayoutParams(-1, -2);
            ylp.topMargin = dp(7);
            card.addView(yesBtn, ylp);

            String noLbl = uiBattlePromptState == 1 ? "KEEP FIGHTING  (B)"
                    : uiBattlePromptState == 6 ? "NO — KEEP MOVES  (B)"
                    : uiBattlePromptState == 7 ? "NO — LEARN IT  (B)"
                    : "NO  (B)";
            TextView noBtn = actionPill(noLbl, 0xff1d4ed8, 0xff93c5fd,
                    () -> PokeZCompanion.nativeUiAction(78));
            noBtn.setGravity(Gravity.CENTER);
            noBtn.setPadding(dp(14), dp(8), dp(14), dp(8));
            noBtn.setBackground(PokeZTheme.battleGlossCmd(activity, 0xff3b82f6, 0xff2563eb, 0xff1e3a8a, 0xff93c5fd, 8));
            if (uiBattlePromptState == 1) {
                PokeZTheme.setLeftIcon(activity, noBtn, PokeZTheme.ICON_SWORDS, 16, 6);
            }
            LinearLayout.LayoutParams nlp = new LinearLayout.LayoutParams(-1, -2);
            nlp.topMargin = dp(6);
            card.addView(noBtn, nlp);

            battleRoot.addView(card, new LinearLayout.LayoutParams(dp(cardWidthDp), -2));
            battleRoot.setVisibility(View.VISIBLE);
            syncTouchable(battleRoot, true);
            lastBattleDockSig = startSig;
            return;
        }

        if (!inBattle || (!uiRawBottomVisible && uiWazaForgetLive)) {
            battleRoot.setBackground(null);
            syncBattleDockWindow(false, false, 0);
            battleRoot.setVisibility(View.GONE);
            syncTouchable(battleRoot, false);
            lastBattleDockSig = startSig;
            return;
        }

        int outerBorder = (cfg.uiTheme == 0) ? 0xaa3b82f6 : KALOS_BLUE;
        int screenW = activity.getResources().getDisplayMetrics().widthPixels;
        boolean wideDeck = screenW >= dp(520);
        int dockW = wideDeck
                ? Math.min(dp(920), screenW)
                : Math.min(dp(480), screenW);

        // If user popped up the raw 3DS bottom screen via BAG/SWITCH, keep overlay slim
        if (uiRawBottomVisible) {
            battleRoot.setBackground(null);
            syncBattleDockWindow(false);
            LinearLayout strip = new LinearLayout(activity);
            strip.setOrientation(LinearLayout.HORIZONTAL);
            strip.setGravity(Gravity.CENTER_VERTICAL);
            strip.setBackground(boxBg(0xe60f172a, outerBorder, 1, 10));
            strip.setPadding(dp(8), dp(4), dp(8), dp(4));

            JSONObject eBtl = lastLiveObj != null ? lastLiveObj.optJSONObject("enemy_battler") : null;
            if (eBtl != null && dexReady) {
                int eSp = eBtl.optInt("species");
                JSONObject eObj = speciesById.get(eSp);
                if (eObj != null) {
                    int[] eTypes = resolveEnemyTypes(eBtl, eObj);
                    int eT1 = eTypes[0];
                    int eT2 = eTypes[1];
                    int eT3 = eTypes[2];
                    String eName = (eBtl.optBoolean("is_shiny") ? "★ " : "")
                            + eObj.optString("name", "#" + eSp) + " Lv" + eBtl.optInt("level");
                    strip.addView(txt("vs " + eName + " ", 10, 0xfff8fafc, true));
                    if (eT1 >= 0 && eT1 < TYPE_SHORT.length) strip.addView(badge(TYPE_SHORT[eT1], TYPE_COLORS[eT1]));
                    if (eT2 >= 0 && eT2 < TYPE_SHORT.length && eT2 != eT1) strip.addView(badge(TYPE_SHORT[eT2], TYPE_COLORS[eT2]));
                    if (eT3 >= 0 && eT3 < TYPE_SHORT.length && eT3 != eT1 && eT3 != eT2) strip.addView(badge(TYPE_SHORT[eT3], TYPE_COLORS[eT3]));
                }
            } else {
                strip.addView(txt("3DS Touch View ", 10, 0xffcbd5e1, true));
            }
            View sp = new View(activity);
            strip.addView(sp, new LinearLayout.LayoutParams(dp(8), 1, 1f));
            strip.addView(actionPill("◀ Combat Deck", KALOS_BLUE, 0xff93c5fd,
                    () -> PokeZCompanion.nativeSetRawBottomScreen(false)));

            battleRoot.addView(strip, new LinearLayout.LayoutParams(-2, -2));
            battleRoot.setVisibility(View.VISIBLE);
            syncTouchable(battleRoot, true);
            lastBattleDockSig = startSig;
            return;
        }

        if (battleDeckCollapsed) {
            battleRoot.setBackground(null);
            syncBattleDockWindow(false);
            TextView restorePill = actionPill("▲ Battle Deck", 0xe20d1a30, 0xff3b82f6, () -> {
                battleDeckCollapsed = false;
                renderBattleDock();
            });
            restorePill.setBackground(PokeZTheme.glassPanel(activity, 0xe8162a4d, 0xe80a1426, 0xff60a5fa, 1, 14));
            restorePill.setPadding(dp(14), dp(6), dp(14), dp(6));
            battleRoot.addView(restorePill, new LinearLayout.LayoutParams(-2, -2));
            battleRoot.setVisibility(View.VISIBLE);
            syncTouchable(battleRoot, true);
            lastBattleDockSig = startSig;
            return;
        }

        battleRoot.setBackground(PokeZTheme.battleLowerDeckBg(activity));
        syncBattleDockWindow(true);

        JSONObject pBtl = lastLiveObj != null ? lastLiveObj.optJSONObject("player_battler") : null;
        JSONObject eBtl = lastLiveObj != null ? lastLiveObj.optJSONObject("enemy_battler") : null;
        JSONArray moves = pBtl != null ? pBtl.optJSONArray("moves") : null;
        JSONArray party = lastLiveObj != null ? lastLiveObj.optJSONArray("party") : null;
        JSONArray balls = lastLiveObj != null ? lastLiveObj.optJSONArray("pokeballs") : null;
        int battleRule = lastLiveObj != null ? lastLiveObj.optInt("battle_rule", 0) : 0;
        int activePos = lastLiveObj != null ? lastLiveObj.optInt("active_battle_pos", 0) : 0;
        int activeSlotIdx = lastLiveObj != null ? lastLiveObj.optInt("active_battle_slot_idx", 0) : 0;
        JSONArray battleField = lastLiveObj != null ? lastLiveObj.optJSONArray("battle_field") : null;
        boolean isMultiBattle = (battleRule == 1 || battleRule == 2 || battleRule == 4)
                && battleField != null && battleField.length() > 0;
        int pSp = pBtl != null ? pBtl.optInt("species", 0) : 0;
        if (!isMultiBattle || pSp == 0
                || (pendingTargetMoveSlot >= 0
                        && (activePos != pendingTargetActorPos || pSp != pendingTargetActorSpecies))) {
            pendingTargetMoveSlot = -1;
        }
        JSONObject selfSlot = null;
        if (isMultiBattle) {
            for (int f = 0; f < battleField.length(); f++) {
                JSONObject sl = battleField.optJSONObject(f);
                if (sl != null && sl.optBoolean("is_self")) {
                    selfSlot = sl;
                    break;
                }
            }
        }
        JSONObject pSpObj = (dexReady && pSp > 0) ? speciesById.get(pSp) : null;

        int eSp = eBtl != null ? eBtl.optInt("species") : 0;
        JSONObject eObj = (dexReady && eSp > 0) ? speciesById.get(eSp) : null;
        int[] eTypes = resolveEnemyTypes(eBtl, eObj);
        int eT1 = eTypes[0];
        int eT2 = eTypes[1];
        int eT3 = eTypes[2];
        int eAbl = eBtl != null ? eBtl.optInt("ability", 0) : 0;
        int pAbl = pBtl != null ? pBtl.optInt("ability", 0) : 0;

        // Persistent edge-to-edge lower combat command deck sitting cleanly inside the consolidated bottom band
        LinearLayout dock = new LinearLayout(activity);
        dock.setOrientation(LinearLayout.VERTICAL);
        dock.setBackground(null);
        dock.setPadding(dp(10), dp(2), dp(10), dp(3));

        boolean hasBalls = balls != null && balls.length() > 0;

        // 1. Target Selection Panel (Multi-Battles) OR Expanded Combat Command Deck
        if (isMultiBattle && pendingTargetMoveSlot >= 0) {
            LinearLayout targetPanel = buildMultiTargetSelectorPanel(
                    moves, pAbl, battleRule, activePos, battleField, selfSlot, pSpObj);
            if (targetPanel != null) {
                dock.addView(targetPanel, new LinearLayout.LayoutParams(-1, -2));
            } else {
                pendingTargetMoveSlot = -1;
            }
        }
        if (!isMultiBattle || pendingTargetMoveSlot < 0) {
            // Compact Battle Command Deck:
            // Upper: [Mega Orb Capsule + compact foe intel above 2x2 Move Grid] (left) | [Frosted-Glass 3-Ball Carousel Pod] (right)
            // Lower: Stadium-Pill [BAG] | [POKÉMON] | [RUN/BACK]
            LinearLayout leftCol = new LinearLayout(activity);
            leftCol.setOrientation(LinearLayout.VERTICAL);

            LinearLayout megaBar = new LinearLayout(activity);
            megaBar.setOrientation(LinearLayout.HORIZONTAL);
            megaBar.setGravity(Gravity.CENTER_VERTICAL);

            LinearLayout megaPill = new LinearLayout(activity);
            megaPill.setOrientation(LinearLayout.HORIZONTAL);
            megaPill.setGravity(Gravity.CENTER_VERTICAL);
            megaPill.setPadding(dp(6), dp(1), dp(9), dp(1));
            megaPill.setBackground(PokeZTheme.glassPanel(activity,
                    megaArmed ? 0xee7e22ce : 0xd4132647,
                    megaArmed ? 0xee4c1d95 : 0xd4091529,
                    megaArmed ? KALOS_GOLD : 0xaa7dd3fc, 1, 14));
            View megaIc = PokeZTheme.megaOrbView(activity, 18, megaArmed);
            LinearLayout.LayoutParams milp = (LinearLayout.LayoutParams) megaIc.getLayoutParams();
            milp.setMarginEnd(dp(5));
            megaPill.addView(megaIc, milp);
            TextView megaTv = txt(megaArmed ? "MEGA ARMED" : "Mega Evolution",
                    10.5f, megaArmed ? 0xfffef08a : 0xffffffff, true);
            megaTv.setShadowLayer(2f, 0f, dp(1), 0xaa000000);
            megaPill.addView(megaTv);
            megaPill.setOnClickListener(v -> {
                megaArmed = !megaArmed;
                renderBattleDock();
            });
            megaBar.addView(megaPill);
            if (isMultiBattle && pSp > 0) {
                String actName = pSpObj != null ? pSpObj.optString("name", "#" + pSp) : ("#" + pSp);
                TextView actPill = microBadge("▶ " + actName, 0xff0369a1);
                LinearLayout.LayoutParams aplp = new LinearLayout.LayoutParams(-2, -2);
                aplp.setMarginStart(dp(6));
                megaBar.addView(actPill, aplp);
            }
            megaBar.addView(new View(activity), new LinearLayout.LayoutParams(dp(4), 1, 1f));
            if (uiMacroBusy) {
                megaBar.addView(badge("SENDING…", 0xffd97706));
            }
            if (lastLiveObj != null && lastLiveObj.optBoolean("hard_level_cap")) {
                megaBar.addView(badge("CAP Lv." + lastLiveObj.optInt("level_cap", 12), 0xffd97706));
            }
            if (isMultiBattle) {
                ArrayList<JSONObject> foes = collectOrderedFieldSlots(battleField, battleRule, true);
                int aliveFoes = 0;
                for (JSONObject foe : foes) {
                    if (foe.optInt("hp", 0) > 0) aliveFoes++;
                }
                if (battleRule == 4 && aliveFoes > 0) {
                    megaBar.addView(microBadge("×" + aliveFoes + " FOES", 0xffb91c1c));
                }
                int shown = 0;
                for (JSONObject foe : foes) {
                    if (foe.optInt("hp", 0) <= 0 || shown >= 2) continue;
                    int fSp = foe.optInt("species", 0);
                    JSONObject fObj = (dexReady && fSp > 0) ? speciesById.get(fSp) : null;
                    int[] fT = resolveEnemyTypes(foe, fObj);
                    if (fT[0] >= 0 && fT[0] < TYPE_SHORT.length) {
                        TextView tb = microBadge(TYPE_SHORT[fT[0]], TYPE_COLORS[fT[0]]);
                        LinearLayout.LayoutParams tblp = new LinearLayout.LayoutParams(-2, -2);
                        tblp.setMarginStart(dp(2));
                        megaBar.addView(tb, tblp);
                    }
                    if (battleRule != 4 && fT[1] >= 0 && fT[1] < TYPE_SHORT.length && fT[1] != fT[0]) {
                        TextView tb2 = microBadge(TYPE_SHORT[fT[1]], TYPE_COLORS[fT[1]]);
                        LinearLayout.LayoutParams tblp2 = new LinearLayout.LayoutParams(-2, -2);
                        tblp2.setMarginStart(dp(2));
                        megaBar.addView(tb2, tblp2);
                    }
                    shown++;
                }
            } else if (eBtl != null && eObj != null) {
                boolean liveKnown = lastLiveObj != null && !lastLiveObj.isNull("enemy_caught");
                boolean isCaught = liveKnown ? lastLiveObj.optBoolean("enemy_caught") : caughtSet.contains(eSp);
                if (isCaught) {
                    View bIc = PokeZTheme.iconView(activity, PokeZTheme.ICON_POKEBALL, 13, 0xffdc2626);
                    LinearLayout.LayoutParams bilp = (LinearLayout.LayoutParams) bIc.getLayoutParams();
                    bilp.setMarginEnd(dp(3));
                    megaBar.addView(bIc, bilp);
                } else if (seenSet.contains(eSp)) {
                    View rIc = PokeZTheme.iconView(activity, PokeZTheme.ICON_UNCAUGHT_RING, 13, 0xfff59e0b);
                    LinearLayout.LayoutParams rilp = (LinearLayout.LayoutParams) rIc.getLayoutParams();
                    rilp.setMarginEnd(dp(3));
                    megaBar.addView(rIc, rilp);
                } else {
                    megaBar.addView(badge("NEW", 0xff2563eb));
                }
                if (eT1 >= 0 && eT1 < TYPE_SHORT.length) megaBar.addView(badge(TYPE_SHORT[eT1], TYPE_COLORS[eT1]));
                if (eT2 >= 0 && eT2 < TYPE_SHORT.length && eT2 != eT1) megaBar.addView(badge(TYPE_SHORT[eT2], TYPE_COLORS[eT2]));
                if (eT3 >= 0 && eT3 < TYPE_SHORT.length && eT3 != eT1 && eT3 != eT2) megaBar.addView(badge(TYPE_SHORT[eT3], TYPE_COLORS[eT3]));
            }
            if (!hasBalls) {
                TextView hideBtn = actionPill("▾", 0xc812223d, 0xaa7dd3fc, () -> {
                    battleDeckCollapsed = true;
                    renderBattleDock();
                });
                hideBtn.setPadding(dp(8), dp(2), dp(8), dp(2));
                megaBar.addView(hideBtn);
            }
            leftCol.addView(megaBar);

            LinearLayout movesGrid = buildBattleMovesGrid(
                    moves, pAbl, eT1, eT2, eT3, eAbl,
                    isMultiBattle, battleRule, activePos, battleField, selfSlot, pSpObj, pSp);
            LinearLayout.LayoutParams mglp = new LinearLayout.LayoutParams(-1, -2);
            mglp.topMargin = dp(2);
            leftCol.addView(movesGrid, mglp);

            if (wideDeck && hasBalls) {
                LinearLayout upperRow = new LinearLayout(activity);
                upperRow.setOrientation(LinearLayout.HORIZONTAL);
                upperRow.setGravity(Gravity.BOTTOM);

                upperRow.addView(leftCol, new LinearLayout.LayoutParams(0, -2, 1.45f));

                LinearLayout ballCard = buildBallCarouselCard(balls, true);
                LinearLayout.LayoutParams bclp = new LinearLayout.LayoutParams(0, -2, 1.0f);
                bclp.setMarginStart(dp(10));
                upperRow.addView(ballCard, bclp);
                dock.addView(upperRow);
            } else {
                dock.addView(leftCol);
                if (hasBalls) {
                    LinearLayout bRow = buildBallCarouselCard(balls, !wideDeck);
                    LinearLayout.LayoutParams brlp = new LinearLayout.LayoutParams(-1, -2);
                    brlp.topMargin = dp(5);
                    dock.addView(bRow, brlp);
                }
            }
        }

        // Bottom Stadium-Pill 3-Button Command Bar: BAG | POKÉMON | RUN (or ◀ BACK for 2nd/3rd ally)
        LinearLayout cmdRow = new LinearLayout(activity);
        cmdRow.setOrientation(LinearLayout.HORIZONTAL);
        cmdRow.setPadding(0, dp(3), 0, 0);
        LinearLayout bagBtn = glossCmdBtn("BAG", PokeZTheme.ICON_BAG,
                0xfffbbf24, 0xffe67e22, 0xffb45309, 0xfffef08a,
                () -> {
                    pendingTargetMoveSlot = -1;
                    battleBagTargetMode = 0;
                    lastBattleBagKey = "";
                    PokeZCompanion.nativeRequestLiveBag();
                    showBattleBagOverlay(0);
                });
        LinearLayout partyBtn = glossCmdBtn("POKÉMON", PokeZTheme.ICON_POKEBALL,
                0xff4ade80, 0xff16a34a, 0xff15803d, 0xffbbf7d0, () -> {
                    pendingTargetMoveSlot = -1;
                    battlePartySelectedIdx = pickFirstConsciousBenchIdx(lastLiveObj);
                    battlePartySummaryOpen = false;
                    showBattlePartyOverlay();
                });
        boolean multiBack = isMultiBattle && activeSlotIdx > 0;
        LinearLayout runBtn = glossCmdBtn(multiBack ? "◀ BACK" : "RUN", PokeZTheme.ICON_RUN,
                0xff60a5fa, 0xff2563eb, 0xff1d4ed8, 0xffbfdbfe,
                () -> {
                    pendingTargetMoveSlot = -1;
                    PokeZCompanion.nativeUiAction(22);
                });

        cmdRow.addView(bagBtn, new LinearLayout.LayoutParams(0, -2, 1.0f));
        LinearLayout.LayoutParams plp = new LinearLayout.LayoutParams(0, -2, 1.05f);
        plp.setMarginStart(dp(8));
        cmdRow.addView(partyBtn, plp);
        LinearLayout.LayoutParams rlp = new LinearLayout.LayoutParams(0, -2, 1.05f);
        rlp.setMarginStart(dp(8));
        cmdRow.addView(runBtn, rlp);
        dock.addView(cmdRow);

        battleRoot.addView(dock, new LinearLayout.LayoutParams(dockW, -2));
        battleRoot.setVisibility(View.VISIBLE);
        PokeZTheme.makeClickablesInteractive(battleRoot);
        syncTouchable(battleRoot, true);
        lastBattleDockSig = computeBattleDockSignature();
    }

    private static int[] resolveEnemyTypes(JSONObject eBtl, JSONObject eObj) {
        if (eBtl != null && eBtl.has("type1") && !eBtl.isNull("type1")) {
            int t1 = eBtl.optInt("type1", -1);
            int t2 = eBtl.isNull("type2") ? -1 : eBtl.optInt("type2", -1);
            int t3 = eBtl.isNull("type3") ? -1 : eBtl.optInt("type3", -1);
            return new int[]{t1, t2, t3};
        }
        if (eObj != null) {
            int t1 = eObj.optInt("t1", -1);
            int rawT2 = eObj.optInt("t2", 255);
            int t2 = (rawT2 == 255 || rawT2 == t1) ? -1 : rawT2;
            return new int[]{t1, t2, -1};
        }
        return new int[]{-1, -1, -1};
    }

    private static int effectiveMoveTarget(int rawTgt, int mvId, JSONObject selfSlot, JSONObject selfSpObj) {
        if (rawTgt == 13 && mvId == 174) {
            int[] uTypes = resolveEnemyTypes(selfSlot, selfSpObj);
            if (uTypes[0] == 7 || uTypes[1] == 7 || uTypes[2] == 7) {
                return 0; // Ghost-type Curse targets 1 Pokémon
            }
            return 7; // Non-Ghost Curse targets Self
        }
        return rawTgt;
    }

    private static String moveTargetScopeLabel(int effTgt) {
        switch (effTgt) {
            case 0: return "1 TGT";
            case 1: return "ALLY/SELF";
            case 2: return "1 ALLY";
            case 3: return "1 FOE";
            case 4: return "ALL ADJ";
            case 5: return "ALL FOES";
            case 6: return "ALL ALLIES";
            case 7: return "SELF";
            case 8: return "ALL FIELD";
            case 9: return "RND FOE";
            case 10: return "FIELD";
            case 11: return "FOE SIDE";
            case 12: return "OUR SIDE";
            default: return "AUTO";
        }
    }

    private static int moveTargetScopeColor(int effTgt) {
        switch (effTgt) {
            case 0:
            case 3: return 0xff1d4ed8;
            case 1:
            case 2:
            case 6:
            case 12: return 0xff0f766e;
            case 4: return 0xffd97706;
            case 5:
            case 9:
            case 11: return 0xffb91c1c;
            case 7: return 0xff0369a1;
            case 8:
            case 10: return 0xff6d28d9;
            default: return 0xff475569;
        }
    }

    private static boolean isTripleAdjacent(int userPos, int targetPos, boolean targetIsEnemy, boolean dist) {
        if (dist) return true;
        int pCol = userPos / 2;
        int tCol = targetIsEnemy ? (2 - (targetPos / 2)) : (targetPos / 2);
        return Math.abs(pCol - tCol) <= 1;
    }

    /** Returns 0=unaffected, 1=selectable single target, 2=automatically affected by spread/field/self. */
    private static int slotTargetStatus(int effTgt, int battleRule, int userPos, boolean dist, JSONObject slot) {
        if (slot == null || slot.optInt("hp", 0) <= 0) return 0;
        boolean isEnemy = slot.optBoolean("is_enemy");
        boolean isSelf = slot.optBoolean("is_self");
        int pos = slot.optInt("pos", 0);
        boolean adjOk = (battleRule != 2) || isTripleAdjacent(userPos, pos, isEnemy, dist);
        switch (effTgt) {
            case 0: return (!isSelf && adjOk) ? 1 : 0;
            case 1: return !isEnemy ? 1 : 0;
            case 2: return (!isEnemy && !isSelf) ? 1 : 0;
            case 3: return (isEnemy && adjOk) ? 1 : 0;
            case 4: return (!isSelf && adjOk) ? 2 : 0;
            case 5: return (isEnemy && adjOk) ? 2 : 0;
            case 6:
            case 12: return !isEnemy ? 2 : 0;
            case 7: return isSelf ? 2 : 0;
            case 8:
            case 10: return 2;
            case 9:
            case 11:
            case 13: return isEnemy ? 2 : 0;
            default: return isEnemy ? 2 : 0;
        }
    }

    private static ArrayList<JSONObject> collectOrderedFieldSlots(JSONArray battleField, int battleRule, boolean enemies) {
        ArrayList<JSONObject> out = new ArrayList<>();
        if (battleField == null) return out;
        SparseArray<JSONObject> byPos = new SparseArray<>();
        for (int i = 0; i < battleField.length(); i++) {
            JSONObject sl = battleField.optJSONObject(i);
            if (sl != null && sl.optBoolean("is_enemy") == enemies) {
                byPos.put(sl.optInt("pos", 0), sl);
            }
        }
        int[] order;
        if (enemies) {
            order = (battleRule == 2) ? new int[]{5, 3, 1}
                    : (battleRule == 4 ? new int[]{1, 3, 5, 7, 9} : new int[]{1, 3});
        } else {
            order = (battleRule == 2) ? new int[]{0, 2, 4}
                    : (battleRule == 4 ? new int[]{0} : new int[]{0, 2});
        }
        for (int pos : order) {
            JSONObject sl = byPos.get(pos);
            if (sl != null) {
                out.add(sl);
                byPos.remove(pos);
            }
        }
        for (int i = 0; i < byPos.size(); i++) {
            out.add(byPos.valueAt(i));
        }
        return out;
    }

    private TextView microBadge(String s, int color) {
        TextView tv = txt(s, 8.5f, 0xffffffff, true);
        tv.setPadding(dp(4), dp(1), dp(4), dp(1));
        tv.setBackground(PokeZTheme.glossButton(
                activity,
                blendColor(color, 0xffffffff, 0.14f),
                blendColor(color, 0xff000000, 0.24f),
                0x55ffffff,
                4));
        tv.setSingleLine(true);
        PokeZTheme.applyTextShadow(activity, tv);
        return tv;
    }

    private LinearLayout buildMultiTargetSelectorPanel(
            JSONArray moves,
            int pAbl,
            int battleRule,
            int activePos,
            JSONArray battleField,
            JSONObject selfSlot,
            JSONObject selfSpObj) {
        if (moves == null || pendingTargetMoveSlot < 0 || pendingTargetMoveSlot >= moves.length()) {
            return null;
        }
        JSONObject mvState = moves.optJSONObject(pendingTargetMoveSlot);
        int mvId = mvState != null ? mvState.optInt("id", 0) : 0;
        if (mvId <= 0) return null;
        JSONObject mvMeta = (dexReady && mvId > 0) ? moveById.get(mvId) : null;
        String mvName = mvMeta != null ? mvMeta.optString("name", "Move #" + mvId) : ("Move #" + mvId);
        int mvType = mvMeta != null ? mvMeta.optInt("t", 0) : 0;
        int mvCat = mvMeta != null ? mvMeta.optInt("cat", 1) : 1;
        int rawTgt = mvMeta != null ? mvMeta.optInt("tgt", 0) : 0;
        boolean dist = mvMeta != null && mvMeta.optBoolean("dist", false);
        int effTgt = effectiveMoveTarget(rawTgt, mvId, selfSlot, selfSpObj);
        boolean needsManualTarget = effTgt <= 3;
        final int spreadTargetPos = (effTgt == 7) ? activePos : 10;

        LinearLayout panel = new LinearLayout(activity);
        panel.setOrientation(LinearLayout.VERTICAL);
        panel.setBackground(PokeZTheme.glassPanel(activity, 0xe810203a, 0xe8081224, 0xaa38bdf8, 1, 10));
        panel.setPadding(dp(8), dp(4), dp(8), dp(5));

        LinearLayout hdr = new LinearLayout(activity);
        hdr.setOrientation(LinearLayout.HORIZONTAL);
        hdr.setGravity(Gravity.CENTER_VERTICAL);
        View emb = PokeZTheme.typeEmblemView(activity, mvType, 16);
        LinearLayout.LayoutParams elp = (LinearLayout.LayoutParams) emb.getLayoutParams();
        elp.setMarginEnd(dp(5));
        hdr.addView(emb, elp);

        TextView mTv = txt(mvName, 12f, 0xffffffff, true);
        mTv.setSingleLine(true);
        PokeZTheme.applyTextShadow(activity, mTv);
        hdr.addView(mTv);

        TextView scopePill = microBadge(moveTargetScopeLabel(effTgt), moveTargetScopeColor(effTgt));
        LinearLayout.LayoutParams splp = new LinearLayout.LayoutParams(-2, -2);
        splp.setMarginStart(dp(6));
        hdr.addView(scopePill, splp);

        String hint;
        switch (effTgt) {
            case 0:
            case 1:
            case 2:
            case 3:
                hint = "Tap a target below";
                break;
            case 4:
                hint = "⚠ Hits ALL adjacent (incl. ally!)";
                break;
            case 5:
                hint = "Hits all adjacent foes";
                break;
            case 6:
            case 12:
                hint = "Affects your team";
                break;
            case 7:
                hint = "Affects user only";
                break;
            case 8:
            case 10:
                hint = "Affects everyone on field";
                break;
            case 9:
                hint = "Hits a random foe";
                break;
            case 11:
                hint = "Targets enemy side";
                break;
            default:
                hint = "Auto-target";
                break;
        }
        TextView hintTv = txt("  ·  " + hint, 10f, effTgt == 4 ? 0xfffde047 : 0xffcbd5e1, effTgt == 4);
        hintTv.setSingleLine(true);
        hintTv.setEllipsize(TextUtils.TruncateAt.END);
        hdr.addView(hintTv, new LinearLayout.LayoutParams(0, -2, 1f));

        if (!needsManualTarget) {
            TextView useBtn = actionPill("USE  (A)", 0xff16a34a, 0xff86efac, () -> {
                int mSlot = pendingTargetMoveSlot;
                boolean mMega = pendingTargetMega;
                pendingTargetMoveSlot = -1;
                megaArmed = false;
                battlePartyOpen = false;
                PokeZCompanion.nativeRequestBattleMoveTarget(mSlot, mMega, spreadTargetPos);
                renderBattleDock();
            });
            useBtn.setBackground(PokeZTheme.battleGlossCmd(activity, 0xff22c55e, 0xff15803d, 0xff14532d, 0xff86efac, 7));
            useBtn.setPadding(dp(10), dp(3), dp(10), dp(3));
            LinearLayout.LayoutParams ulp = new LinearLayout.LayoutParams(-2, -2);
            ulp.setMarginEnd(dp(5));
            hdr.addView(useBtn, ulp);
        }

        TextView cancelBtn = actionPill("◀ Moves", 0xff1e293b, 0xff64748b, () -> {
            PokeZSfx.playCancel();
            pendingTargetMoveSlot = -1;
            renderBattleDock();
        });
        cancelBtn.setPadding(dp(8), dp(3), dp(8), dp(3));
        hdr.addView(cancelBtn);
        panel.addView(hdr);

        ArrayList<JSONObject> foes = collectOrderedFieldSlots(battleField, battleRule, true);
        ArrayList<JSONObject> allies = collectOrderedFieldSlots(battleField, battleRule, false);
        if (!foes.isEmpty()) {
            panel.addView(buildTargetFieldRow(
                    "FOES", foes, effTgt, battleRule, activePos, dist, mvType, mvId, mvCat, pAbl,
                    needsManualTarget, spreadTargetPos));
        }
        if (!allies.isEmpty()) {
            panel.addView(buildTargetFieldRow(
                    "TEAM", allies, effTgt, battleRule, activePos, dist, mvType, mvId, mvCat, pAbl,
                    needsManualTarget, spreadTargetPos));
        }
        return panel;
    }

    private LinearLayout buildTargetFieldRow(
            String rowLabel,
            ArrayList<JSONObject> slots,
            int effTgt,
            int battleRule,
            int activePos,
            boolean dist,
            int mvType,
            int mvId,
            int mvCat,
            int pAbl,
            boolean needsManualTarget,
            int spreadTargetPos) {
        LinearLayout row = new LinearLayout(activity);
        row.setOrientation(LinearLayout.HORIZONTAL);
        row.setGravity(Gravity.CENTER_VERTICAL);
        LinearLayout.LayoutParams rlp = new LinearLayout.LayoutParams(-1, -2);
        rlp.topMargin = dp(4);
        row.setLayoutParams(rlp);

        TextView lblTv = txt(rowLabel, 8.5f, 0xff94a3b8, true);
        lblTv.setGravity(Gravity.CENTER);
        row.addView(lblTv, new LinearLayout.LayoutParams(dp(34), -2));

        boolean compactRow = slots.size() >= 4;
        for (int i = 0; i < slots.size(); i++) {
            JSONObject sl = slots.get(i);
            int sPos = sl.optInt("pos", 0);
            int sSp = sl.optInt("species", 0);
            int sLvl = sl.optInt("level", 1);
            int sHp = sl.optInt("hp", 0);
            int sHpMax = Math.max(1, sl.optInt("hp_max", 1));
            int sAbl = sl.optInt("ability", 0);
            boolean sEnemy = sl.optBoolean("is_enemy");
            boolean sSelf = sl.optBoolean("is_self");
            JSONObject sObj = (dexReady && sSp > 0) ? speciesById.get(sSp) : null;
            int[] sTypes = resolveEnemyTypes(sl, sObj);
            int sT1 = sTypes[0];
            int sT2 = sTypes[1];
            int sT3 = sTypes[2];
            String sName = (sl.optBoolean("is_shiny") ? "★ " : "")
                    + (sObj != null ? sObj.optString("name", "#" + sSp) : ("#" + sSp));
            int typeColor = (sT1 >= 0 && sT1 < TYPE_COLORS.length) ? TYPE_COLORS[sT1] : KALOS_BLUE;

            int status = slotTargetStatus(effTgt, battleRule, activePos, dist, sl);
            int topC, botC, borderC;
            if (status == 1) {
                topC = 0xee1b3b6f;
                botC = 0xee0f2347;
                borderC = 0xfffacc15;
            } else if (status == 2) {
                if (effTgt == 4 && !sEnemy && !sSelf) {
                    topC = 0xee452707;
                    botC = 0xee291604;
                    borderC = 0xfff59e0b;
                } else if (sEnemy || effTgt == 8 || effTgt == 10) {
                    topC = 0xee45181a;
                    botC = 0xee280d10;
                    borderC = 0xfff97316;
                } else {
                    topC = 0xee0c3b2e;
                    botC = 0xee06241b;
                    borderC = 0xff10b981;
                }
            } else {
                topC = 0xaa0f1b30;
                botC = 0xaa09111f;
                borderC = 0xff334155;
            }

            LinearLayout card = new LinearLayout(activity);
            card.setOrientation(LinearLayout.VERTICAL);
            card.setBackground(PokeZTheme.glassPanel(activity, topC, botC, borderC, status > 0 ? 2 : 1, 8));
            card.setPadding(dp(compactRow ? 4 : 6), dp(3), dp(compactRow ? 4 : 6), dp(3));
            if (status == 0) {
                card.setAlpha(0.48f);
            }

            LinearLayout top = new LinearLayout(activity);
            top.setOrientation(LinearLayout.HORIZONTAL);
            top.setGravity(Gravity.CENTER_VERTICAL);
            if (!compactRow) {
                View ic = PokeZSprites.pokemonIconView(activity, sSp, 18, typeColor);
                LinearLayout.LayoutParams ilp = (LinearLayout.LayoutParams) ic.getLayoutParams();
                ilp.setMarginEnd(dp(4));
                top.addView(ic, ilp);
            }
            TextView nTv = txt(sName, compactRow ? 9.5f : 10.5f, 0xffffffff, true);
            nTv.setSingleLine(true);
            nTv.setEllipsize(TextUtils.TruncateAt.END);
            top.addView(nTv, new LinearLayout.LayoutParams(0, -2, 1f));
            top.addView(txt("Lv" + sLvl, 8.5f, 0xffcbd5e1, true));
            card.addView(top);

            View hpTrack = new View(activity);
            int hpColor = (sHp <= 0) ? 0xff475569
                    : (sHp * 2 > sHpMax ? 0xff22c55e : (sHp * 5 > sHpMax ? 0xfff59e0b : 0xffef4444));
            LinearLayout hpOuter = new LinearLayout(activity);
            hpOuter.setOrientation(LinearLayout.HORIZONTAL);
            hpOuter.setBackgroundColor(0xff1e293b);
            LinearLayout.LayoutParams hpolp = new LinearLayout.LayoutParams(-1, dp(3));
            hpolp.topMargin = dp(2);
            hpolp.bottomMargin = dp(2);
            float frac = Math.max(0f, Math.min(1f, (float) sHp / sHpMax));
            hpTrack.setBackgroundColor(hpColor);
            if (frac > 0f) {
                hpOuter.addView(hpTrack, new LinearLayout.LayoutParams(0, -1, frac));
            }
            if (frac < 1f) {
                View rem = new View(activity);
                hpOuter.addView(rem, new LinearLayout.LayoutParams(0, -1, 1f - frac));
            }
            card.addView(hpOuter, hpolp);

            LinearLayout bot = new LinearLayout(activity);
            bot.setOrientation(LinearLayout.HORIZONTAL);
            bot.setGravity(Gravity.CENTER_VERTICAL);
            if (sT1 >= 0 && sT1 < TYPE_SHORT.length) {
                bot.addView(microBadge(TYPE_SHORT[sT1], TYPE_COLORS[sT1]));
            }
            if (!compactRow && sT2 >= 0 && sT2 < TYPE_SHORT.length && sT2 != sT1) {
                TextView t2b = microBadge(TYPE_SHORT[sT2], TYPE_COLORS[sT2]);
                LinearLayout.LayoutParams t2lp = new LinearLayout.LayoutParams(-2, -2);
                t2lp.setMarginStart(dp(2));
                bot.addView(t2b, t2lp);
            }
            bot.addView(new View(activity), new LinearLayout.LayoutParams(dp(2), 1, 1f));

            if (sHp > 0 && mvCat != 0 && (status == 1 || status == 2) && effTgt != 7 && sT1 >= 0 && sT1 < TYPE_SHORT.length) {
                float mult = PokeZCompanion.nativeMoveEffectivenessEx(mvType, mvId, pAbl, sT1, sT2, sT3, sAbl, false);
                TextView eb = effectBadge(mult);
                eb.setTextSize(8.5f);
                eb.setPadding(dp(4), dp(1), dp(4), dp(1));
                LinearLayout.LayoutParams eblp = new LinearLayout.LayoutParams(-2, -2);
                eblp.setMarginEnd(dp(3));
                bot.addView(eb, eblp);
            }

            String tag;
            int tagBg;
            if (sHp <= 0) {
                tag = "FAINTED";
                tagBg = 0xff334155;
            } else if (status == 1) {
                tag = "TARGET";
                tagBg = 0xffca8a04;
            } else if (status == 2) {
                if (effTgt == 4 && !sEnemy && !sSelf) {
                    tag = "⚠ ALLY";
                    tagBg = 0xffd97706;
                } else if (sEnemy) {
                    tag = effTgt == 9 ? "RND?" : "HITS";
                    tagBg = 0xffdc2626;
                } else if (sSelf) {
                    tag = "SELF";
                    tagBg = 0xff059669;
                } else {
                    tag = "AFFECTED";
                    tagBg = 0xff059669;
                }
            } else if (!sEnemy && sSelf) {
                tag = "USER";
                tagBg = 0xff0369a1;
            } else if (battleRule == 2 && !isTripleAdjacent(activePos, sPos, sEnemy, dist)) {
                tag = "FAR";
                tagBg = 0xff334155;
            } else {
                tag = "SAFE";
                tagBg = 0xff334155;
            }
            bot.addView(microBadge(tag, tagBg));
            card.addView(bot);

            if (status == 1 || (!needsManualTarget && status == 2)) {
                final int fireTargetPos = (status == 1) ? sPos : spreadTargetPos;
                card.setOnClickListener(v -> {
                    PokeZSfx.playDecide();
                    int mSlot = pendingTargetMoveSlot;
                    boolean mMega = pendingTargetMega;
                    pendingTargetMoveSlot = -1;
                    megaArmed = false;
                    battlePartyOpen = false;
                    PokeZCompanion.nativeRequestBattleMoveTarget(mSlot, mMega, fireTargetPos);
                    renderBattleDock();
                });
            }

            LinearLayout.LayoutParams clp = new LinearLayout.LayoutParams(0, -2, 1f);
            if (i > 0) clp.setMarginStart(dp(4));
            row.addView(card, clp);
        }
        return row;
    }

    private LinearLayout buildBattleMovesGrid(
            JSONArray moves, int pAbl, int eT1, int eT2, int eT3, int eAbl,
            boolean isMultiBattle, int battleRule, int activePos, JSONArray battleField,
            JSONObject selfSlot, JSONObject selfSpObj, int pSp) {
        int moveCount = moves != null ? Math.min(4, moves.length()) : 0;
        int cardsCount = moveCount > 0 ? moveCount : 4;
        LinearLayout movesGrid = new LinearLayout(activity);
        movesGrid.setOrientation(LinearLayout.VERTICAL);
        LinearLayout curRow = null;
        for (int i = 0; i < cardsCount; i++) {
            if (curRow == null || i % 2 == 0) {
                curRow = new LinearLayout(activity);
                curRow.setOrientation(LinearLayout.HORIZONTAL);
                if (i > 0) curRow.setPadding(0, dp(3), 0, 0);
                movesGrid.addView(curRow);
            }
            final int slotIdx = i;
            JSONObject mvState = (moves != null && i < moves.length()) ? moves.optJSONObject(i) : null;
            int mvId = mvState != null ? mvState.optInt("id") : 0;
            int mvPp = mvState != null ? mvState.optInt("pp") : 0;
            int mvPpMax = mvState != null ? mvState.optInt("pp_max") : 0;
            JSONObject mvMeta = (dexReady && mvId > 0) ? moveById.get(mvId) : null;
            String mvName = mvMeta != null ? mvMeta.optString("name", "Move " + (i + 1))
                    : (mvId > 0 ? ("Move #" + mvId) : ("Move Slot " + (i + 1)));
            int mvType = mvMeta != null ? mvMeta.optInt("t", 0) : 0;
            int mvCat = mvMeta != null ? mvMeta.optInt("cat", 1) : 1;
            int rawTgt = mvMeta != null ? mvMeta.optInt("tgt", 0) : 0;
            boolean dist = mvMeta != null && mvMeta.optBoolean("dist", false);
            int effTgt = effectiveMoveTarget(rawTgt, mvId, selfSlot, selfSpObj);
            if (mvPpMax == 0 && mvMeta != null) {
                int basePp = mvMeta.optInt("pp", 0);
                mvPp = basePp;
                mvPpMax = basePp;
            }
            int typeColor = (mvType >= 0 && mvType < TYPE_COLORS.length) ? TYPE_COLORS[mvType] : 0xff64748b;

            LinearLayout chip = new LinearLayout(activity);
            chip.setOrientation(LinearLayout.HORIZONTAL);
            chip.setGravity(Gravity.CENTER_VERTICAL);
            chip.setBackground(PokeZTheme.battleMoveCard(activity, typeColor));
            chip.setPadding(dp(8), dp(3), dp(8), dp(3));
            chip.setOnClickListener(v -> {
                if (isMultiBattle && moves != null && slotIdx < moves.length() && mvId > 0) {
                    PokeZSfx.playSelect();
                    pendingTargetMoveSlot = slotIdx;
                    pendingTargetMega = megaArmed;
                    pendingTargetActorPos = activePos;
                    pendingTargetActorSpecies = pSp;
                    renderBattleDock();
                } else {
                    int code = (megaArmed ? 11 : 1) + slotIdx;
                    megaArmed = false;
                    battlePartyOpen = false;
                    PokeZCompanion.nativeUiAction(code);
                    renderBattleDock();
                }
            });

            View emblem = PokeZTheme.typeEmblemView(activity, mvType, 17);
            LinearLayout.LayoutParams elp = (LinearLayout.LayoutParams) emblem.getLayoutParams();
            elp.setMarginEnd(dp(6));
            chip.addView(emblem, elp);

            LinearLayout contentCol = new LinearLayout(activity);
            contentCol.setOrientation(LinearLayout.VERTICAL);

            TextView nm = txt(mvName, 13f, 0xffffffff, true);
            nm.setSingleLine(true);
            nm.setEllipsize(TextUtils.TruncateAt.END);
            PokeZTheme.applyTextShadow(activity, nm);
            contentCol.addView(nm);

            LinearLayout meta = new LinearLayout(activity);
            meta.setGravity(Gravity.CENTER_VERTICAL);
            meta.setPadding(0, dp(1), 0, 0);
            if (mvMeta != null && mvType >= 0 && mvType < TYPE_SHORT.length) {
                meta.addView(badge(TYPE_SHORT[mvType], 0x88081224));
                String catTag = (mvCat == 0) ? "STA" : (mvCat == 2 ? "SPC" : "PHY");
                meta.addView(badge(catTag, 0x88081224));
                if (isMultiBattle) {
                    TextView scopeB = badge(moveTargetScopeLabel(effTgt), moveTargetScopeColor(effTgt));
                    scopeB.setTextSize(9f);
                    scopeB.setPadding(dp(4), dp(1), dp(4), dp(1));
                    meta.addView(scopeB);
                }
                if (mvCat == 0) {
                    if (!isMultiBattle) {
                        meta.addView(badge("STAT", 0x881e293b));
                    }
                } else if (isMultiBattle && battleField != null) {
                    float bestMult = -1f;
                    boolean allSame = true;
                    for (int f = 0; f < battleField.length(); f++) {
                        JSONObject sl = battleField.optJSONObject(f);
                        if (sl == null || !sl.optBoolean("is_enemy") || sl.optInt("hp", 0) <= 0) continue;
                        if (battleRule == 2 && !isTripleAdjacent(activePos, sl.optInt("pos", 0), true, dist)) continue;
                        int fSp = sl.optInt("species", 0);
                        JSONObject fObj = (dexReady && fSp > 0) ? speciesById.get(fSp) : null;
                        int[] fT = resolveEnemyTypes(sl, fObj);
                        if (fT[0] < 0 || fT[0] >= TYPE_SHORT.length) continue;
                        float m = PokeZCompanion.nativeMoveEffectivenessEx(
                                mvType, mvId, pAbl, fT[0], fT[1], fT[2], sl.optInt("ability", 0), false);
                        if (bestMult < 0f) {
                            bestMult = m;
                        } else {
                            if (Math.abs(m - bestMult) > 0.05f) allSame = false;
                            if (m > bestMult) bestMult = m;
                        }
                    }
                    if (bestMult >= 0f) {
                        TextView eb = effectBadge(bestMult);
                        if (!allSame) {
                            eb.setText(eb.getText() + "+");
                        }
                        meta.addView(eb);
                    } else if (eT1 >= 0 && eT1 < TYPE_SHORT.length) {
                        float mult = PokeZCompanion.nativeMoveEffectivenessEx(mvType, mvId, pAbl, eT1, eT2, eT3, eAbl, false);
                        meta.addView(effectBadge(mult));
                    }
                } else if (eT1 >= 0 && eT1 < TYPE_SHORT.length) {
                    float mult = PokeZCompanion.nativeMoveEffectivenessEx(mvType, mvId, pAbl, eT1, eT2, eT3, eAbl, false);
                    meta.addView(effectBadge(mult));
                }
            }
            meta.addView(new View(activity), new LinearLayout.LayoutParams(dp(2), 1, 1f));
            if (mvPpMax > 0) {
                int ppColor = (mvPp <= 0) ? 0xfffca5a5 : (mvPp <= Math.max(1, mvPpMax / 4) ? 0xfffef08a : 0xffffffff);
                TextView ppTv = txt(String.format(Locale.ROOT, "%d/%d", mvPp, mvPpMax), 9.5f, ppColor, true);
                ppTv.setShadowLayer(2f, 0f, dp(1), 0xaa000000);
                meta.addView(ppTv);
            }
            contentCol.addView(meta);
            chip.addView(contentCol, new LinearLayout.LayoutParams(0, -2, 1f));

            LinearLayout.LayoutParams clp = new LinearLayout.LayoutParams(0, -2, 1f);
            if (i % 2 > 0) clp.setMarginStart(dp(6));
            curRow.addView(chip, clp);
        }
        if (cardsCount % 2 == 1 && curRow != null) {
            LinearLayout.LayoutParams slp = new LinearLayout.LayoutParams(0, 1, 1f);
            slp.setMarginStart(dp(6));
            curRow.addView(new View(activity), slp);
        }
        return movesGrid;
    }

    private LinearLayout buildBallCarouselCard(JSONArray balls, boolean showHideBtn) {
        int selIdx = 0;
        for (int i = 0; i < balls.length(); i++) {
            JSONObject b = balls.optJSONObject(i);
            if (b != null && b.optInt("id") == selectedBallId) {
                selIdx = i;
                break;
            }
        }
        JSONObject curBall = balls.optJSONObject(selIdx);
        final int chosenId = curBall != null ? curBall.optInt("id") : 4;
        final int chosenQty = curBall != null ? curBall.optInt("qty") : 0;
        selectedBallId = chosenId;
        String ballName = itemNames.get(chosenId);
        if (ballName == null || ballName.isEmpty()) ballName = "Ball #" + chosenId;

        boolean narrow = showHideBtn && activity.getResources().getDisplayMetrics().widthPixels < dp(520);

        LinearLayout card = new LinearLayout(activity);
        card.setOrientation(LinearLayout.VERTICAL);
        card.setBackground(PokeZTheme.battleCarouselPod(activity));
        card.setPadding(dp(8), dp(4), dp(8), dp(4));

        final int curIdxFinal = selIdx;
        int len = balls.length();

        if (narrow) {
            // Single compact horizontal frosted Quick-Throw strip for narrow screens
            LinearLayout row = new LinearLayout(activity);
            row.setOrientation(LinearLayout.HORIZONTAL);
            row.setGravity(Gravity.CENTER_VERTICAL);

            TextView prevBtn = actionPill("◀", KALOS_NAVY, 0xff4b6a9b, () -> cycleSelectedBall(balls, curIdxFinal, -1));
            prevBtn.setPadding(dp(6), dp(5), dp(6), dp(5));
            row.addView(prevBtn);

            LinearLayout activePedestal = new LinearLayout(activity);
            activePedestal.setGravity(Gravity.CENTER);
            activePedestal.setPadding(dp(4), dp(4), dp(4), dp(4));
            activePedestal.setBackground(PokeZTheme.ballSpotlightBg(activity));
            activePedestal.addView(PokeZSprites.pokeballIconView(activity, chosenId, 28));
            LinearLayout.LayoutParams aplp = new LinearLayout.LayoutParams(-2, -2);
            aplp.setMarginStart(dp(4));
            aplp.setMarginEnd(dp(4));
            row.addView(activePedestal, aplp);

            TextView bNameTv = txt(ballName + " ×" + chosenQty, 9.5f, 0xffffffff, true);
            bNameTv.setSingleLine(true);
            bNameTv.setEllipsize(TextUtils.TruncateAt.END);
            row.addView(bNameTv, new LinearLayout.LayoutParams(0, -2, 1f));

            TextView nextBtn = actionPill("▶", KALOS_NAVY, 0xff4b6a9b, () -> cycleSelectedBall(balls, curIdxFinal, 1));
            nextBtn.setPadding(dp(6), dp(5), dp(6), dp(5));
            LinearLayout.LayoutParams nblp = new LinearLayout.LayoutParams(-2, -2);
            nblp.setMarginStart(dp(3));
            row.addView(nextBtn, nblp);

            TextView throwBtn = actionPill("THROW", 0xffdc2626, 0xfffca5a5,
                    () -> PokeZCompanion.nativeQuickThrowBall(chosenId));
            throwBtn.setBackground(PokeZTheme.battlePillCmd(activity, 0xffff6b6b, 0xffdc2626, 0xff991b1b, 0xfffca5a5));
            throwBtn.setPadding(dp(10), dp(5), dp(10), dp(5));
            LinearLayout.LayoutParams tblp = new LinearLayout.LayoutParams(-2, -2);
            tblp.setMarginStart(dp(5));
            row.addView(throwBtn, tblp);

            TextView hideBtn = actionPill("▾", 0xff1e293b, 0xff475569, () -> {
                battleDeckCollapsed = true;
                renderBattleDock();
            });
            hideBtn.setPadding(dp(6), dp(5), dp(6), dp(5));
            LinearLayout.LayoutParams hlp = new LinearLayout.LayoutParams(-2, -2);
            hlp.setMarginStart(dp(4));
            row.addView(hideBtn, hlp);

            card.addView(row);
            return card;
        }

        // Wide Fold Frosted-Glass Quick-Throw Poké Ball Carousel Pod (6b80b078.jpg)
        LinearLayout topHdr = new LinearLayout(activity);
        topHdr.setGravity(Gravity.CENTER_VERTICAL);
        topHdr.setPadding(0, 0, 0, dp(3));
        TextView title = txt("Quick-Throw Poké Ball Carousel", 9.5f, 0xffe0f2fe, true);
        title.setGravity(Gravity.CENTER);
        topHdr.addView(title, new LinearLayout.LayoutParams(0, -2, 1f));
        if (showHideBtn) {
            TextView hideBtn = actionPill("▾", 0x991e293b, 0x8864748b, () -> {
                battleDeckCollapsed = true;
                renderBattleDock();
            });
            hideBtn.setPadding(dp(6), dp(1), dp(6), dp(1));
            topHdr.addView(hideBtn);
        }
        card.addView(topHdr);

        // Frosted inner stadium-pill track holding circular < / > chevrons + swipeable HD ball spotlight
        LinearLayout trackRow = new LinearLayout(activity);
        trackRow.setOrientation(LinearLayout.HORIZONTAL);
        trackRow.setGravity(Gravity.CENTER_VERTICAL);
        trackRow.setBackground(PokeZTheme.battleCarouselTrack(activity));
        trackRow.setPadding(dp(7), dp(2), dp(7), dp(2));

        TextView prevBtn = txt("‹", 15f, 0xffe0f2fe, true);
        prevBtn.setGravity(Gravity.CENTER);
        prevBtn.setBackground(PokeZTheme.ballCircleArrowBg(activity));
        prevBtn.setPadding(0, 0, dp(1), dp(2));
        prevBtn.setOnClickListener(v -> cycleSelectedBall(balls, curIdxFinal, -1));
        trackRow.addView(prevBtn, new LinearLayout.LayoutParams(dp(24), dp(24)));

        LinearLayout strip = new LinearLayout(activity);
        strip.setOrientation(LinearLayout.HORIZONTAL);
        strip.setGravity(Gravity.CENTER);
        attachCarouselSwipeOrTap(strip, balls, curIdxFinal, null);

        if (len >= 2) {
            int prevIdx = (selIdx - 1 + len) % len;
            JSONObject pb = balls.optJSONObject(prevIdx);
            int pId = pb != null ? pb.optInt("id") : chosenId;
            int pQty = pb != null ? pb.optInt("qty") : 0;
            FrameLayout pSlot = buildCarouselBallBadge(pId, pQty, false);
            attachCarouselSwipeOrTap(pSlot, balls, curIdxFinal, () -> cycleSelectedBall(balls, curIdxFinal, -1));
            LinearLayout.LayoutParams pvlp = new LinearLayout.LayoutParams(dp(38), dp(38));
            pvlp.setMarginEnd(dp(6));
            strip.addView(pSlot, pvlp);
        }

        FrameLayout activeSlot = buildCarouselBallBadge(chosenId, chosenQty, true);
        attachCarouselSwipeOrTap(activeSlot, balls, curIdxFinal, null);
        strip.addView(activeSlot, new LinearLayout.LayoutParams(dp(50), dp(46)));

        if (len >= 2) {
            int nextIdx = (selIdx + 1) % len;
            JSONObject nb = balls.optJSONObject(nextIdx);
            int nId = nb != null ? nb.optInt("id") : chosenId;
            int nQty = nb != null ? nb.optInt("qty") : 0;
            FrameLayout nSlot = buildCarouselBallBadge(nId, nQty, false);
            attachCarouselSwipeOrTap(nSlot, balls, curIdxFinal, () -> cycleSelectedBall(balls, curIdxFinal, 1));
            LinearLayout.LayoutParams nvlp = new LinearLayout.LayoutParams(dp(38), dp(38));
            nvlp.setMarginStart(dp(6));
            strip.addView(nSlot, nvlp);
        }

        trackRow.addView(strip, new LinearLayout.LayoutParams(0, -2, 1f));

        TextView nextBtn = txt("›", 15f, 0xffe0f2fe, true);
        nextBtn.setGravity(Gravity.CENTER);
        nextBtn.setBackground(PokeZTheme.ballCircleArrowBg(activity));
        nextBtn.setPadding(dp(1), 0, 0, dp(2));
        nextBtn.setOnClickListener(v -> cycleSelectedBall(balls, curIdxFinal, 1));
        trackRow.addView(nextBtn, new LinearLayout.LayoutParams(dp(24), dp(24)));
        card.addView(trackRow);

        LinearLayout bottomBar = new LinearLayout(activity);
        bottomBar.setOrientation(LinearLayout.HORIZONTAL);
        bottomBar.setGravity(Gravity.CENTER_VERTICAL);
        bottomBar.setPadding(dp(2), dp(2), dp(2), 0);

        TextView bNameTv = txt(ballName + " ×" + chosenQty, 10f, 0xffffffff, true);
        bNameTv.setSingleLine(true);
        bNameTv.setEllipsize(TextUtils.TruncateAt.END);
        bottomBar.addView(bNameTv, new LinearLayout.LayoutParams(0, -2, 1f));

        TextView throwBtn = actionPill("THROW", 0xffdc2626, 0xfffca5a5,
                () -> PokeZCompanion.nativeQuickThrowBall(chosenId));
        throwBtn.setBackground(PokeZTheme.battlePillCmd(activity, 0xffff6b6b, 0xffdc2626, 0xff991b1b, 0xfffca5a5));
        throwBtn.setPadding(dp(14), dp(3), dp(14), dp(3));
        LinearLayout.LayoutParams tblp = new LinearLayout.LayoutParams(-2, -2);
        tblp.setMarginStart(dp(6));
        bottomBar.addView(throwBtn, tblp);
        card.addView(bottomBar);
        return card;
    }

    private FrameLayout buildCarouselBallBadge(int ballId, int ballQty, boolean active) {
        FrameLayout slot = new FrameLayout(activity);
        slot.setClipChildren(false);
        slot.setClipToPadding(false);

        if (active) {
            LinearLayout pedestal = new LinearLayout(activity);
            pedestal.setGravity(Gravity.CENTER);
            pedestal.setBackground(PokeZTheme.ballSpotlightBg(activity));
            pedestal.addView(PokeZSprites.pokeballIconView(activity, ballId, 36));
            slot.addView(pedestal, new FrameLayout.LayoutParams(dp(44), dp(44), Gravity.CENTER));
        } else {
            LinearLayout holder = new LinearLayout(activity);
            holder.setGravity(Gravity.CENTER);
            holder.setAlpha(0.80f);
            holder.addView(PokeZSprites.pokeballIconView(activity, ballId, 28));
            slot.addView(holder, new FrameLayout.LayoutParams(dp(32), dp(32), Gravity.CENTER));
        }

        TextView qtyPill = txt("×" + ballQty, active ? 8.5f : 7.5f, 0xff0f172a, true);
        qtyPill.setBackground(PokeZTheme.ballQtyPillBg(activity));
        qtyPill.setPadding(dp(4), dp(1), dp(4), dp(1));
        qtyPill.setSingleLine(true);
        FrameLayout.LayoutParams qlp = new FrameLayout.LayoutParams(-2, -2, Gravity.BOTTOM | Gravity.END);
        slot.addView(qtyPill, qlp);
        return slot;
    }

    private void attachCarouselSwipeOrTap(View target, JSONArray balls, int curIdxFinal, Runnable onTap) {
        final float[] downX = new float[1];
        target.setOnTouchListener((v, e) -> {
            switch (e.getActionMasked()) {
                case MotionEvent.ACTION_DOWN:
                    downX[0] = e.getRawX();
                    return true;
                case MotionEvent.ACTION_UP: {
                    float dx = e.getRawX() - downX[0];
                    if (Math.abs(dx) >= dp(24)) {
                        cycleSelectedBall(balls, curIdxFinal, dx < 0 ? 1 : -1);
                    } else if (onTap != null && Math.abs(dx) < dp(12)) {
                        onTap.run();
                    }
                    return true;
                }
                default:
                    return true;
            }
        });
    }

    private void renderLegacyBattleDock() {
        if (lastLiveObj == null || !lastLiveObj.optBoolean("in_battle") || !dexReady) {
            battleRoot.setVisibility(View.GONE);
            syncTouchable(battleRoot, false);
            return;
        }
        JSONObject pBtl = lastLiveObj.optJSONObject("player_battler");
        JSONObject eBtl = lastLiveObj.optJSONObject("enemy_battler");
        if (pBtl == null || eBtl == null) {
            battleRoot.setVisibility(View.GONE);
            syncTouchable(battleRoot, false);
            return;
        }
        JSONArray moves = pBtl.optJSONArray("moves");
        if (moves == null || moves.length() == 0) {
            battleRoot.setVisibility(View.GONE);
            syncTouchable(battleRoot, false);
            return;
        }

        int eSp = eBtl.optInt("species");
        JSONObject eObj = speciesById.get(eSp);
        if (eObj == null) {
            battleRoot.setVisibility(View.GONE);
            syncTouchable(battleRoot, false);
            return;
        }
        int[] eTypes = resolveEnemyTypes(eBtl, eObj);
        int eT1 = eTypes[0];
        int eT2 = eTypes[1];
        int eT3 = eTypes[2];
        int eAbl = eBtl.optInt("ability", 0);
        int pAbl = pBtl.optInt("ability", 0);
        String eName = (eBtl.optBoolean("is_shiny") ? "★ " : "") + eObj.optString("name", "#" + eSp) + " Lv" + eBtl.optInt("level");

        LinearLayout dock = new LinearLayout(activity);
        dock.setOrientation(LinearLayout.VERTICAL);
        dock.setBackground(boxBg(0xe60f172a, KALOS_BLUE, 1, 10));
        dock.setPadding(dp(8), dp(5), dp(8), dp(6));

        LinearLayout foeRow = new LinearLayout(activity);
        foeRow.setGravity(Gravity.CENTER_VERTICAL);
        boolean liveKnown = !lastLiveObj.isNull("enemy_caught");
        boolean isCaught = liveKnown ? lastLiveObj.optBoolean("enemy_caught") : caughtSet.contains(eSp);
        if (isCaught) foeRow.addView(badge("C", 0xff16a34a));
        else if (seenSet.contains(eSp)) foeRow.addView(badge("S", 0xffd97706));
        else foeRow.addView(badge("NEW", 0xff2563eb));
        foeRow.addView(txt("vs " + eName + "  ", 11, 0xffffffff, true));
        if (eT1 >= 0 && eT1 < TYPE_SHORT.length) foeRow.addView(badge(TYPE_SHORT[eT1], TYPE_COLORS[eT1]));
        if (eT2 >= 0 && eT2 < TYPE_SHORT.length && eT2 != eT1) foeRow.addView(badge(TYPE_SHORT[eT2], TYPE_COLORS[eT2]));
        if (eT3 >= 0 && eT3 < TYPE_SHORT.length && eT3 != eT1 && eT3 != eT2) foeRow.addView(badge(TYPE_SHORT[eT3], TYPE_COLORS[eT3]));
        if (lastLiveObj.optBoolean("hard_level_cap")) {
            View sp = new View(activity);
            foeRow.addView(sp, new LinearLayout.LayoutParams(dp(8), 1, 1f));
            foeRow.addView(badge("CAP Lv." + lastLiveObj.optInt("level_cap", 12), 0xffd97706));
        }
        dock.addView(foeRow);

        LinearLayout movesRow = new LinearLayout(activity);
        movesRow.setPadding(0, dp(4), 0, 0);
        for (int i = 0; i < moves.length(); i++) {
            JSONObject mvState = moves.optJSONObject(i);
            if (mvState == null) continue;
            int mvId = mvState.optInt("id");
            JSONObject mvMeta = moveById.get(mvId);
            String mvName = mvMeta != null ? mvMeta.optString("name", "#" + mvId) : "#" + mvId;
            int mvType = mvMeta != null ? mvMeta.optInt("t", 0) : 0;
            int mvCat = mvMeta != null ? mvMeta.optInt("cat", 1) : 1;

            LinearLayout chip = new LinearLayout(activity);
            chip.setOrientation(LinearLayout.VERTICAL);
            chip.setBackground(boxBg(0xff1e293b, 0xff334155, 1, 6));
            chip.setPadding(dp(6), dp(3), dp(6), dp(3));

            TextView nm = txt(mvName, 10, 0xfff8fafc, true);
            nm.setSingleLine(true);
            nm.setEllipsize(TextUtils.TruncateAt.END);
            chip.addView(nm);

            LinearLayout meta = new LinearLayout(activity);
            meta.setGravity(Gravity.CENTER_VERTICAL);
            if (mvType >= 0 && mvType < TYPE_SHORT.length) {
                meta.addView(badge(TYPE_SHORT[mvType], TYPE_COLORS[mvType]));
            }
            if (mvCat == 0) {
                meta.addView(badge("STAT", 0xff475569));
            } else {
                float mult = PokeZCompanion.nativeMoveEffectivenessEx(mvType, mvId, pAbl, eT1, eT2, eT3, eAbl, false);
                meta.addView(effectBadge(mult));
            }
            meta.addView(txt(String.format(Locale.ROOT, " %d/%d", mvState.optInt("pp"), mvState.optInt("pp_max")),
                    9, 0xffcbd5e1, false));
            chip.addView(meta);

            LinearLayout.LayoutParams clp = new LinearLayout.LayoutParams(dp(80), -2);
            if (i > 0) clp.setMarginStart(dp(4));
            movesRow.addView(chip, clp);
        }
        dock.addView(movesRow);

        JSONArray balls = lastLiveObj.optJSONArray("pokeballs");
        if (balls != null && balls.length() > 0) {
            int selIdx = 0;
            for (int i = 0; i < balls.length(); i++) {
                JSONObject b = balls.optJSONObject(i);
                if (b != null && b.optInt("id") == selectedBallId) {
                    selIdx = i;
                    break;
                }
            }
            JSONObject curBall = balls.optJSONObject(selIdx);
            final int chosenId = curBall != null ? curBall.optInt("id") : 4;
            final int chosenQty = curBall != null ? curBall.optInt("qty") : 0;
            selectedBallId = chosenId;
            String ballName = itemNames.get(chosenId);
            if (ballName == null || ballName.isEmpty()) ballName = "Ball #" + chosenId;

            LinearLayout carousel = new LinearLayout(activity);
            carousel.setGravity(Gravity.CENTER_VERTICAL);
            carousel.setPadding(0, dp(4), 0, 0);

            TextView prevBtn = txt("◀", 11, 0xffe2e8f0, true);
            prevBtn.setGravity(Gravity.CENTER);
            prevBtn.setBackground(boxBg(KALOS_NAVY, 0xff334155, 1, 6));
            prevBtn.setPadding(dp(8), dp(3), dp(8), dp(3));
            final int curIdxFinal = selIdx;
            prevBtn.setOnClickListener(v -> cycleSelectedBall(balls, curIdxFinal, -1));
            carousel.addView(prevBtn, new LinearLayout.LayoutParams(dp(30), -2));

            LinearLayout ballPill = new LinearLayout(activity);
            ballPill.setGravity(Gravity.CENTER_VERTICAL);
            ballPill.setBackground(boxBg(0xff1e293b, 0xff334155, 1, 6));
            ballPill.setPadding(dp(8), dp(3), dp(8), dp(3));

            View dot = new View(activity);
            dot.setBackground(boxBg(ballDotColor(chosenId), 0xffffffff, 1, 5));
            LinearLayout.LayoutParams dlp = new LinearLayout.LayoutParams(dp(10), dp(10));
            dlp.setMarginEnd(dp(6));
            ballPill.addView(dot, dlp);

            TextView bNameTv = txt(ballName + " ×" + chosenQty, 10, 0xfff8fafc, true);
            bNameTv.setSingleLine(true);
            bNameTv.setEllipsize(TextUtils.TruncateAt.END);
            ballPill.addView(bNameTv);

            LinearLayout.LayoutParams bplp = new LinearLayout.LayoutParams(0, -2, 1f);
            bplp.setMarginStart(dp(4));
            bplp.setMarginEnd(dp(4));
            carousel.addView(ballPill, bplp);

            TextView nextBtn = txt("▶", 11, 0xffe2e8f0, true);
            nextBtn.setGravity(Gravity.CENTER);
            nextBtn.setBackground(boxBg(KALOS_NAVY, 0xff334155, 1, 6));
            nextBtn.setPadding(dp(8), dp(3), dp(8), dp(3));
            nextBtn.setOnClickListener(v -> cycleSelectedBall(balls, curIdxFinal, 1));
            carousel.addView(nextBtn, new LinearLayout.LayoutParams(dp(30), -2));

            TextView throwBtn = txt("THROW", 10, 0xffffffff, true);
            throwBtn.setGravity(Gravity.CENTER);
            throwBtn.setBackground(boxBg(0xffdc2626, 0xfffca5a5, 1, 6));
            throwBtn.setPadding(dp(10), dp(3), dp(10), dp(3));
            throwBtn.setOnClickListener(v -> {
                PokeZSfx.playDecide();
                PokeZCompanion.nativeQuickThrowBall(chosenId);
            });
            LinearLayout.LayoutParams tlp = new LinearLayout.LayoutParams(-2, -2);
            tlp.setMarginStart(dp(5));
            carousel.addView(throwBtn, tlp);

            dock.addView(carousel);
        }

        battleRoot.addView(dock);
        battleRoot.setVisibility(View.VISIBLE);
        syncTouchable(battleRoot, true);
    }

    private void renderXMenu() {
        xMenuRoot.removeAllViews();
        boolean inBattle = uiInBattle || (lastLiveObj != null && lastLiveObj.optBoolean("in_battle"));
        if (!cfg.oneScreenMode || !cfg.nativeGen6Ui || !uiXMenuOpen || inBattle || uiRawBottomVisible || uiInTownMap || uiSceneCode == 12 || !dexReady) {
            xMenuRoot.setVisibility(View.GONE);
            syncTouchable(xMenuRoot, false);
            return;
        }
        boolean wasHidden = xMenuRoot.getVisibility() != View.VISIBLE;
        if (wasHidden) PokeZSfx.playOpen();

        // Sheet 1 #02 & Sheet 4: Full-height docked right Classic Side Menu over 40% dimmed overworld scrim
        int screenW = activity.getResources().getDisplayMetrics().widthPixels;
        int drawerW = Math.max(dp(236), Math.min(dp(304), Math.round(screenW * 0.34f)));

        LinearLayout container = new LinearLayout(activity);
        container.setOrientation(LinearLayout.HORIZONTAL);

        View scrim = new View(activity);
        scrim.setBackgroundColor(0x66060d1a);
        scrim.setOnClickListener(v -> {
            PokeZSfx.playClose();
            PokeZCompanion.nativeUiAction(46);
        });
        container.addView(scrim, new LinearLayout.LayoutParams(0, -1, 1f));

        LinearLayout drawer = new LinearLayout(activity);
        drawer.setOrientation(LinearLayout.VERTICAL);
        drawer.setBackground(PokeZTheme.kalosSideDrawerBg(activity));
        drawer.setPadding(dp(14), dp(14), dp(14), dp(14));

        ScrollView scrollWrap = new ScrollView(activity);
        scrollWrap.setVerticalScrollBarEnabled(false);
        scrollWrap.setFillViewport(true);

        LinearLayout stack = new LinearLayout(activity);
        stack.setOrientation(LinearLayout.VERTICAL);

        // 9 offline-first Classic Side Menu items
        String[] labels = {
            "Pokédex", "Pokémon", "Bag", "Trainer Card",
            "Save", "PSS", "Pokémon-Amie", "Super Training", "Options"
        };
        int[] iconIds = {
            PokeZTheme.ICON_POKEDEX, PokeZTheme.ICON_POKEBALL, PokeZTheme.ICON_BAG, PokeZTheme.ICON_TRAINER_CARD,
            PokeZTheme.ICON_SAVE, PokeZTheme.ICON_PSS, PokeZTheme.ICON_AMIE, PokeZTheme.ICON_SUPER_TRAINING, PokeZTheme.ICON_SETTINGS
        };
        Runnable[] actions = {
            () -> { if (hostActions != null) hostActions.openMenuHub(1, true); },
            () -> { if (hostActions != null) hostActions.openMenuHub(0, true); },
            () -> { if (hostActions != null) hostActions.openMenuHub(2, true); },
            () -> { if (hostActions != null) hostActions.openMenuHub(4, true); },
            () -> { if (hostActions != null) hostActions.openMenuHub(4, true); },
            () -> PokeZCompanion.nativeUiAction(48),
            () -> PokeZCompanion.nativeUiAction(49),
            () -> PokeZCompanion.nativeUiAction(50),
            () -> {
                PokeZCompanion.nativeUiAction(46);
                if (hostActions != null) hostActions.openCompanion(PokeZCompanion.TAB_GAMEPLAY);
            }
        };

        for (int i = 0; i < labels.length; i++) {
            final Runnable act = actions[i];
            LinearLayout rowBtn = new LinearLayout(activity);
            rowBtn.setOrientation(LinearLayout.HORIZONTAL);
            rowBtn.setGravity(Gravity.CENTER_VERTICAL);
            rowBtn.setBackground(PokeZTheme.kalosSideMenuBtn(activity));
            rowBtn.setPadding(dp(14), dp(6), dp(14), dp(6));
            rowBtn.setMinimumHeight(dp(44));
            rowBtn.setOnClickListener(v -> {
                PokeZSfx.playDecide();
                act.run();
            });

            View ic = PokeZTheme.iconView(activity, iconIds[i], 24, 0xffffffff);
            LinearLayout.LayoutParams ilp = (LinearLayout.LayoutParams) ic.getLayoutParams();
            ilp.setMarginEnd(dp(12));
            rowBtn.addView(ic, ilp);

            TextView lbl = txt(labels[i], 15.5f, 0xffffffff, true);
            lbl.setShadowLayer(2f, 0f, dp(1), 0x88000000);
            rowBtn.addView(lbl, new LinearLayout.LayoutParams(0, -2, 1f));

            LinearLayout.LayoutParams rlp = xMenuHmOpen
                    ? new LinearLayout.LayoutParams(-1, dp(44))
                    : new LinearLayout.LayoutParams(-1, 0, 1f);
            if (i > 0) rlp.topMargin = dp(xMenuHmOpen ? 5 : 6);
            stack.addView(rowBtn, rlp);
        }

        // Compact Kalos Z Utility Row: PC Box | Wardrobe | HM
        LinearLayout utilRow = new LinearLayout(activity);
        utilRow.setOrientation(LinearLayout.HORIZONTAL);
        utilRow.setPadding(0, dp(10), 0, 0);
        TextView pcBtn = actionPill("PC Box", KALOS_NAVY, 0xff3b82f6, () -> {
            if (hostActions != null) hostActions.openMenuHub(3, true);
        });
        pcBtn.setBackground(PokeZTheme.glossButton(activity, 0xff1e3a8a, 0xff162954, 0xff60a5fa, 8));
        pcBtn.setPadding(dp(6), dp(10), dp(6), dp(10));
        pcBtn.setSingleLine(true);
        TextView wardBtn = actionPill("Wardrobe", KALOS_NAVY, 0xff3b82f6, () -> {
            PokeZCompanion.nativeUiAction(46);
            if (hostActions != null) hostActions.openWardrobe();
        });
        wardBtn.setBackground(PokeZTheme.glossButton(activity, 0xff1e3a8a, 0xff162954, 0xff60a5fa, 8));
        wardBtn.setPadding(dp(6), dp(10), dp(6), dp(10));
        wardBtn.setSingleLine(true);
        TextView hmBtn = actionPill(xMenuHmOpen ? "HM ▲" : "HM ▾",
                xMenuHmOpen ? KALOS_BLUE : 0xff1e293b, 0xff38bdf8, () -> {
                    xMenuHmOpen = !xMenuHmOpen;
                    renderXMenu();
                });
        hmBtn.setBackground(PokeZTheme.glossButton(activity,
                xMenuHmOpen ? 0xff2563eb : 0xff1e3a8a, 0xff162954, 0xff38bdf8, 8));
        hmBtn.setPadding(dp(6), dp(10), dp(6), dp(10));
        hmBtn.setSingleLine(true);
        utilRow.addView(pcBtn, new LinearLayout.LayoutParams(0, -2, 1.0f));
        LinearLayout.LayoutParams wlp = new LinearLayout.LayoutParams(0, -2, 1.35f);
        wlp.setMarginStart(dp(5));
        utilRow.addView(wardBtn, wlp);
        LinearLayout.LayoutParams hlp = new LinearLayout.LayoutParams(0, -2, 0.85f);
        hlp.setMarginStart(dp(5));
        utilRow.addView(hmBtn, hlp);
        stack.addView(utilRow);

        if (xMenuHmOpen) {
            LinearLayout hmDrawer = new LinearLayout(activity);
            hmDrawer.setOrientation(LinearLayout.VERTICAL);
            hmDrawer.setBackground(boxBg(0xff0f172a, 0xff334155, 1, 8));
            hmDrawer.setPadding(dp(5), dp(5), dp(5), dp(5));
            LinearLayout.LayoutParams hdlp = new LinearLayout.LayoutParams(-1, -2);
            hdlp.topMargin = dp(6);

            String[] hmNames = {"Fly", "Surf", "Cut", "Strength", "Rock Smash", "Waterfall", "Dig", "Flash", "Sweet Scent"};
            int[] hmIds = {19, 57, 15, 70, 249, 127, 91, 148, 230};
            for (int r = 0; r < 3; r++) {
                LinearLayout hmRow = new LinearLayout(activity);
                hmRow.setOrientation(LinearLayout.HORIZONTAL);
                if (r > 0) hmRow.setPadding(0, dp(3), 0, 0);
                for (int c = 0; c < 3; c++) {
                    final int idx = r * 3 + c;
                    TextView b = actionPill(hmNames[idx], 0xff1e3a8a, 0xff60a5fa, () -> {
                        xMenuHmOpen = false;
                        PokeZCompanion.nativeUseFieldMove(hmIds[idx]);
                    });
                    PokeZTheme.applyFont(activity, b, 10.5f, true);
                    b.setPadding(dp(3), dp(5), dp(3), dp(5));
                    LinearLayout.LayoutParams blp = new LinearLayout.LayoutParams(0, -2, 1f);
                    if (c > 0) blp.setMarginStart(dp(3));
                    hmRow.addView(b, blp);
                }
                hmDrawer.addView(hmRow);
            }
            stack.addView(hmDrawer, hdlp);
        }

        scrollWrap.addView(stack, new ScrollView.LayoutParams(-1, -1));
        drawer.addView(scrollWrap, new LinearLayout.LayoutParams(-1, 0, 1f));

        // Pinned Footer: Ⓑ Close Menu
        TextView closeBtn = actionPill("Ⓑ  Close Menu", 0xff1e293b, 0x887dd3fc,
                () -> PokeZCompanion.nativeUiAction(46));
        closeBtn.setBackground(PokeZTheme.glossButton(activity, 0xff28426b, 0xff162742, 0x887dd3fc, 10));
        PokeZTheme.applyFont(activity, closeBtn, 14f, true);
        closeBtn.setPadding(dp(12), dp(11), dp(12), dp(11));
        LinearLayout.LayoutParams clp = new LinearLayout.LayoutParams(-1, -2);
        clp.topMargin = dp(10);
        drawer.addView(closeBtn, clp);

        container.addView(drawer, new LinearLayout.LayoutParams(drawerW, -1));
        xMenuRoot.addView(container, new LinearLayout.LayoutParams(-1, -1));
        xMenuRoot.setVisibility(View.VISIBLE);
        PokeZTheme.makeClickablesInteractive(xMenuRoot);
        if (wasHidden) {
            PokeZTheme.animateDrawerSlideIn(drawer);
        }
        syncTouchable(xMenuRoot, true);
    }

    private void cycleSelectedBall(JSONArray balls, int curIdx, int step) {
        int len = balls.length();
        if (len <= 0) return;
        int nextIdx = (curIdx + step + len) % len;
        JSONObject next = balls.optJSONObject(nextIdx);
        if (next == null) return;
        selectedBallId = next.optInt("id", 4);
        cfg.lastPokeballId = selectedBallId;
        try {
            cfg.save(activity);
        } catch (Exception ignored) {
        }
        renderBattleDock();
    }

    private int ballDotColor(int itemId) {
        switch (itemId) {
            case 1: return 0xff9333ea; // Master Ball
            case 2: return 0xfffacc15; // Ultra Ball
            case 3: return 0xff2563eb; // Great Ball
            case 4: return 0xffdc2626; // Poke Ball
            case 13: return 0xff166534; // Dusk Ball
            case 15: return 0xff38bdf8; // Quick Ball
            case 10: return 0xff94a3b8; // Timer Ball
            case 12: return 0xfff8fafc; // Premier Ball
            case 11: return 0xffd97706; // Luxury Ball
            default: return 0xff60a5fa;
        }
    }

    private void renderRepelBanner() {
        repelRoot.removeAllViews();
        boolean inBattle = lastLiveObj != null && lastLiveObj.optBoolean("in_battle");
        if (cfg.repelMode != 1 || inBattle || uiInTownMap || uiSceneCode == 12 || lastLiveObj == null || !lastLiveObj.optBoolean("repel_prompt")) {
            repelRoot.setVisibility(View.GONE);
            syncTouchable(repelRoot, false);
            return;
        }
        JSONArray counts = lastLiveObj.optJSONArray("repel_counts");
        if (counts == null || counts.length() < 3) {
            repelRoot.setVisibility(View.GONE);
            syncTouchable(repelRoot, false);
            return;
        }
        int cRepel = counts.optInt(0);
        int cSuper = counts.optInt(1);
        int cMax = counts.optInt(2);
        if (cRepel + cSuper + cMax <= 0) {
            repelRoot.setVisibility(View.GONE);
            syncTouchable(repelRoot, false);
            return;
        }

        LinearLayout pill = new LinearLayout(activity);
        pill.setOrientation(LinearLayout.HORIZONTAL);
        pill.setGravity(Gravity.CENTER_VERTICAL);
        pill.setBackground(boxBg(0xee0f172a, KALOS_BLUE, 2, 12));
        pill.setPadding(dp(10), dp(6), dp(8), dp(6));

        int steps = lastLiveObj.optInt("repel_steps", 0);
        int lastItem = lastLiveObj.optInt("repel_item", 0);
        pill.addView(txt(steps > 0 ? ("Repel (" + steps + "): ") : "Repel wore off: ", 11, 0xfff8fafc, true));

        int[] ids = {79, 76, 77};
        int[] qtys = {cRepel, cSuper, cMax};
        String[] labels = {"Repel", "Super", "Max"};
        for (int i = 0; i < 3; i++) {
            if (qtys[i] <= 0) continue;
            final int id = ids[i];
            boolean preferred = (id == lastItem);
            TextView btn = txt(labels[i] + " ×" + qtys[i], 10, 0xffffffff, true);
            btn.setPadding(dp(8), dp(4), dp(8), dp(4));
            btn.setBackground(boxBg(preferred ? KALOS_BLUE : KALOS_NAVY, 0xff60a5fa, preferred ? 1 : 0, 8));
            btn.setOnClickListener(v -> {
                PokeZCompanion.nativeApplyRepel(id);
                repelRoot.setVisibility(View.GONE);
                syncTouchable(repelRoot, false);
            });
            LinearLayout.LayoutParams blp = new LinearLayout.LayoutParams(-2, -2);
            blp.setMarginStart(dp(5));
            pill.addView(btn, blp);
        }

        TextView close = txt("✕", 11, 0xffcbd5e1, true);
        close.setPadding(dp(8), dp(4), dp(6), dp(4));
        close.setOnClickListener(v -> {
            PokeZCompanion.nativeDismissRepelPrompt();
            repelRoot.setVisibility(View.GONE);
            syncTouchable(repelRoot, false);
        });
        LinearLayout.LayoutParams clp = new LinearLayout.LayoutParams(-2, -2);
        clp.setMarginStart(dp(4));
        pill.addView(close, clp);

        repelRoot.addView(pill);
        repelRoot.setVisibility(View.VISIBLE);
        PokeZTheme.makeClickablesInteractive(repelRoot);
        syncTouchable(repelRoot, true);
    }

    private TextView effectBadge(float mult) {
        if (mult == 0f) return badge("0×", 0xff475569);
        if (mult >= 3.9f) return badge("4×", 0xffdc2626);
        if (mult > 1.05f) return badge("2×", 0xff16a34a);
        if (mult <= 0.26f) return badge("¼×", 0xffc2410c);
        if (mult < 0.95f) return badge("½×", 0xffea580c);
        return badge("1×", 0xff334155);
    }

    private void syncWindowBounds(View v, int x, int y, int w, int h, boolean touchable) {
        if (!(v.getLayoutParams() instanceof WindowManager.LayoutParams) || !v.isAttachedToWindow()) {
            return;
        }
        WindowManager.LayoutParams lp = (WindowManager.LayoutParams) v.getLayoutParams();
        int nextFlags = touchable
                ? ((lp.flags & ~WindowManager.LayoutParams.FLAG_NOT_TOUCHABLE)
                        | WindowManager.LayoutParams.FLAG_NOT_TOUCH_MODAL)
                : ((lp.flags | WindowManager.LayoutParams.FLAG_NOT_TOUCHABLE)
                        & ~WindowManager.LayoutParams.FLAG_NOT_TOUCH_MODAL);
        int wantGravity = Gravity.TOP | Gravity.START;
        if (lp.gravity != wantGravity || lp.x != x || lp.y != y || lp.width != w || lp.height != h || lp.flags != nextFlags) {
            lp.gravity = wantGravity;
            lp.x = x;
            lp.y = y;
            lp.width = w;
            lp.height = h;
            lp.flags = nextFlags;
            try {
                activity.getWindowManager().updateViewLayout(v, lp);
            } catch (RuntimeException ignored) {
            }
        }
    }

    private void pollTownMapAndSync(boolean forceRender) {
        if (uiSceneCode < 5 || !cfg.oneScreenMode || !cfg.nativeGen6Ui) {
            if (forceRender) {
                renderTownMapOverlay();
            }
            return;
        }
        boolean rectChanged = false;
        boolean touchChanged = false;
        if (uiSceneCode == 5 || uiSceneCode == 7 || uiSceneCode == 8
                || uiSceneCode == 9 || uiSceneCode == 10 || uiSceneCode == 11
                || uiSceneCode == 20 || (uiSceneCode >= 22 && uiSceneCode <= 27)) {
            int[] st = PokeZCompanion.nativeTownMapState();
            if (st == null || st.length < 9) {
                if (forceRender) renderTownMapOverlay();
                return;
            }
            for (int i = 0; i < 6; i++) {
                if (lastTownMapRect[i] != st[i]) {
                    lastTownMapRect[i] = st[i];
                    rectChanged = true;
                }
            }
            if ((uiSceneCode == 10 || uiSceneCode == 11 || uiSceneCode == 20
                    || uiSceneCode == 22 || (uiSceneCode >= 24 && uiSceneCode <= 27))
                    && st.length >= 13) {
                for (int i = 0; i < 4; i++) {
                    if (lastTopRect[i] != st[9 + i]) {
                        lastTopRect[i] = st[9 + i];
                        rectChanged = true;
                    }
                }
            }
            if (uiSceneCode == 5) {
                int touchX = st[6];
                int touchY = st[7];
                int touchSeq = st[8];
                if (lastTownTouchSeq < 0) {
                    lastTownTouchSeq = touchSeq;
                } else if (touchSeq != lastTownTouchSeq) {
                    touchChanged = true;
                    lastTownTouchSeq = touchSeq;
                    if (touchSeq > 0 && touchX >= 0 && touchY >= 0) {
                        selectedTownNode = KalosTownMapData.nearestNode(touchX, touchY);
                    }
                }
                if (selectedTownNode == null) {
                    int zoneId = lastLiveObj != null ? lastLiveObj.optInt("zone_id", -1) : -1;
                    String zoneName = zoneId >= 0 ? zoneNames.get(zoneId) : null;
                    selectedTownNode = KalosTownMapData.findByZoneName(zoneName);
                }
            }
        }
        if (forceRender || rectChanged || touchChanged) {
            renderTownMapOverlay();
            PokeZTheme.makeClickablesInteractive(townMapTopRoot);
            PokeZTheme.makeClickablesInteractive(townMapRightRoot);
            PokeZTheme.makeClickablesInteractive(townMapBottomRoot);
        }
    }

    /** Returns {caughtCount, totalCount} for Nearby Radar on the selected node. */
    private int[] findRadarStats(KalosTownMapData.KalosNode node) {
        return KalosTownMapData.computeNearbyRadarStats(node, zoneById, zoneNames, speciesById, caughtSet);
    }

    private void renderTownMapOverlay() {
        townMapTopRoot.removeAllViews();
        townMapRightRoot.removeAllViews();
        townMapBottomRoot.removeAllViews();

        if (!cfg.oneScreenMode || !cfg.nativeGen6Ui || uiSceneCode < 5 || uiSceneCode == 12) {
            hideAllSheet3Panels();
            return;
        }
        android.util.DisplayMetrics dm = new android.util.DisplayMetrics();
        activity.getWindowManager().getDefaultDisplay().getRealMetrics(dm);
        int screenW = lastTownMapRect[4] > 0 ? lastTownMapRect[4] : dm.widthPixels;
        int screenH = lastTownMapRect[5] > 0 ? lastTownMapRect[5] : dm.heightPixels;

        if (uiSceneCode == 6) {
            renderSuperTrainingArenaOverlay(dm.widthPixels, dm.heightPixels);
            return;
        }
        if (uiSceneCode == 16) {
            renderAmieMinigameOverlay(dm.widthPixels, dm.heightPixels);
            return;
        }
        if (uiSceneCode == 17 || uiSceneCode == 18 || uiSceneCode == 19) {
            if (uiSceneCode == 18 && !uiRawBottomVisible
                    && (uiBattlePromptState == 6 || uiBattlePromptState == 7 || uiWazaForgetLive)) {
                hideAllSheet3Panels();
                return;
            }
            renderArchetypeACinematicOverlay(uiSceneCode == 17 || uiSceneCode == 19, dm.widthPixels, dm.heightPixels);
            return;
        }
        if (uiSceneCode == 21) {
            renderHoloCasterPlaybackOverlay(dm.widthPixels, dm.heightPixels);
            return;
        }
        if (uiSceneCode == 23) {
            renderPhotoReviewOverlay(dm.widthPixels, dm.heightPixels);
            return;
        }
        int mapX = Math.max(0, lastTownMapRect[0]);
        int mapY = Math.max(0, lastTownMapRect[1]);
        int mapW = lastTownMapRect[2];
        int mapH = lastTownMapRect[3];
        if (uiSceneCode == 20) {
            renderHoloCasterArchiveOverlay(mapX, mapY, mapW, mapH, screenW, screenH);
            return;
        }
        if (uiSceneCode == 22) {
            renderPhotoViewfinderOverlay(mapX, mapY, mapW, mapH, screenW, screenH);
            return;
        }
        if (uiSceneCode == 24) {
            renderPrVideoTimelineOverlay(mapX, mapY, mapW, mapH, screenW, screenH);
            return;
        }
        if (uiSceneCode == 25) {
            renderPrVideoAssetEditorOverlay(mapX, mapY, mapW, mapH, screenW, screenH);
            return;
        }
        if (uiSceneCode == 26 || uiSceneCode == 27) {
            renderSalonOverlay(uiSceneCode == 27, mapX, mapY, mapW, mapH, screenW, screenH);
            return;
        }
        if (uiSceneCode == 10 || uiSceneCode == 11) {
            renderDualBottomPrimaryOverlay(uiSceneCode == 11, mapX, mapY, mapW, mapH, screenW, screenH);
            return;
        }
        if (uiSceneCode == 8) {
            renderAmieOverlay(mapX, mapY, mapW, mapH, screenW, screenH);
            return;
        }
        if (mapW <= 0 || mapH <= 0) {
            hideAllSheet3Panels();
            return;
        }

        if (uiSceneCode == 7) {
            renderSuperTrainingHubOverlay(mapX, mapY, mapW, mapH, screenW, screenH);
            return;
        }
        if (uiSceneCode == 9) {
            renderPssOfflineOverlay(mapX, mapY, mapW, mapH, screenW, screenH);
            return;
        }

        if (selectedTownNode == null) {
            int zoneId = lastLiveObj != null ? lastLiveObj.optInt("zone_id", -1) : -1;
            selectedTownNode = KalosTownMapData.findByZoneName(zoneId >= 0 ? zoneNames.get(zoneId) : null);
        }

        int topH = Math.max(dp(36), mapY);
        int rightX = mapX + mapW;
        int rightW = Math.max(1, screenW - rightX);
        int rightH = Math.max(1, screenH - topH);
        int bottomY = mapY + mapH;
        int bottomW = Math.max(1, rightX);
        int bottomH = Math.max(1, screenH - bottomY);

        // 1) Top Header Bar (<- Back | KALOS TOWN MAP [FLY MODE] | B: Back)
        LinearLayout topBar = new LinearLayout(activity);
        topBar.setOrientation(LinearLayout.HORIZONTAL);
        topBar.setGravity(Gravity.CENTER_VERTICAL);
        topBar.setPadding(dp(12), dp(4), dp(12), dp(4));
        topBar.setBackground(PokeZTheme.glassPanel(activity, 0xf20b1528, 0xf2070f1d, 0x5538bdf8, 1, 0));

        TextView backLeft = txt("← Back", 11, 0xffe2e8f0, true);
        backLeft.setPadding(dp(12), dp(6), dp(12), dp(6));
        backLeft.setBackground(boxBg(0xff162642, 0x883b598a, 1, 9));
        backLeft.setOnClickListener(v -> PokeZCompanion.nativeUiAction(31));
        topBar.addView(backLeft);

        LinearLayout titleWrap = new LinearLayout(activity);
        titleWrap.setOrientation(LinearLayout.HORIZONTAL);
        titleWrap.setGravity(Gravity.CENTER);
        titleWrap.addView(txt("KALOS TOWN MAP", 15, 0xfff8fafc, true));
        if (uiTownMapFlyMode) {
            TextView flyTag = txt("FLY MODE", 10, 0xffe0f2fe, true);
            flyTag.setPadding(dp(8), dp(3), dp(8), dp(3));
            flyTag.setBackground(boxBg(0xff1d4ed8, 0xff60a5fa, 1, 6));
            LinearLayout.LayoutParams ftLp = new LinearLayout.LayoutParams(-2, -2);
            ftLp.setMarginStart(dp(10));
            titleWrap.addView(flyTag, ftLp);
        }
        topBar.addView(titleWrap, new LinearLayout.LayoutParams(0, -2, 1f));

        TextView backRight = txt("B: Back", 11, 0xffe2e8f0, true);
        backRight.setPadding(dp(12), dp(6), dp(12), dp(6));
        backRight.setBackground(boxBg(0xff162642, 0x883b598a, 1, 9));
        backRight.setOnClickListener(v -> PokeZCompanion.nativeUiAction(31));
        topBar.addView(backRight);
        townMapTopRoot.addView(topBar, new LinearLayout.LayoutParams(-1, -1));

        // 2) Non-blocking Cyan Border + Category Highlight Ring Overlay over exact 4:3 native map
        townMapRingView.setState(townMapFilter, selectedTownNode);

        // 3) Fixed Right Location Panel (Location Title, Summary, Landmarks, Nearby Radar, Quick-Jump Picker, FLY HERE)
        LinearLayout rightCol = new LinearLayout(activity);
        rightCol.setOrientation(LinearLayout.VERTICAL);
        rightCol.setPadding(dp(12), dp(10), dp(12), dp(10));
        rightCol.setBackground(PokeZTheme.glassPanel(activity, 0xf40d192d, 0xf4081120, 0x6638bdf8, 1, 0));

        TextView nameTv = txt(selectedTownNode.name, 17, 0xfff8fafc, true);
        nameTv.setSingleLine(true);
        nameTv.setEllipsize(TextUtils.TruncateAt.END);
        rightCol.addView(nameTv);

        TextView regionBadge = txt(selectedTownNode.region, 10, 0xffbae6fd, true);
        regionBadge.setPadding(dp(9), dp(3), dp(9), dp(3));
        regionBadge.setBackground(boxBg(0xff172a4a, 0xff3b598a, 1, 10));
        LinearLayout.LayoutParams rbLp = new LinearLayout.LayoutParams(-2, -2);
        rbLp.topMargin = dp(4);
        rbLp.bottomMargin = dp(8);
        rightCol.addView(regionBadge, rbLp);

        LinearLayout summaryCard = new LinearLayout(activity);
        summaryCard.setOrientation(LinearLayout.VERTICAL);
        summaryCard.setPadding(dp(10), dp(8), dp(10), dp(8));
        summaryCard.setBackground(PokeZTheme.glassPanel(activity, PokeZTheme.BG_CARD_TOP, PokeZTheme.BG_CARD_BOT, PokeZTheme.STROKE_SUBTLE, 1, 10));
        summaryCard.addView(txt(selectedTownNode.summary, 11, 0xffcbd5e1, false));
        LinearLayout.LayoutParams scLp = new LinearLayout.LayoutParams(-1, -2);
        scLp.bottomMargin = dp(7);
        rightCol.addView(summaryCard, scLp);

        LinearLayout lmCard = new LinearLayout(activity);
        lmCard.setOrientation(LinearLayout.VERTICAL);
        lmCard.setPadding(dp(10), dp(7), dp(10), dp(7));
        lmCard.setBackground(PokeZTheme.glassPanel(activity, PokeZTheme.BG_CARD_TOP, PokeZTheme.BG_CARD_BOT, PokeZTheme.STROKE_SUBTLE, 1, 10));
        lmCard.addView(txt("LANDMARKS", 10, 0xff93c5fd, true));
        for (String lm : selectedTownNode.landmarks) {
            TextView lmRow = txt("•  " + lm, 11, 0xffe2e8f0, false);
            lmRow.setPadding(0, dp(3), 0, 0);
            lmCard.addView(lmRow);
        }
        LinearLayout.LayoutParams lmLp = new LinearLayout.LayoutParams(-1, -2);
        lmLp.bottomMargin = dp(7);
        rightCol.addView(lmCard, lmLp);

        LinearLayout radarCard = new LinearLayout(activity);
        radarCard.setOrientation(LinearLayout.VERTICAL);
        radarCard.setPadding(dp(10), dp(7), dp(10), dp(7));
        radarCard.setBackground(PokeZTheme.glassPanel(activity, PokeZTheme.BG_CARD_TOP, PokeZTheme.BG_CARD_BOT, PokeZTheme.STROKE_SUBTLE, 1, 10));
        radarCard.addView(txt("NEARBY RADAR", 10, 0xff93c5fd, true));
        int[] rStats = findRadarStats(selectedTownNode);
        String radarLine = rStats[1] > 0
                ? (selectedTownNode.radarZone + " • Caught: " + rStats[0] + "/" + rStats[1])
                : (selectedTownNode.radarZone + " • Scenic Overlook");
        TextView radarTv = txt(radarLine, 11, 0xfff8fafc, true);
        radarTv.setPadding(0, dp(3), 0, dp(4));
        radarCard.addView(radarTv);
        if (rStats[1] > 0) {
            radarCard.addView(PokeZTheme.statBarView(activity, rStats[0], rStats[1], 0xff4ade80, 0xff16a34a, 6));
        }
        LinearLayout.LayoutParams rcLp = new LinearLayout.LayoutParams(-1, -2);
        rcLp.bottomMargin = dp(7);
        rightCol.addView(radarCard, rcLp);

        // Filtered Quick-Jump Destination List (tap-to-jump onto 3DS bottom map!)
        LinearLayout jumpHeader = new LinearLayout(activity);
        jumpHeader.setOrientation(LinearLayout.HORIZONTAL);
        jumpHeader.setGravity(Gravity.CENTER_VERTICAL);
        List<KalosTownMapData.KalosNode> filtered = KalosTownMapData.nodesForFilter(townMapFilter);
        jumpHeader.addView(txt("DESTINATIONS (" + filtered.size() + ")", 10, 0xff93c5fd, true));
        LinearLayout.LayoutParams jhLp = new LinearLayout.LayoutParams(-1, -2);
        jhLp.bottomMargin = dp(4);
        rightCol.addView(jumpHeader, jhLp);

        ScrollView pickerScroll = new ScrollView(activity);
        pickerScroll.setVerticalScrollBarEnabled(false);
        LinearLayout pickerCol = new LinearLayout(activity);
        pickerCol.setOrientation(LinearLayout.VERTICAL);
        for (KalosTownMapData.KalosNode n : filtered) {
            boolean isSel = (n == selectedTownNode) || n.name.equals(selectedTownNode.name);
            LinearLayout row = new LinearLayout(activity);
            row.setOrientation(LinearLayout.HORIZONTAL);
            row.setGravity(Gravity.CENTER_VERTICAL);
            row.setPadding(dp(9), dp(6), dp(9), dp(6));
            row.setBackground(isSel
                    ? boxBg(0xff1e3a8a, 0xff38bdf8, 1, 8)
                    : boxBg(0x9912223d, 0x443b598a, 1, 8));
            int dotCol = n.category == KalosTownMapData.CAT_TOWN ? 0xff38bdf8
                    : (n.category == KalosTownMapData.CAT_PLAZA ? 0xfffacc15 : 0xff4ade80);
            View dot = new View(activity);
            dot.setBackground(boxBg(dotCol, 0, 0, 4));
            LinearLayout.LayoutParams dLp = new LinearLayout.LayoutParams(dp(7), dp(7));
            dLp.setMarginEnd(dp(7));
            row.addView(dot, dLp);
            TextView rName = txt(n.name, 11, isSel ? 0xffffffff : 0xffe2e8f0, isSel);
            rName.setSingleLine(true);
            rName.setEllipsize(TextUtils.TruncateAt.END);
            row.addView(rName, new LinearLayout.LayoutParams(0, -2, 1f));
            TextView rReg = txt(n.region.replace(" Kalos", ""), 9, 0xff94a3b8, false);
            row.addView(rReg);
            row.setOnClickListener(v -> {
                selectedTownNode = n;
                PokeZCompanion.nativeBottomTouchTap(n.mapX, n.mapY);
                renderTownMapOverlay();
            });
            LinearLayout.LayoutParams rLp = new LinearLayout.LayoutParams(-1, -2);
            rLp.bottomMargin = dp(4);
            pickerCol.addView(row, rLp);
        }
        pickerScroll.addView(pickerCol);
        rightCol.addView(pickerScroll, new LinearLayout.LayoutParams(-1, 0, 1f));

        TextView flyBtn = txt(uiTownMapFlyMode ? "✈  FLY HERE" : "SELECT DESTINATION", 13, 0xffffffff, true);
        flyBtn.setGravity(Gravity.CENTER);
        flyBtn.setPadding(dp(12), dp(11), dp(12), dp(11));
        flyBtn.setBackground(PokeZTheme.glossButton(activity, 0xff3b82f6, 0xff1d4ed8, 0xff93c5fd, 12));
        flyBtn.setOnClickListener(v -> PokeZCompanion.nativeUiAction(30));
        LinearLayout.LayoutParams fbLp = new LinearLayout.LayoutParams(-1, -2);
        fbLp.topMargin = dp(7);
        rightCol.addView(flyBtn, fbLp);
        townMapRightRoot.addView(rightCol, new LinearLayout.LayoutParams(-1, -1));

        // 4) Bottom Utility Bar beneath 4:3 Map (QUICK-FLY FILTERS + KALOS DEX PROGRESS)
        LinearLayout bottomRow = new LinearLayout(activity);
        bottomRow.setClickable(true);
        bottomRow.setOrientation(LinearLayout.HORIZONTAL);
        bottomRow.setPadding(dp(10), dp(7), dp(10), dp(7));
        bottomRow.setBackground(PokeZTheme.glassPanel(activity, 0xf20b1528, 0xf2070f1d, 0x5538bdf8, 1, 0));

        LinearLayout filterCard = new LinearLayout(activity);
        filterCard.setOrientation(LinearLayout.VERTICAL);
        filterCard.setPadding(dp(10), dp(7), dp(10), dp(7));
        filterCard.setBackground(PokeZTheme.glassPanel(activity, PokeZTheme.BG_CARD_TOP, PokeZTheme.BG_CARD_BOT, PokeZTheme.STROKE_SUBTLE, 1, 12));
        filterCard.addView(txt("QUICK-FLY FILTERS", 10, 0xff93c5fd, true));

        String[] fLabels = {"All", "Towns", "Routes", "Lumiose Plazas"};
        int[] fModes = {
            KalosTownMapData.FILTER_ALL,
            KalosTownMapData.FILTER_TOWNS,
            KalosTownMapData.FILTER_ROUTES,
            KalosTownMapData.FILTER_PLAZAS
        };
        for (int rowIdx = 0; rowIdx < 2; rowIdx++) {
            LinearLayout btnRow = new LinearLayout(activity);
            btnRow.setOrientation(LinearLayout.HORIZONTAL);
            btnRow.setGravity(Gravity.CENTER_VERTICAL);
            for (int colIdx = 0; colIdx < 2; colIdx++) {
                int idx = rowIdx * 2 + colIdx;
                int mode = fModes[idx];
                boolean active = (townMapFilter == mode);
                TextView fb = txt(fLabels[idx], 11, active ? 0xffffffff : 0xffcbd5e1, active);
                fb.setGravity(Gravity.CENTER);
                fb.setSingleLine(true);
                fb.setPadding(dp(6), dp(4), dp(6), dp(4));
                fb.setBackground(active
                        ? boxBg(0xff1e3a8a, 0xff38bdf8, 2, 16)
                        : boxBg(0xff15243e, 0xff334d7a, 1, 16));
                fb.setOnClickListener(v -> {
                    townMapFilter = mode;
                    renderTownMapOverlay();
                });
                LinearLayout.LayoutParams bLp = new LinearLayout.LayoutParams(0, -1, 1f);
                if (colIdx == 0) bLp.setMarginEnd(dp(6));
                btnRow.addView(fb, bLp);
            }
            LinearLayout.LayoutParams brLp = new LinearLayout.LayoutParams(-1, 0, 1f);
            brLp.topMargin = dp(6);
            filterCard.addView(btnRow, brLp);
        }
        LinearLayout.LayoutParams fcLp = new LinearLayout.LayoutParams(0, -1, 1.0f);
        fcLp.setMarginEnd(dp(8));
        bottomRow.addView(filterCard, fcLp);

        LinearLayout dexCard = new LinearLayout(activity);
        dexCard.setOrientation(LinearLayout.VERTICAL);
        dexCard.setPadding(dp(11), dp(7), dp(11), dp(7));
        dexCard.setBackground(PokeZTheme.glassPanel(activity, PokeZTheme.BG_CARD_TOP, PokeZTheme.BG_CARD_BOT, PokeZTheme.STROKE_SUBTLE, 1, 12));
        dexCard.addView(txt("KALOS DEX PROGRESS", 10, 0xff93c5fd, true));

        int[] dexCounts = KalosTownMapData.computeKalosDexCounts(caughtSet, speciesById, zoneById);
        String[] regNames = {"Central:", "Coastal:", "Mountain:"};
        for (int r = 0; r < 3; r++) {
            int caught = dexCounts[r * 2];
            int total = dexCounts[r * 2 + 1];
            LinearLayout regRow = new LinearLayout(activity);
            regRow.setOrientation(LinearLayout.HORIZONTAL);
            regRow.setGravity(Gravity.CENTER_VERTICAL);
            TextView rLabel = txt(regNames[r], 11, 0xffe2e8f0, false);
            rLabel.setMinWidth(dp(64));
            regRow.addView(rLabel);
            LinearLayout bar = PokeZTheme.statBarView(activity, caught, total, 0xff4ade80, 0xff16a34a, 6);
            LinearLayout.LayoutParams barLp = new LinearLayout.LayoutParams(0, -2, 1f);
            barLp.setMarginStart(dp(6));
            barLp.setMarginEnd(dp(8));
            regRow.addView(bar, barLp);
            regRow.addView(txt(caught + "/" + total, 11, 0xfff8fafc, true));
            LinearLayout.LayoutParams rrLp = new LinearLayout.LayoutParams(-1, 0, 1f);
            rrLp.topMargin = dp(4);
            dexCard.addView(regRow, rrLp);
        }
        bottomRow.addView(dexCard, new LinearLayout.LayoutParams(0, -1, 1.1f));
        townMapBottomRoot.addView(bottomRow, new LinearLayout.LayoutParams(-1, -1));

        // Mount and position every panel precisely without obstructing the native 4:3 map
        townMapTopRoot.setVisibility(View.VISIBLE);
        townMapRightRoot.setVisibility(View.VISIBLE);
        townMapBottomRoot.setVisibility(View.VISIBLE);
        townMapRingView.setVisibility(View.VISIBLE);

        syncWindowBounds(townMapTopRoot, 0, 0, screenW, topH, true);
        syncWindowBounds(townMapRightRoot, rightX, topH, rightW, rightH, true);
        syncWindowBounds(townMapBottomRoot, 0, bottomY, bottomW, bottomH, true);
        syncWindowBounds(townMapRingView, mapX, mapY, mapW, mapH, false);
    }

    private void hideAllSheet3Panels() {
        townMapTopRoot.setVisibility(View.GONE);
        townMapRightRoot.setVisibility(View.GONE);
        townMapBottomRoot.setVisibility(View.GONE);
        townMapRingView.setVisibility(View.GONE);
        syncWindowBounds(townMapTopRoot, 0, 0, 1, 1, false);
        syncWindowBounds(townMapRightRoot, 0, 0, 1, 1, false);
        syncWindowBounds(townMapBottomRoot, 0, 0, 1, 1, false);
        syncWindowBounds(townMapRingView, 0, 0, 1, 1, false);
    }

    private JSONObject selectedPartyMon() {
        JSONArray party = lastLiveObj != null ? lastLiveObj.optJSONArray("party") : null;
        if (party == null || party.length() == 0) return null;
        int idx = Math.max(0, Math.min(party.length() - 1, sheet3PartySlot));
        sheet3PartySlot = idx;
        return party.optJSONObject(idx);
    }

    /** Screen 18: 55/45 Super Training Hub + Live Effort-o-Meter EV Hexagon. */
    private void renderSuperTrainingHubOverlay(
            int mapX, int mapY, int mapW, int mapH, int screenW, int screenH) {
        int topH = Math.max(dp(40), mapY);
        int rightX = mapX + mapW;
        int rightW = Math.max(1, screenW - rightX);
        int rightH = Math.max(1, screenH - topH);
        int bottomY = mapY + mapH;
        int bottomW = Math.max(1, rightX);
        int bottomH = Math.max(1, screenH - bottomY);

        // Top Header Bar (100% opaque above the custom 4:3 frame)
        LinearLayout topBar = new LinearLayout(activity);
        topBar.setClickable(true);
        topBar.setOrientation(LinearLayout.HORIZONTAL);
        topBar.setGravity(Gravity.CENTER_VERTICAL);
        topBar.setPadding(dp(12), dp(4), dp(12), dp(4));
        topBar.setBackground(PokeZTheme.glassPanel(activity, 0xff0c1a30, 0xff07101f, 0x8838bdf8, 1, 0));

        TextView exitBtn = txt("← Exit", 11, 0xffe2e8f0, true);
        exitBtn.setPadding(dp(12), dp(6), dp(12), dp(6));
        exitBtn.setBackground(boxBg(0xff162642, 0x883b598a, 1, 9));
        exitBtn.setOnClickListener(v -> PokeZCompanion.nativeUiAction(53));
        topBar.addView(exitBtn);

        TextView titleTv = txt("SUPER TRAINING HUB  ·  EFFORT-O-METER", 14.5f, 0xfff8fafc, true);
        titleTv.setGravity(Gravity.CENTER);
        PokeZTheme.setLeftIcon(activity, titleTv, PokeZTheme.ICON_SUPER_TRAINING, 18, 8);
        topBar.addView(titleTv, new LinearLayout.LayoutParams(0, -2, 1f));

        TextView pssJumpTop = txt("PSS", 11.5f, 0xfffde68a, true);
        pssJumpTop.setPadding(dp(11), dp(6), dp(11), dp(6));
        pssJumpTop.setBackground(boxBg(0xff451a03, 0xaaf59e0b, 1, 9));
        PokeZTheme.setLeftIcon(activity, pssJumpTop, PokeZTheme.ICON_PSS, 14, 5);
        pssJumpTop.setOnClickListener(v -> PokeZCompanion.nativeUiAction(48));
        topBar.addView(pssJumpTop);

        TextView amieJumpTop = txt("Amie", 11.5f, 0xfffbcfe8, true);
        amieJumpTop.setPadding(dp(11), dp(6), dp(11), dp(6));
        amieJumpTop.setBackground(boxBg(0xff500724, 0xaaf472b6, 1, 9));
        PokeZTheme.setLeftIcon(activity, amieJumpTop, PokeZTheme.ICON_AMIE, 14, 5);
        amieJumpTop.setOnClickListener(v -> PokeZCompanion.nativeUiAction(49));
        LinearLayout.LayoutParams ajtlp = new LinearLayout.LayoutParams(-2, -2);
        ajtlp.setMarginStart(dp(6));
        topBar.addView(amieJumpTop, ajtlp);
        townMapTopRoot.addView(topBar, new LinearLayout.LayoutParams(-1, -1));

        // Right Effort-o-Meter Panel
        LinearLayout rightCol = new LinearLayout(activity);
        rightCol.setOrientation(LinearLayout.VERTICAL);
        rightCol.setPadding(dp(12), dp(10), dp(12), dp(10));
        rightCol.setBackground(PokeZTheme.glassPanel(activity, 0xff0d192d, 0xff081120, 0x8838bdf8, 1, 0));

        JSONArray party = lastLiveObj != null ? lastLiveObj.optJSONArray("party") : null;
        if (party != null && party.length() > 0) {
            LinearLayout partyStrip = new LinearLayout(activity);
            partyStrip.setOrientation(LinearLayout.HORIZONTAL);
            int cnt = Math.min(6, party.length());
            for (int i = 0; i < cnt; i++) {
                final int idx = i;
                JSONObject m = party.optJSONObject(i);
                int sp = m != null ? m.optInt("species", 0) : 0;
                String sName = "Slot " + (i + 1);
                JSONObject spObj = speciesById.get(sp);
                if (spObj != null) sName = spObj.optString("name", sName);
                boolean sel = idx == sheet3PartySlot;
                TextView pPill = txt(sName, 9.5f, sel ? 0xffffffff : 0xff94a3b8, sel);
                pPill.setSingleLine(true);
                pPill.setEllipsize(TextUtils.TruncateAt.END);
                pPill.setGravity(Gravity.CENTER);
                pPill.setPadding(dp(5), dp(4), dp(5), dp(4));
                pPill.setBackground(sel ? boxBg(0xff1d4ed8, 0xff38bdf8, 1, 8) : boxBg(0xff112039, 0xff2b4776, 1, 8));
                pPill.setOnClickListener(v -> {
                    sheet3PartySlot = idx;
                    renderTownMapOverlay();
                });
                LinearLayout.LayoutParams plp = new LinearLayout.LayoutParams(0, -2, 1f);
                if (i > 0) plp.setMarginStart(dp(4));
                partyStrip.addView(pPill, plp);
            }
            LinearLayout.LayoutParams pslp = new LinearLayout.LayoutParams(-1, -2);
            pslp.bottomMargin = dp(8);
            rightCol.addView(partyStrip, pslp);
        }

        JSONObject mon = selectedPartyMon();
        int[] evs = new int[]{0, 0, 0, 0, 0, 0};
        int natureId = -1;
        String monHeader = "Active Party Pokémon";
        int totalEv = 0;
        if (mon != null) {
            int sp = mon.optInt("species", 0);
            JSONObject spObj = speciesById.get(sp);
            String spName = spObj != null ? spObj.optString("name", "#" + sp) : ("#" + sp);
            String nick = mon.optString("nickname", spName);
            monHeader = (nick.isEmpty() ? spName : nick) + "  ·  Lv." + mon.optInt("level", 1);
            natureId = mon.optInt("nature", -1);
            JSONArray evArr = mon.optJSONArray("evs");
            for (int i = 0; i < 6 && evArr != null && i < evArr.length(); i++) {
                evs[i] = Math.max(0, Math.min(252, evArr.optInt(i, 0)));
                totalEv += evs[i];
            }
        }

        LinearLayout hexCard = new LinearLayout(activity);
        hexCard.setOrientation(LinearLayout.VERTICAL);
        hexCard.setPadding(dp(10), dp(8), dp(10), dp(8));
        hexCard.setBackground(PokeZTheme.glassPanel(activity, PokeZTheme.BG_CARD_TOP, PokeZTheme.BG_CARD_BOT, PokeZTheme.STROKE_SUBTLE, 1, 12));

        LinearLayout hexTop = new LinearLayout(activity);
        hexTop.setOrientation(LinearLayout.HORIZONTAL);
        hexTop.setGravity(Gravity.CENTER_VERTICAL);
        hexTop.addView(txt("Effort-o-Meter  ·  " + monHeader, 14f, 0xfff8fafc, true), new LinearLayout.LayoutParams(0, -2, 1f));
        TextView evPill = txt(totalEv >= 510 ? "510 / 510 MAX!" : (totalEv + " / 510 EV  (" + (510 - totalEv) + " left)"),
                12.5f, totalEv >= 510 ? 0xff4ade80 : 0xff7dd3fc, true);
        hexTop.addView(evPill);
        hexCard.addView(hexTop);

        LinearLayout.LayoutParams evBarLp = new LinearLayout.LayoutParams(-1, -2);
        evBarLp.topMargin = dp(6);
        evBarLp.bottomMargin = dp(6);
        LinearLayout evBar = PokeZTheme.statBarView(activity, totalEv, 510, 0xff38bdf8, 0xff0284c7, 8);
        evBar.setLayoutParams(evBarLp);
        hexCard.addView(evBar);

        PokeZSprites.StatRadarView hexView = new PokeZSprites.StatRadarView(activity);
        hexView.setStats(evs, 252, 0xff38bdf8, natureId);
        LinearLayout.LayoutParams hvlp = new LinearLayout.LayoutParams(-1, 0, 1f);
        hvlp.topMargin = dp(2);
        hexCard.addView(hexView, hvlp);

        String[] evLabels = {"HP", "Atk", "Def", "Spe", "SpA", "SpD"};
        LinearLayout evChips = new LinearLayout(activity);
        evChips.setOrientation(LinearLayout.HORIZONTAL);
        for (int i = 0; i < 6; i++) {
            TextView c = txt(evLabels[i] + " " + evs[i], 11.5f, evs[i] >= 252 ? 0xff4ade80 : 0xffe2e8f0, evs[i] > 0);
            c.setGravity(Gravity.CENTER);
            c.setPadding(dp(4), dp(5), dp(4), dp(5));
            c.setBackground(boxBg(0xff0f1e36, 0x6638bdf8, 1, 7));
            LinearLayout.LayoutParams clp = new LinearLayout.LayoutParams(0, -2, 1f);
            if (i > 0) clp.setMarginStart(dp(4));
            evChips.addView(c, clp);
        }
        hexCard.addView(evChips);
        rightCol.addView(hexCard, new LinearLayout.LayoutParams(-1, 0, 1f));

        LinearLayout actionRow = new LinearLayout(activity);
        actionRow.setOrientation(LinearLayout.HORIZONTAL);
        actionRow.setGravity(Gravity.CENTER_VERTICAL);

        TextView switchBtn = txt("Switch Pokémon", 13f, 0xffe0f2fe, true);
        switchBtn.setGravity(Gravity.CENTER);
        switchBtn.setPadding(dp(12), dp(12), dp(12), dp(12));
        switchBtn.setBackground(PokeZTheme.glossButton(activity, 0xff0f766e, 0xff115e59, 0xff5eead4, 12));
        PokeZTheme.setLeftIcon(activity, switchBtn, PokeZTheme.ICON_SWAP, 16, 6);
        switchBtn.setOnClickListener(v -> showSwitchPokemonDialog());
        actionRow.addView(switchBtn, new LinearLayout.LayoutParams(0, -2, 1f));

        TextView startBtn = txt("START REGIMEN", 13.5f, 0xffffffff, true);
        startBtn.setGravity(Gravity.CENTER);
        startBtn.setPadding(dp(12), dp(12), dp(12), dp(12));
        startBtn.setBackground(PokeZTheme.glossButton(activity, 0xff3b82f6, 0xff1d4ed8, 0xff93c5fd, 12));
        PokeZTheme.setLeftIcon(activity, startBtn, PokeZTheme.ICON_SUPER_TRAINING, 18, 6);
        startBtn.setOnClickListener(v -> PokeZCompanion.nativeUiAction(58));
        LinearLayout.LayoutParams srlp = new LinearLayout.LayoutParams(0, -2, 1.35f);
        srlp.setMarginStart(dp(8));
        actionRow.addView(startBtn, srlp);

        LinearLayout.LayoutParams sblp = new LinearLayout.LayoutParams(-1, -2);
        sblp.topMargin = dp(8);
        rightCol.addView(actionRow, sblp);
        townMapRightRoot.addView(rightCol, new LinearLayout.LayoutParams(-1, -1));

        // Bottom Bar (Full-height Core Training Guide + PSS & Amie Feature Cards)
        LinearLayout bottomRow = new LinearLayout(activity);
        bottomRow.setClickable(true);
        bottomRow.setOrientation(LinearLayout.HORIZONTAL);
        bottomRow.setGravity(Gravity.CENTER_VERTICAL);
        bottomRow.setPadding(dp(10), dp(8), dp(10), dp(8));
        bottomRow.setBackground(PokeZTheme.glassPanel(activity, 0xff0b1528, 0xff070f1d, 0x8838bdf8, 1, 0));

        LinearLayout infoCard = new LinearLayout(activity);
        infoCard.setOrientation(LinearLayout.VERTICAL);
        infoCard.setGravity(Gravity.CENTER_VERTICAL);
        infoCard.setPadding(dp(14), dp(10), dp(14), dp(10));
        infoCard.setBackground(PokeZTheme.glassPanel(activity, PokeZTheme.BG_CARD_TOP, PokeZTheme.BG_CARD_BOT, PokeZTheme.STROKE_SUBTLE, 1, 12));
        infoCard.addView(txt("CORE TRAINING & SANDBAGS", 12.5f, 0xff7dd3fc, true));
        TextView infoBody = txt("Tap the punching bag directly to earn EVs and discover new bags. Switch party members or start a regimen at right.",
                13f, 0xffe2e8f0, false);
        infoBody.setLineSpacing(dp(2), 1f);
        infoBody.setPadding(0, dp(4), 0, 0);
        infoCard.addView(infoBody);
        bottomRow.addView(infoCard, new LinearLayout.LayoutParams(0, -1, 1.25f));

        LinearLayout pssJumpCard = new LinearLayout(activity);
        pssJumpCard.setClickable(true);
        pssJumpCard.setOrientation(LinearLayout.HORIZONTAL);
        pssJumpCard.setGravity(Gravity.CENTER_VERTICAL);
        pssJumpCard.setPadding(dp(12), dp(10), dp(12), dp(10));
        pssJumpCard.setBackground(PokeZTheme.battleGlossCmd(activity, 0xfff59e0b, 0xffb45309, 0xff78350f, 0xfffde68a, 12));
        ImageView pjIc = PokeZTheme.iconView(activity, PokeZTheme.ICON_PSS, 34, 0xffffffff);
        LinearLayout.LayoutParams pjIcLp = (LinearLayout.LayoutParams) pjIc.getLayoutParams();
        pjIcLp.setMarginEnd(dp(10));
        pssJumpCard.addView(pjIc, pjIcLp);
        LinearLayout pjText = new LinearLayout(activity);
        pjText.setOrientation(LinearLayout.VERTICAL);
        pjText.addView(txt("PSS / O-Powers", 13.5f, 0xffffffff, true));
        pjText.addView(txt("Buffs & Holo Caster", 11f, 0xfffef3c7, false));
        pssJumpCard.addView(pjText, new LinearLayout.LayoutParams(0, -2, 1f));
        pssJumpCard.setOnClickListener(v -> PokeZCompanion.nativeUiAction(48));
        LinearLayout.LayoutParams pjlp = new LinearLayout.LayoutParams(0, -1, 0.85f);
        pjlp.setMarginStart(dp(8));
        bottomRow.addView(pssJumpCard, pjlp);

        LinearLayout amieJumpCard = new LinearLayout(activity);
        amieJumpCard.setClickable(true);
        amieJumpCard.setOrientation(LinearLayout.HORIZONTAL);
        amieJumpCard.setGravity(Gravity.CENTER_VERTICAL);
        amieJumpCard.setPadding(dp(12), dp(10), dp(12), dp(10));
        amieJumpCard.setBackground(PokeZTheme.battleGlossCmd(activity, 0xfff472b6, 0xffdb2777, 0xff9d174d, 0xfffbcfe8, 12));
        ImageView ajIc = PokeZTheme.iconView(activity, PokeZTheme.ICON_AMIE, 34, 0xffffffff);
        LinearLayout.LayoutParams ajIcLp = (LinearLayout.LayoutParams) ajIc.getLayoutParams();
        ajIcLp.setMarginEnd(dp(10));
        amieJumpCard.addView(ajIc, ajIcLp);
        LinearLayout ajText = new LinearLayout(activity);
        ajText.setOrientation(LinearLayout.VERTICAL);
        ajText.addView(txt("Pokémon-Amie", 13.5f, 0xffffffff, true));
        ajText.addView(txt("Affection & Poké Puffs", 11f, 0xfffce7f3, false));
        amieJumpCard.addView(ajText, new LinearLayout.LayoutParams(0, -2, 1f));
        amieJumpCard.setOnClickListener(v -> PokeZCompanion.nativeUiAction(49));
        LinearLayout.LayoutParams ajlp = new LinearLayout.LayoutParams(0, -1, 0.85f);
        ajlp.setMarginStart(dp(8));
        bottomRow.addView(amieJumpCard, ajlp);
        townMapBottomRoot.addView(bottomRow, new LinearLayout.LayoutParams(-1, -1));

        Bitmap stFrame = uiRawOverworld ? PokeZTheme.optionalResBitmap(activity, "frame_super_training") : null;
        townMapTopRoot.setVisibility(View.VISIBLE);
        townMapRightRoot.setVisibility(View.VISIBLE);
        townMapBottomRoot.setVisibility(View.VISIBLE);
        if (stFrame != null) {
            townMapRingView.setFrameOverlay(stFrame, 1.0f, 0, null);
            townMapRingView.setVisibility(View.VISIBLE);
            syncWindowBounds(townMapRingView, mapX, mapY, mapW, mapH, false);
        } else {
            townMapRingView.setFrameOverlay(null, 1.0f, 0, null);
            townMapRingView.setVisibility(View.GONE);
            syncWindowBounds(townMapRingView, 0, 0, 1, 1, false);
        }
        syncWindowBounds(townMapTopRoot, 0, 0, screenW, topH, true);
        syncWindowBounds(townMapRightRoot, rightX, topH, rightW, rightH, true);
        syncWindowBounds(townMapBottomRoot, 0, bottomY, bottomW, bottomH, true);
    }

    private void showSwitchPokemonDialog() {
        JSONArray party = lastLiveObj != null ? lastLiveObj.optJSONArray("party") : null;
        if (party == null || party.length() <= 1) {
            Toast.makeText(activity, "Only 1 Pokémon in party", Toast.LENGTH_SHORT).show();
            return;
        }
        LinearLayout box = new LinearLayout(activity);
        box.setOrientation(LinearLayout.VERTICAL);
        box.setPadding(dp(14), dp(14), dp(14), dp(12));
        box.setBackground(PokeZTheme.glassPanel(activity, 0xf80d192d, 0xf8081120, 0xff38bdf8, 1, 16));

        box.addView(txt("SWITCH SUPER TRAINING POKÉMON", 13.5f, 0xffe0f2fe, true));
        TextView sub = txt("Select a Pokémon to make lead trainer & inspect live EVs:", 11, 0xff94a3b8, false);
        sub.setPadding(0, dp(2), 0, dp(10));
        box.addView(sub);

        ScrollView sc = new ScrollView(activity);
        LinearLayout list = new LinearLayout(activity);
        list.setOrientation(LinearLayout.VERTICAL);
        sc.addView(list);
        box.addView(sc, new LinearLayout.LayoutParams(-1, dp(280)));

        final AlertDialog picker = new AlertDialog.Builder(activity).setView(box).create();
        int cnt = Math.min(6, party.length());
        for (int i = 0; i < cnt; i++) {
            final int idx = i;
            JSONObject mon = party.optJSONObject(i);
            if (mon == null) continue;
            int sp = mon.optInt("species", 0);
            int lv = mon.optInt("level", 1);
            boolean isEgg = mon.optBoolean("is_egg", false);
            JSONObject spObj = speciesById.get(sp);
            String spName = spObj != null ? spObj.optString("name", "#" + sp) : ("#" + sp);
            String nick = mon.optString("nickname", spName);
            String label = isEgg ? "Pokémon Egg" : (nick.isEmpty() ? spName : nick);
            int totalEv = 0;
            JSONArray evArr = mon.optJSONArray("evs");
            for (int k = 0; k < 6 && evArr != null && k < evArr.length(); k++) {
                totalEv += Math.max(0, evArr.optInt(k, 0));
            }
            boolean isCur = idx == sheet3PartySlot;

            LinearLayout row = new LinearLayout(activity);
            row.setOrientation(LinearLayout.HORIZONTAL);
            row.setGravity(Gravity.CENTER_VERTICAL);
            row.setPadding(dp(10), dp(7), dp(10), dp(7));
            row.setBackground(isCur
                    ? boxBg(0xff1e3a8a, 0xff38bdf8, 1, 10)
                    : boxBg(0xff111f36, 0x553b598a, 1, 10));

            ImageView icon = PokeZSprites.pokemonIconView(activity, isEgg ? 0 : sp, dp(38), 0);
            row.addView(icon);

            LinearLayout col = new LinearLayout(activity);
            col.setOrientation(LinearLayout.VERTICAL);
            col.setPadding(dp(10), 0, dp(8), 0);
            col.addView(txt(label + (isEgg ? "" : "  Lv." + lv), 12.5f, 0xffffffff, true));
            col.addView(txt(isEgg ? "Cannot train Egg" : (totalEv + " / 510 EV"), 10.5f, 0xff7dd3fc, false));
            row.addView(col, new LinearLayout.LayoutParams(0, -2, 1f));

            TextView badge = txt(idx == 0 ? "LEAD" : "SELECT", 10, idx == 0 ? 0xff4ade80 : 0xffbae6fd, true);
            badge.setPadding(dp(8), dp(4), dp(8), dp(4));
            badge.setBackground(boxBg(idx == 0 ? 0xff14532d : 0xff162642, idx == 0 ? 0xff22c55e : 0xff38bdf8, 1, 8));
            row.addView(badge);

            row.setOnClickListener(v -> {
                if (isEgg) {
                    Toast.makeText(activity, "Eggs cannot participate in Super Training", Toast.LENGTH_SHORT).show();
                    return;
                }
                if (idx > 0) {
                    PokeZCompanion.nativeSwapPartySlots(0, idx);
                    sheet3PartySlot = 0;
                    Toast.makeText(activity, "Switched active trainer to " + label, Toast.LENGTH_SHORT).show();
                } else {
                    sheet3PartySlot = 0;
                }
                picker.dismiss();
                renderTownMapOverlay();
                townMapTopRoot.postDelayed(this::tickFastUi, 140L);
            });
            LinearLayout.LayoutParams rlp = new LinearLayout.LayoutParams(-1, -2);
            rlp.bottomMargin = dp(6);
            list.addView(row, rlp);
        }

        TextView closeBtn = txt("Cancel", 12, 0xffe2e8f0, true);
        closeBtn.setGravity(Gravity.CENTER);
        closeBtn.setPadding(dp(12), dp(9), dp(12), dp(9));
        closeBtn.setBackground(boxBg(0xff1e293b, 0xff475569, 1, 10));
        closeBtn.setOnClickListener(v -> picker.dismiss());
        LinearLayout.LayoutParams clp = new LinearLayout.LayoutParams(-1, -2);
        clp.topMargin = dp(8);
        box.addView(closeBtn, clp);

        picker.show();
        if (picker.getWindow() != null) {
            picker.getWindow().setBackgroundDrawableResource(android.R.color.transparent);
        }
    }

    /** Screen 17: Super-Training Regimens 3D Arena — Full-Screen Top View + Bottom-Right Touch Shield. */
    private void renderSuperTrainingArenaOverlay(int screenW, int screenH) {
        // 1) Slim Top Corner Pills leaving full 3D arena & Timer/Score HUD clear
        LinearLayout topStrip = new LinearLayout(activity);
        topStrip.setOrientation(LinearLayout.HORIZONTAL);
        topStrip.setGravity(Gravity.CENTER_VERTICAL);
        topStrip.setPadding(dp(12), dp(6), dp(12), dp(6));

        TextView badge = txt("⚽ SUPER TRAINING ARENA", 11, 0xffe0f2fe, true);
        badge.setPadding(dp(10), dp(6), dp(10), dp(6));
        badge.setBackground(PokeZTheme.glassPanel(activity, 0xd80b182e, 0xe0060f1e, 0x8838bdf8, 1, 12));
        topStrip.addView(badge);

        topStrip.addView(new View(activity), new LinearLayout.LayoutParams(0, 1, 1f));

        TextView quitBtn = txt("↩ Quit", 11, 0xffe2e8f0, true);
        quitBtn.setPadding(dp(12), dp(6), dp(12), dp(6));
        quitBtn.setBackground(PokeZTheme.glassPanel(activity, 0xd812243f, 0xe0081122, 0x8860a5fa, 1, 10));
        quitBtn.setOnClickListener(v -> PokeZCompanion.nativeUiAction(59));
        topStrip.addView(quitBtn);
        townMapTopRoot.addView(topStrip, new LinearLayout.LayoutParams(-1, -1));

        // 2) Bottom-Right Circular Touch Shield Button (holds 3DS L button cleanly with zero stick overlap)
        FrameLayout shieldPod = new FrameLayout(activity);
        TextView shieldBtn = txt("🛡\nSHIELD", 11.5f, 0xffffffff, true);
        shieldBtn.setGravity(Gravity.CENTER);
        shieldBtn.setBackground(PokeZTheme.glossButton(activity, 0xff0284c7, 0xff1e3a8a, 0xff7dd3fc, 40));
        shieldBtn.setOnTouchListener((v, ev) -> {
            int act = ev.getActionMasked();
            if (act == MotionEvent.ACTION_DOWN) {
                v.setAlpha(0.75f);
                if (hostActions != null) hostActions.setShieldHeld(true);
                return true;
            }
            if (act == MotionEvent.ACTION_UP || act == MotionEvent.ACTION_CANCEL) {
                v.setAlpha(1.0f);
                if (hostActions != null) hostActions.setShieldHeld(false);
                return true;
            }
            return false;
        });
        shieldPod.addView(shieldBtn, new FrameLayout.LayoutParams(dp(78), dp(78), Gravity.CENTER));
        townMapBottomRoot.addView(shieldPod, new LinearLayout.LayoutParams(-1, -1));

        townMapTopRoot.setVisibility(View.VISIBLE);
        townMapBottomRoot.setVisibility(View.VISIBLE);
        townMapRightRoot.setVisibility(View.GONE);
        townMapRingView.setVisibility(View.GONE);
        syncWindowBounds(townMapTopRoot, 0, 0, screenW, dp(44), true);
        int shSize = dp(92);
        syncWindowBounds(townMapBottomRoot, screenW - shSize - dp(20), screenH - shSize - dp(24), shSize, shSize, true);
        syncWindowBounds(townMapRightRoot, 0, 0, 1, 1, false);
        syncWindowBounds(townMapRingView, 0, 0, 1, 1, false);
    }

    /** Screen 13: Amie Active Minigames — Unified Sky-to-Grass Play Surface + Slim Top-Right Pause Pill. */
    private void renderAmieMinigameOverlay(int screenW, int screenH) {
        TextView pauseBtn = txt("⏸ PAUSE (B)", 11f, 0xffffffff, true);
        pauseBtn.setGravity(Gravity.CENTER);
        pauseBtn.setPadding(dp(12), dp(7), dp(12), dp(7));
        pauseBtn.setBackground(PokeZTheme.glassPanel(activity, 0xd80b182e, 0xe0060f1e, 0x9938bdf8, 1, 12));
        pauseBtn.setOnClickListener(v -> PokeZCompanion.nativeUiAction(31));
        townMapTopRoot.addView(pauseBtn, new LinearLayout.LayoutParams(-1, -1));

        townMapTopRoot.setVisibility(View.VISIBLE);
        townMapRightRoot.setVisibility(View.GONE);
        townMapBottomRoot.setVisibility(View.GONE);
        townMapRingView.setVisibility(View.GONE);
        syncWindowBounds(townMapTopRoot, Math.max(0, screenW - dp(122)), dp(8), dp(112), dp(36), true);
        syncWindowBounds(townMapRightRoot, 0, 0, 1, 1, false);
        syncWindowBounds(townMapBottomRoot, 0, 0, 1, 1, false);
        syncWindowBounds(townMapRingView, 0, 0, 1, 1, false);
    }

    /** Screens 15, 16A & 16B: Full-Bleed Archetype A Egg Hatch & Evolution Contextual Pills. */
    private void renderArchetypeACinematicOverlay(boolean isEggHatch, int screenW, int screenH) {
        LinearLayout pillCard = new LinearLayout(activity);
        pillCard.setOrientation(LinearLayout.VERTICAL);
        pillCard.setBackground(PokeZTheme.glassPanel(activity, 0xe80d1b33, 0xf2071020, 0x9938bdf8, 1, 12));
        pillCard.setPadding(dp(8), dp(8), dp(8), dp(8));

        if (isEggHatch) {
            TextView yesBtn = actionPill("YES — NICKNAME (A)", 0xff16a34a, 0xff86efac,
                    () -> PokeZCompanion.nativeUiAction(30));
            yesBtn.setGravity(Gravity.CENTER);
            yesBtn.setPadding(dp(12), dp(8), dp(12), dp(8));
            yesBtn.setBackground(PokeZTheme.battleGlossCmd(activity, 0xff22c55e, 0xff16a34a, 0xff14532d, 0xff86efac, 8));
            pillCard.addView(yesBtn, new LinearLayout.LayoutParams(-1, -2));

            TextView noBtn = actionPill("NO — SKIP (B)", 0xff1d4ed8, 0xff93c5fd,
                    () -> PokeZCompanion.nativeUiAction(31));
            noBtn.setGravity(Gravity.CENTER);
            noBtn.setPadding(dp(12), dp(8), dp(12), dp(8));
            noBtn.setBackground(PokeZTheme.battleGlossCmd(activity, 0xff3b82f6, 0xff2563eb, 0xff1e3a8a, 0xff93c5fd, 8));
            LinearLayout.LayoutParams nlp = new LinearLayout.LayoutParams(-1, -2);
            nlp.topMargin = dp(6);
            pillCard.addView(noBtn, nlp);
        } else {
            TextView cancelBtn = actionPill("↩ CANCEL (B)", 0xff1d4ed8, 0xff93c5fd,
                    () -> PokeZCompanion.nativeUiAction(31));
            cancelBtn.setGravity(Gravity.CENTER);
            cancelBtn.setPadding(dp(12), dp(8), dp(12), dp(8));
            cancelBtn.setBackground(PokeZTheme.battleGlossCmd(activity, 0xff3b82f6, 0xff2563eb, 0xff1e3a8a, 0xff93c5fd, 8));
            pillCard.addView(cancelBtn, new LinearLayout.LayoutParams(-1, -2));

            TextView contBtn = actionPill("CONTINUE (A)", 0xff16a34a, 0xff86efac,
                    () -> PokeZCompanion.nativeUiAction(30));
            contBtn.setGravity(Gravity.CENTER);
            contBtn.setPadding(dp(12), dp(8), dp(12), dp(8));
            contBtn.setBackground(PokeZTheme.battleGlossCmd(activity, 0xff22c55e, 0xff16a34a, 0xff14532d, 0xff86efac, 8));
            LinearLayout.LayoutParams clp = new LinearLayout.LayoutParams(-1, -2);
            clp.topMargin = dp(6);
            pillCard.addView(contBtn, clp);
        }

        townMapRightRoot.addView(pillCard, new LinearLayout.LayoutParams(-1, -1));
        townMapTopRoot.setVisibility(View.GONE);
        townMapRightRoot.setVisibility(View.VISIBLE);
        townMapBottomRoot.setVisibility(View.GONE);
        townMapRingView.setVisibility(View.GONE);
        syncWindowBounds(townMapTopRoot, 0, 0, 1, 1, false);
        syncWindowBounds(townMapRightRoot, Math.max(0, screenW - dp(208)), Math.max(0, screenH - dp(168)),
                dp(194), dp(88), true);
        syncWindowBounds(townMapBottomRoot, 0, 0, 1, 1, false);
        syncWindowBounds(townMapRingView, 0, 0, 1, 1, false);
    }

    /** Screen 43: Holo Caster — Full-Bleed 5:3 Live Playback + Floating Transport Controls. */
    private void renderHoloCasterPlaybackOverlay(int screenW, int screenH) {
        LinearLayout topBar = new LinearLayout(activity);
        topBar.setOrientation(LinearLayout.HORIZONTAL);
        topBar.setGravity(Gravity.CENTER_VERTICAL);
        topBar.setPadding(dp(12), dp(4), dp(12), dp(4));
        topBar.setBackground(PokeZTheme.glassPanel(activity, 0xd80b182e, 0xe4060f1e, 0x8822d3ee, 1, 0));
        topBar.addView(txt("HOLO CASTER  ·  Live Transmission", 13.5f, 0xfff8fafc, true),
                new LinearLayout.LayoutParams(0, -2, 1f));
        topBar.addView(badge("NATIVE 5:3", 0xff0284c7));
        townMapTopRoot.addView(topBar, new LinearLayout.LayoutParams(-1, -1));

        LinearLayout pillCard = new LinearLayout(activity);
        pillCard.setOrientation(LinearLayout.VERTICAL);
        pillCard.setBackground(PokeZTheme.glassPanel(activity, 0xe80d1b33, 0xf2071020, 0xbb22d3ee, 1, 12));
        pillCard.setPadding(dp(8), dp(8), dp(8), dp(8));

        LinearLayout topRow = new LinearLayout(activity);
        topRow.setOrientation(LinearLayout.HORIZONTAL);
        TextView playNextBtn = actionPill("PLAY / NEXT (A)", 0xff0284c7, 0xff7dd3fc,
                () -> PokeZCompanion.nativeUiAction(30));
        playNextBtn.setGravity(Gravity.CENTER);
        playNextBtn.setPadding(dp(8), dp(7), dp(8), dp(7));
        playNextBtn.setBackground(PokeZTheme.battleGlossCmd(activity, 0xff0ea5e9, 0xff0284c7, 0xff0c4a6e, 0xffbae6fd, 8));
        topRow.addView(playNextBtn, new LinearLayout.LayoutParams(0, -2, 1.15f));

        TextView skipBtn = actionPill("SKIP (B)", 0xffd97706, 0xfffde68a,
                () -> PokeZCompanion.nativeUiAction(31));
        skipBtn.setGravity(Gravity.CENTER);
        skipBtn.setPadding(dp(8), dp(7), dp(8), dp(7));
        skipBtn.setBackground(PokeZTheme.battleGlossCmd(activity, 0xfff59e0b, 0xffd97706, 0xff78350f, 0xfffef08a, 8));
        LinearLayout.LayoutParams slp = new LinearLayout.LayoutParams(0, -2, 0.85f);
        slp.setMarginStart(dp(6));
        topRow.addView(skipBtn, slp);
        pillCard.addView(topRow, new LinearLayout.LayoutParams(-1, -2));

        TextView archiveBtn = actionPill("ARCHIVE  (B)", 0xff1d4ed8, 0xff93c5fd,
                () -> PokeZCompanion.nativeUiAction(uiDualPreviewExpanded ? 70 : 31));
        archiveBtn.setGravity(Gravity.CENTER);
        archiveBtn.setPadding(dp(10), dp(7), dp(10), dp(7));
        archiveBtn.setBackground(PokeZTheme.battleGlossCmd(activity, 0xff3b82f6, 0xff2563eb, 0xff1e3a8a, 0xff93c5fd, 8));
        LinearLayout.LayoutParams alp = new LinearLayout.LayoutParams(-1, -2);
        alp.topMargin = dp(6);
        pillCard.addView(archiveBtn, alp);

        townMapRightRoot.addView(pillCard, new LinearLayout.LayoutParams(-1, -1));
        townMapTopRoot.setVisibility(View.VISIBLE);
        townMapRightRoot.setVisibility(View.VISIBLE);
        townMapBottomRoot.setVisibility(View.GONE);
        townMapRingView.setVisibility(View.GONE);
        syncWindowBounds(townMapTopRoot, 0, 0, screenW, dp(38), false);
        syncWindowBounds(townMapRightRoot, Math.max(0, screenW - dp(242)), Math.max(0, screenH - dp(156)),
                dp(228), dp(96), true);
        syncWindowBounds(townMapBottomRoot, 0, 0, 1, 1, false);
        syncWindowBounds(townMapRingView, 0, 0, 1, 1, false);
    }

    /** Screen 44: Holo Caster — Message Archive (60/40 Split + 5:3 Holo Preview + Play Controls). */
    private void renderHoloCasterArchiveOverlay(
            int mapX, int mapY, int mapW, int mapH, int screenW, int screenH) {
        if (uiDualPreviewExpanded) {
            renderHoloCasterPlaybackOverlay(screenW, screenH);
            return;
        }
        if (mapW <= 0 || mapH <= 0) {
            hideAllSheet3Panels();
            return;
        }
        int bgColor = 0xff061221;
        int panelTop = 0xff0c2440;
        int panelBot = 0xff061528;
        int accentColor = 0xff22d3ee;

        int topH = Math.max(dp(42), mapY - dp(4));
        int rightStart = mapX + mapW + dp(10);
        int rightW = Math.max(1, screenW - rightStart - dp(8));

        LinearLayout topBar = new LinearLayout(activity);
        topBar.setClickable(true);
        topBar.setOrientation(LinearLayout.HORIZONTAL);
        topBar.setGravity(Gravity.CENTER_VERTICAL);
        topBar.setPadding(dp(12), dp(4), dp(12), dp(4));
        topBar.setBackground(PokeZTheme.glassPanel(activity, panelTop, panelBot, accentColor, 1, 0));

        TextView backBtn = txt("← BACK (B)", 11, 0xffe2e8f0, true);
        backBtn.setPadding(dp(11), dp(6), dp(11), dp(6));
        backBtn.setBackground(boxBg(0xff1e293b, 0xff22d3ee, 1, 9));
        backBtn.setOnClickListener(v -> PokeZCompanion.nativeUiAction(31));
        topBar.addView(backBtn);

        TextView titleTv = txt("HOLO CASTER  ·  Message Archive", 14, 0xfff8fafc, true);
        titleTv.setGravity(Gravity.CENTER);
        topBar.addView(titleTv, new LinearLayout.LayoutParams(0, -2, 1f));

        TextView fullBtn = txt("⤢ Full 5:3", 11, 0xffffffff, true);
        fullBtn.setPadding(dp(11), dp(6), dp(11), dp(6));
        fullBtn.setBackground(PokeZTheme.battleGlossCmd(activity, 0xff0284c7, 0xff0369a1, 0xff0f172a, 0xff7dd3fc, 9));
        fullBtn.setOnClickListener(v -> PokeZCompanion.nativeUiAction(70));
        topBar.addView(fullBtn);
        townMapTopRoot.addView(topBar, new LinearLayout.LayoutParams(-1, -1));

        RectF botRect = new RectF(mapX, mapY, mapX + mapW, mapY + mapH);
        RectF topRect;
        if (lastTopRect[2] > 0 && lastTopRect[3] > 0) {
            topRect = new RectF(lastTopRect[0], lastTopRect[1],
                    lastTopRect[0] + lastTopRect[2], lastTopRect[1] + lastTopRect[3]);
        } else {
            int fbW = Math.max(dp(140), rightW - dp(8));
            int fbH = Math.round(fbW * 0.60f);
            int fbY = topH + dp(28);
            topRect = new RectF(rightStart, fbY, rightStart + fbW, fbY + fbH);
        }

        int dockY = Math.min(screenH - dp(104), Math.round(topRect.bottom) + dp(8));
        int dockH = Math.max(1, screenH - dockY - dp(8));

        LinearLayout rightDock = new LinearLayout(activity);
        rightDock.setClickable(true);
        rightDock.setOrientation(LinearLayout.VERTICAL);
        rightDock.setGravity(Gravity.CENTER_VERTICAL);
        rightDock.setPadding(dp(12), dp(10), dp(12), dp(10));
        rightDock.setBackground(PokeZTheme.glassPanel(activity, panelTop, panelBot, accentColor, 1, 14));

        LinearLayout navRow = new LinearLayout(activity);
        navRow.setOrientation(LinearLayout.HORIZONTAL);
        TextView prevBtn = txt("▲ Prev", 12, 0xffffffff, true);
        prevBtn.setGravity(Gravity.CENTER);
        prevBtn.setPadding(dp(6), dp(8), dp(6), dp(8));
        prevBtn.setBackground(PokeZTheme.glossButton(activity, 0xff1e3a5f, 0xff132743, 0xff38bdf8, 9));
        prevBtn.setOnClickListener(v -> PokeZCompanion.nativeUiAction(66));
        navRow.addView(prevBtn, new LinearLayout.LayoutParams(0, -2, 1f));

        TextView nextBtn = txt("▼ Next", 12, 0xffffffff, true);
        nextBtn.setGravity(Gravity.CENTER);
        nextBtn.setPadding(dp(6), dp(8), dp(6), dp(8));
        nextBtn.setBackground(PokeZTheme.glossButton(activity, 0xff1e3a5f, 0xff132743, 0xff38bdf8, 9));
        nextBtn.setOnClickListener(v -> PokeZCompanion.nativeUiAction(67));
        LinearLayout.LayoutParams nlp = new LinearLayout.LayoutParams(0, -2, 1f);
        nlp.setMarginStart(dp(8));
        navRow.addView(nextBtn, nlp);
        LinearLayout.LayoutParams nrLp = new LinearLayout.LayoutParams(-1, -2);
        nrLp.bottomMargin = dp(10);
        rightDock.addView(navRow, nrLp);

        TextView playBtn = txt("▶  PLAY HOLOGRAM  (A)", 13, 0xffffffff, true);
        playBtn.setGravity(Gravity.CENTER);
        playBtn.setPadding(dp(10), dp(11), dp(10), dp(11));
        playBtn.setBackground(PokeZTheme.battleGlossCmd(activity, 0xff22c55e, 0xff15803d, 0xff14532d, 0xff86efac, 10));
        playBtn.setOnClickListener(v -> PokeZCompanion.nativeUiAction(30));
        LinearLayout.LayoutParams pLp = new LinearLayout.LayoutParams(-1, -2);
        pLp.bottomMargin = dp(8);
        rightDock.addView(playBtn, pLp);

        TextView cancelBtn = txt("BACK  (B)", 12, 0xffe2e8f0, true);
        cancelBtn.setGravity(Gravity.CENTER);
        cancelBtn.setPadding(dp(10), dp(9), dp(10), dp(9));
        cancelBtn.setBackground(PokeZTheme.glossButton(activity, 0xff334155, 0xff1e293b, 0xff64748b, 10));
        cancelBtn.setOnClickListener(v -> PokeZCompanion.nativeUiAction(31));
        rightDock.addView(cancelBtn, new LinearLayout.LayoutParams(-1, -2));
        townMapRightRoot.addView(rightDock, new LinearLayout.LayoutParams(-1, -1));

        int botY = Math.min(screenH - dp(38), mapY + mapH + dp(6));
        int botW = Math.max(1, mapX + mapW);
        int botH = Math.max(1, screenH - botY);
        LinearLayout bottomRow = new LinearLayout(activity);
        bottomRow.setClickable(true);
        bottomRow.setOrientation(LinearLayout.HORIZONTAL);
        bottomRow.setGravity(Gravity.CENTER_VERTICAL);
        bottomRow.setPadding(dp(12), dp(6), dp(12), dp(6));
        bottomRow.setBackgroundColor(bgColor);

        TextView hintTv = txt(
                "Holo Caster Archive · Tap a broadcast on the left or press PLAY HOLOGRAM (A)",
                11, 0xffbae6fd, false);
        hintTv.setGravity(Gravity.CENTER);
        hintTv.setPadding(dp(10), dp(6), dp(10), dp(6));
        hintTv.setBackground(PokeZTheme.glassPanel(activity, panelTop, panelBot, accentColor, 1, 10));
        bottomRow.addView(hintTv, new LinearLayout.LayoutParams(-1, -2));
        townMapBottomRoot.addView(bottomRow, new LinearLayout.LayoutParams(-1, -1));

        townMapRingView.setDualWindowFrame(botRect, topRect, bgColor, accentColor, panelTop, "HOLO PREVIEW (5:3 TOP SCREEN)");
        townMapRingView.setVisibility(View.VISIBLE);
        townMapTopRoot.setVisibility(View.VISIBLE);
        townMapRightRoot.setVisibility(View.VISIBLE);
        townMapBottomRoot.setVisibility(View.VISIBLE);
        syncWindowBounds(townMapRingView, 0, 0, screenW, screenH, false);
        syncWindowBounds(townMapTopRoot, 0, 0, screenW, topH, true);
        syncWindowBounds(townMapRightRoot, rightStart, dockY, rightW, dockH, true);
        syncWindowBounds(townMapBottomRoot, 0, botY, botW, botH, true);
    }

    private String currentZoneTitleOrFallback(String fallback) {
        int zid = lastLiveObj != null ? lastLiveObj.optInt("zone_id", -1) : -1;
        String zName = zid >= 0 ? zoneNames.get(zid) : "";
        return (zName != null && !zName.isEmpty()) ? zName : fallback;
    }

    /** Screen 46: Photo Spots — Full-Bleed 5:3 Snapshot & Save Overlay. */
    private void renderPhotoReviewOverlay(int screenW, int screenH) {
        String spotName = currentZoneTitleOrFallback("Lumiose Album");
        LinearLayout topBar = new LinearLayout(activity);
        topBar.setClickable(true);
        topBar.setOrientation(LinearLayout.HORIZONTAL);
        topBar.setGravity(Gravity.CENTER_VERTICAL);
        topBar.setPadding(dp(12), dp(4), dp(12), dp(4));
        topBar.setBackground(PokeZTheme.glassPanel(activity, 0xd80b182e, 0xe4060f1e, 0x8838bdf8, 1, 0));
        if (uiDualPreviewExpanded) {
            TextView splitBtn = txt("← Viewfinder", 11, 0xffffffff, true);
            splitBtn.setPadding(dp(10), dp(5), dp(10), dp(5));
            splitBtn.setBackground(PokeZTheme.glossButton(activity, 0xff2563eb, 0xff1d4ed8, 0xff93c5fd, 8));
            splitBtn.setOnClickListener(v -> PokeZCompanion.nativeUiAction(70));
            LinearLayout.LayoutParams slp = new LinearLayout.LayoutParams(-2, -2);
            slp.setMarginEnd(dp(10));
            topBar.addView(splitBtn, slp);
        }
        topBar.addView(txt("PHOTO REVIEW  ·  " + spotName, 13.5f, 0xfff8fafc, true),
                new LinearLayout.LayoutParams(0, -2, 1f));
        topBar.addView(badge("NATIVE 5:3", 0xff0284c7));
        townMapTopRoot.addView(topBar, new LinearLayout.LayoutParams(-1, -1));

        LinearLayout pillCard = new LinearLayout(activity);
        pillCard.setClickable(true);
        pillCard.setOrientation(LinearLayout.VERTICAL);
        pillCard.setBackground(PokeZTheme.glassPanel(activity, 0xec0d1b33, 0xf4071020, 0xbb38bdf8, 1, 12));
        pillCard.setPadding(dp(9), dp(9), dp(9), dp(9));

        TextView capTv = txt(spotName, 11, 0xffbae6fd, true);
        capTv.setSingleLine(true);
        LinearLayout.LayoutParams clp = new LinearLayout.LayoutParams(-1, -2);
        clp.bottomMargin = dp(6);
        pillCard.addView(capTv, clp);

        TextView saveBtn = actionPill("SAVE PHOTO  (A)", 0xff15803d, 0xff86efac,
                () -> PokeZCompanion.nativeUiAction(30));
        saveBtn.setGravity(Gravity.CENTER);
        saveBtn.setPadding(dp(10), dp(8), dp(10), dp(8));
        saveBtn.setBackground(PokeZTheme.battleGlossCmd(activity, 0xff22c55e, 0xff15803d, 0xff14532d, 0xff86efac, 9));
        LinearLayout.LayoutParams sblp = new LinearLayout.LayoutParams(-1, -2);
        sblp.bottomMargin = dp(6);
        pillCard.addView(saveBtn, sblp);

        LinearLayout actRow = new LinearLayout(activity);
        actRow.setOrientation(LinearLayout.HORIZONTAL);
        TextView retakeBtn = actionPill("RETAKE", 0xffd97706, 0xfffde68a,
                () -> PokeZCompanion.nativeUiAction(uiDualPreviewExpanded ? 70 : 31));
        retakeBtn.setGravity(Gravity.CENTER);
        retakeBtn.setPadding(dp(8), dp(7), dp(8), dp(7));
        retakeBtn.setBackground(PokeZTheme.battleGlossCmd(activity, 0xfff59e0b, 0xffd97706, 0xff78350f, 0xfffef08a, 8));
        actRow.addView(retakeBtn, new LinearLayout.LayoutParams(0, -2, 1f));

        TextView exitBtn = actionPill("EXIT  (B)", 0xff1d4ed8, 0xff93c5fd,
                () -> PokeZCompanion.nativeUiAction(31));
        exitBtn.setGravity(Gravity.CENTER);
        exitBtn.setPadding(dp(8), dp(7), dp(8), dp(7));
        exitBtn.setBackground(PokeZTheme.battleGlossCmd(activity, 0xff3b82f6, 0xff2563eb, 0xff1e3a8a, 0xff93c5fd, 8));
        LinearLayout.LayoutParams elp = new LinearLayout.LayoutParams(0, -2, 1f);
        elp.setMarginStart(dp(6));
        actRow.addView(exitBtn, elp);
        pillCard.addView(actRow, new LinearLayout.LayoutParams(-1, -2));

        townMapRightRoot.addView(pillCard, new LinearLayout.LayoutParams(-1, -1));
        townMapRingView.setDualWindowFrame(null, null, 0, 0, 0, null);
        townMapRingView.setVisibility(View.GONE);
        townMapTopRoot.setVisibility(View.VISIBLE);
        townMapRightRoot.setVisibility(View.VISIBLE);
        townMapBottomRoot.setVisibility(View.GONE);
        syncWindowBounds(townMapTopRoot, 0, 0, screenW, dp(38), true);
        syncWindowBounds(townMapRightRoot, Math.max(0, screenW - dp(236)), Math.max(0, screenH - dp(156)),
                dp(222), dp(112), true);
        syncWindowBounds(townMapBottomRoot, 0, 0, 1, 1, false);
        syncWindowBounds(townMapRingView, 0, 0, 1, 1, false);
    }

    /** Screen 45: Photo Spots — Live Viewfinder (Archetype B 70/30 Stack + Lens Controls). */
    private void renderPhotoViewfinderOverlay(
            int mapX, int mapY, int mapW, int mapH, int screenW, int screenH) {
        if (uiDualPreviewExpanded) {
            renderPhotoReviewOverlay(screenW, screenH);
            return;
        }
        if (mapW <= 0 || mapH <= 0) {
            hideAllSheet3Panels();
            return;
        }
        int bgColor = 0xff061221;
        int panelTop = 0xff0e2444;
        int panelBot = 0xff071428;
        int accentColor = 0xff38bdf8;
        String spotName = currentZoneTitleOrFallback("Kalos Scenic Spot");

        RectF botRect = new RectF(mapX, mapY, mapX + mapW, mapY + mapH);
        RectF topRect;
        if (lastTopRect[2] > 0 && lastTopRect[3] > 0) {
            topRect = new RectF(lastTopRect[0], lastTopRect[1],
                    lastTopRect[0] + lastTopRect[2], lastTopRect[1] + lastTopRect[3]);
        } else {
            int fbW = Math.round(screenW * 0.72f);
            int fbH = Math.round(fbW * 0.60f);
            int fbX = (screenW - fbW) / 2;
            topRect = new RectF(fbX, dp(44), fbX + fbW, dp(44) + fbH);
        }
        int topH = Math.max(dp(38), Math.round(topRect.top) - dp(4));

        LinearLayout topBar = new LinearLayout(activity);
        topBar.setClickable(true);
        topBar.setOrientation(LinearLayout.HORIZONTAL);
        topBar.setGravity(Gravity.CENTER_VERTICAL);
        topBar.setPadding(dp(12), dp(4), dp(12), dp(4));
        topBar.setBackground(PokeZTheme.glassPanel(activity, panelTop, panelBot, accentColor, 1, 0));
        TextView photoTitle = txt("PHOTO SPOT  ·  " + spotName, 13.5f, 0xfff8fafc, true);
        PokeZTheme.setLeftIcon(activity, photoTitle, PokeZTheme.ICON_CAMERA, 18, 8);
        topBar.addView(photoTitle, new LinearLayout.LayoutParams(0, -2, 1f));
        topBar.addView(badge("NATIVE 5:3", 0xff0284c7));
        TextView expBtn = txt("⤢ Full View", 11, 0xffffffff, true);
        expBtn.setPadding(dp(10), dp(5), dp(10), dp(5));
        expBtn.setBackground(PokeZTheme.battleGlossCmd(activity, 0xff0ea5e9, 0xff0284c7, 0xff0c4a6e, 0xffbae6fd, 8));
        expBtn.setOnClickListener(v -> PokeZCompanion.nativeUiAction(70));
        LinearLayout.LayoutParams elp = new LinearLayout.LayoutParams(-2, -2);
        elp.setMarginStart(dp(8));
        topBar.addView(expBtn, elp);
        townMapTopRoot.addView(topBar, new LinearLayout.LayoutParams(-1, -1));

        int dockX = mapX + mapW + dp(12);
        int dockW = Math.max(1, screenW - dockX - dp(8));
        int dockY = Math.max(Math.round(topRect.bottom) + dp(4), mapY - dp(2));
        int dockH = Math.max(1, screenH - dockY - dp(6));

        LinearLayout rightDock = new LinearLayout(activity);
        rightDock.setClickable(true);
        rightDock.setOrientation(LinearLayout.VERTICAL);
        rightDock.setGravity(Gravity.CENTER_VERTICAL);
        rightDock.setPadding(dp(10), dp(8), dp(10), dp(8));
        rightDock.setBackground(PokeZTheme.glassPanel(activity, panelTop, panelBot, accentColor, 1, 12));

        TextView takeBtn = txt("TAKE PHOTO  (A)", 13, 0xffffffff, true);
        takeBtn.setGravity(Gravity.CENTER);
        takeBtn.setPadding(dp(12), dp(9), dp(12), dp(9));
        takeBtn.setBackground(PokeZTheme.battleGlossCmd(activity, 0xff22c55e, 0xff15803d, 0xff14532d, 0xff86efac, 9));
        PokeZTheme.setLeftIcon(activity, takeBtn, PokeZTheme.ICON_CAMERA, 18, 6);
        takeBtn.setOnClickListener(v -> PokeZCompanion.nativeUiAction(30));
        LinearLayout.LayoutParams tlp = new LinearLayout.LayoutParams(-1, -2);
        tlp.bottomMargin = dp(7);
        rightDock.addView(takeBtn, tlp);

        LinearLayout lrRow = new LinearLayout(activity);
        lrRow.setOrientation(LinearLayout.HORIZONTAL);
        TextView lBtn = txt("L ZOOM −", 11.5f, 0xffffffff, true);
        lBtn.setGravity(Gravity.CENTER);
        lBtn.setPadding(dp(6), dp(7), dp(6), dp(7));
        lBtn.setBackground(PokeZTheme.glossButton(activity, 0xff1e3a5f, 0xff132743, 0xff38bdf8, 8));
        lBtn.setOnClickListener(v -> PokeZCompanion.nativeUiAction(34));
        lrRow.addView(lBtn, new LinearLayout.LayoutParams(0, -2, 1f));

        TextView rBtn = txt("R ZOOM +", 11.5f, 0xffffffff, true);
        rBtn.setGravity(Gravity.CENTER);
        rBtn.setPadding(dp(6), dp(7), dp(6), dp(7));
        rBtn.setBackground(PokeZTheme.glossButton(activity, 0xff1e3a5f, 0xff132743, 0xff38bdf8, 8));
        rBtn.setOnClickListener(v -> PokeZCompanion.nativeUiAction(35));
        LinearLayout.LayoutParams rlp = new LinearLayout.LayoutParams(0, -2, 1f);
        rlp.setMarginStart(dp(6));
        lrRow.addView(rBtn, rlp);
        LinearLayout.LayoutParams lrlp = new LinearLayout.LayoutParams(-1, -2);
        lrlp.bottomMargin = dp(7);
        rightDock.addView(lrRow, lrlp);

        LinearLayout botRow = new LinearLayout(activity);
        botRow.setOrientation(LinearLayout.HORIZONTAL);
        TextView resetBtn = txt("RESET LENS (Y)", 11.5f, 0xfffef3c7, true);
        resetBtn.setGravity(Gravity.CENTER);
        resetBtn.setPadding(dp(6), dp(8), dp(6), dp(8));
        resetBtn.setBackground(PokeZTheme.battleGlossCmd(activity, 0xfff59e0b, 0xffd97706, 0xff78350f, 0xfffef08a, 8));
        resetBtn.setOnClickListener(v -> PokeZCompanion.nativeUiAction(33));
        botRow.addView(resetBtn, new LinearLayout.LayoutParams(0, -2, 1.1f));

        TextView backBtn = txt("BACK (B)", 11.5f, 0xffe2e8f0, true);
        backBtn.setGravity(Gravity.CENTER);
        backBtn.setPadding(dp(6), dp(8), dp(6), dp(8));
        backBtn.setBackground(PokeZTheme.glossButton(activity, 0xff2563eb, 0xff1d4ed8, 0xff93c5fd, 8));
        backBtn.setOnClickListener(v -> PokeZCompanion.nativeUiAction(31));
        LinearLayout.LayoutParams blp = new LinearLayout.LayoutParams(0, -2, 0.9f);
        blp.setMarginStart(dp(6));
        botRow.addView(backBtn, blp);
        rightDock.addView(botRow, new LinearLayout.LayoutParams(-1, -2));

        townMapRightRoot.addView(rightDock, new LinearLayout.LayoutParams(-1, -1));
        townMapRingView.setDualWindowFrame(botRect, topRect, bgColor, accentColor, panelTop, null);
        townMapRingView.setDualTopOverlay(PokeZTheme.optionalResBitmap(activity, "studio_viewfinder_overlay"));
        townMapRingView.setVisibility(View.VISIBLE);
        townMapTopRoot.setVisibility(View.VISIBLE);
        townMapRightRoot.setVisibility(View.VISIBLE);
        townMapBottomRoot.setVisibility(View.GONE);
        syncWindowBounds(townMapRingView, 0, 0, screenW, screenH, false);
        syncWindowBounds(townMapTopRoot, 0, 0, screenW, topH, true);
        syncWindowBounds(townMapRightRoot, dockX, dockY, dockW, dockH, true);
        syncWindowBounds(townMapBottomRoot, 0, 0, 1, 1, false);
    }

    /** Screen 47: PR Video Studio — Timeline & Stage (Archetype B 70/30 Stack). */
    private void renderPrVideoTimelineOverlay(
            int mapX, int mapY, int mapW, int mapH, int screenW, int screenH) {
        int bgColor = 0xff061221;
        int panelTop = 0xff0c2440;
        int panelBot = 0xff061528;
        int accentColor = 0xff22d3ee;

        if (uiDualPreviewExpanded || mapW <= 0 || mapH <= 0) {
            LinearLayout topBar = new LinearLayout(activity);
            topBar.setClickable(true);
            topBar.setOrientation(LinearLayout.HORIZONTAL);
            topBar.setGravity(Gravity.CENTER_VERTICAL);
            topBar.setPadding(dp(12), dp(4), dp(12), dp(4));
            topBar.setBackground(PokeZTheme.glassPanel(activity, panelTop, panelBot, accentColor, 1, 0));
            if (uiDualPreviewExpanded) {
                TextView backSplit = txt("← Timeline", 11, 0xffffffff, true);
                backSplit.setPadding(dp(10), dp(5), dp(10), dp(5));
                backSplit.setBackground(PokeZTheme.glossButton(activity, 0xff2563eb, 0xff1d4ed8, 0xff93c5fd, 8));
                backSplit.setOnClickListener(v -> PokeZCompanion.nativeUiAction(70));
                LinearLayout.LayoutParams slp = new LinearLayout.LayoutParams(-2, -2);
                slp.setMarginEnd(dp(10));
                topBar.addView(backSplit, slp);
            }
            TextView prStageTitle = txt("PR VIDEO STUDIO  ·  Stage Playback", 13.5f, 0xfff8fafc, true);
            PokeZTheme.setLeftIcon(activity, prStageTitle, PokeZTheme.ICON_CLAPPER, 18, 8);
            topBar.addView(prStageTitle, new LinearLayout.LayoutParams(0, -2, 1f));
            topBar.addView(badge("10.0s CLIP", 0xffb45309));
            TextView bBtn = txt("BACK (B)", 11, 0xffe2e8f0, true);
            bBtn.setPadding(dp(10), dp(5), dp(10), dp(5));
            bBtn.setBackground(boxBg(0xff1e293b, 0xff22d3ee, 1, 8));
            bBtn.setOnClickListener(v -> PokeZCompanion.nativeUiAction(31));
            LinearLayout.LayoutParams blp = new LinearLayout.LayoutParams(-2, -2);
            blp.setMarginStart(dp(8));
            topBar.addView(bBtn, blp);

            townMapTopRoot.addView(topBar, new LinearLayout.LayoutParams(-1, -1));
            townMapRingView.setDualWindowFrame(null, null, 0, 0, 0, null);
            townMapRingView.setVisibility(View.GONE);
            townMapTopRoot.setVisibility(View.VISIBLE);
            townMapRightRoot.setVisibility(View.GONE);
            townMapBottomRoot.setVisibility(View.GONE);
            syncWindowBounds(townMapTopRoot, 0, 0, screenW, dp(40), true);
            syncWindowBounds(townMapRightRoot, 0, 0, 1, 1, false);
            syncWindowBounds(townMapBottomRoot, 0, 0, 1, 1, false);
            syncWindowBounds(townMapRingView, 0, 0, 1, 1, false);
            return;
        }

        RectF botRect = new RectF(mapX, mapY, mapX + mapW, mapY + mapH);
        RectF topRect;
        if (lastTopRect[2] > 0 && lastTopRect[3] > 0) {
            topRect = new RectF(lastTopRect[0], lastTopRect[1],
                    lastTopRect[0] + lastTopRect[2], lastTopRect[1] + lastTopRect[3]);
        } else {
            int fbW = Math.round(screenW * 0.72f);
            int fbH = Math.round(fbW * 0.60f);
            int fbX = (screenW - fbW) / 2;
            topRect = new RectF(fbX, dp(44), fbX + fbW, dp(44) + fbH);
        }
        int topH = Math.max(dp(38), Math.round(topRect.top) - dp(4));

        LinearLayout topBar = new LinearLayout(activity);
        topBar.setClickable(true);
        topBar.setOrientation(LinearLayout.HORIZONTAL);
        topBar.setGravity(Gravity.CENTER_VERTICAL);
        topBar.setPadding(dp(12), dp(4), dp(12), dp(4));
        topBar.setBackground(PokeZTheme.glassPanel(activity, panelTop, panelBot, accentColor, 1, 0));
        TextView prTitle = txt("PR VIDEO STUDIO  ·  Lumiose City", 13.5f, 0xfff8fafc, true);
        PokeZTheme.setLeftIcon(activity, prTitle, PokeZTheme.ICON_CLAPPER, 18, 8);
        topBar.addView(prTitle, new LinearLayout.LayoutParams(0, -2, 1f));
        topBar.addView(badge("10.0s CLIP", 0xffb45309));
        LinearLayout.LayoutParams nlp = new LinearLayout.LayoutParams(-2, -2);
        nlp.setMarginStart(dp(6));
        TextView nBadge = badge("NATIVE 5:3", 0xff0284c7);
        topBar.addView(nBadge, nlp);
        TextView fullBtn = txt("⤢ Full Stage", 11, 0xffffffff, true);
        fullBtn.setPadding(dp(10), dp(5), dp(10), dp(5));
        fullBtn.setBackground(PokeZTheme.battleGlossCmd(activity, 0xff0ea5e9, 0xff0284c7, 0xff0c4a6e, 0xffbae6fd, 8));
        fullBtn.setOnClickListener(v -> PokeZCompanion.nativeUiAction(70));
        LinearLayout.LayoutParams flp = new LinearLayout.LayoutParams(-2, -2);
        flp.setMarginStart(dp(8));
        topBar.addView(fullBtn, flp);
        townMapTopRoot.addView(topBar, new LinearLayout.LayoutParams(-1, -1));

        int dockX = mapX + mapW + dp(12);
        int dockW = Math.max(1, screenW - dockX - dp(8));
        int dockY = Math.max(Math.round(topRect.bottom) + dp(4), mapY - dp(2));
        int dockH = Math.max(1, screenH - dockY - dp(6));

        LinearLayout rightDock = new LinearLayout(activity);
        rightDock.setClickable(true);
        rightDock.setOrientation(LinearLayout.VERTICAL);
        rightDock.setGravity(Gravity.CENTER_VERTICAL);
        rightDock.setPadding(dp(10), dp(8), dp(10), dp(8));
        rightDock.setBackground(PokeZTheme.glassPanel(activity, panelTop, panelBot, accentColor, 1, 12));

        LinearLayout scrubRow = new LinearLayout(activity);
        scrubRow.setOrientation(LinearLayout.HORIZONTAL);
        TextView prevBtn = txt("◀ Scrub", 11.5f, 0xffffffff, true);
        prevBtn.setGravity(Gravity.CENTER);
        prevBtn.setPadding(dp(6), dp(7), dp(6), dp(7));
        prevBtn.setBackground(PokeZTheme.glossButton(activity, 0xff1e3a5f, 0xff132743, 0xff38bdf8, 8));
        prevBtn.setOnClickListener(v -> PokeZCompanion.nativeUiAction(68));
        scrubRow.addView(prevBtn, new LinearLayout.LayoutParams(0, -2, 1f));

        TextView nextBtn = txt("Scrub ▶", 11.5f, 0xffffffff, true);
        nextBtn.setGravity(Gravity.CENTER);
        nextBtn.setPadding(dp(6), dp(7), dp(6), dp(7));
        nextBtn.setBackground(PokeZTheme.glossButton(activity, 0xff1e3a5f, 0xff132743, 0xff38bdf8, 8));
        nextBtn.setOnClickListener(v -> PokeZCompanion.nativeUiAction(69));
        LinearLayout.LayoutParams srlp = new LinearLayout.LayoutParams(0, -2, 1f);
        srlp.setMarginStart(dp(6));
        scrubRow.addView(nextBtn, srlp);
        LinearLayout.LayoutParams srWrap = new LinearLayout.LayoutParams(-1, -2);
        srWrap.bottomMargin = dp(7);
        rightDock.addView(scrubRow, srWrap);

        TextView playBtn = txt("▶  PLAY 10s  (X)", 12, 0xffffffff, true);
        playBtn.setGravity(Gravity.CENTER);
        playBtn.setPadding(dp(8), dp(8), dp(8), dp(8));
        playBtn.setBackground(PokeZTheme.battleGlossCmd(activity, 0xfff59e0b, 0xffd97706, 0xff78350f, 0xfffef08a, 8));
        playBtn.setOnClickListener(v -> PokeZCompanion.nativeUiAction(36));
        LinearLayout.LayoutParams plp = new LinearLayout.LayoutParams(-1, -2);
        plp.bottomMargin = dp(7);
        rightDock.addView(playBtn, plp);

        LinearLayout botRow = new LinearLayout(activity);
        botRow.setOrientation(LinearLayout.HORIZONTAL);
        TextView saveBtn = txt("SAVE CLIP (A)", 11.5f, 0xffffffff, true);
        saveBtn.setGravity(Gravity.CENTER);
        saveBtn.setPadding(dp(6), dp(8), dp(6), dp(8));
        saveBtn.setBackground(PokeZTheme.battleGlossCmd(activity, 0xff22c55e, 0xff15803d, 0xff14532d, 0xff86efac, 8));
        saveBtn.setOnClickListener(v -> PokeZCompanion.nativeUiAction(30));
        botRow.addView(saveBtn, new LinearLayout.LayoutParams(0, -2, 1.15f));

        TextView backBtn = txt("BACK (B)", 11.5f, 0xffe2e8f0, true);
        backBtn.setGravity(Gravity.CENTER);
        backBtn.setPadding(dp(6), dp(8), dp(6), dp(8));
        backBtn.setBackground(PokeZTheme.glossButton(activity, 0xff2563eb, 0xff1d4ed8, 0xff93c5fd, 8));
        backBtn.setOnClickListener(v -> PokeZCompanion.nativeUiAction(31));
        LinearLayout.LayoutParams blp = new LinearLayout.LayoutParams(0, -2, 0.85f);
        blp.setMarginStart(dp(6));
        botRow.addView(backBtn, blp);
        rightDock.addView(botRow, new LinearLayout.LayoutParams(-1, -2));

        townMapRightRoot.addView(rightDock, new LinearLayout.LayoutParams(-1, -1));
        townMapRingView.setDualWindowFrame(botRect, topRect, bgColor, accentColor, panelTop, null);
        townMapRingView.setVisibility(View.VISIBLE);
        townMapTopRoot.setVisibility(View.VISIBLE);
        townMapRightRoot.setVisibility(View.VISIBLE);
        townMapBottomRoot.setVisibility(View.GONE);
        syncWindowBounds(townMapRingView, 0, 0, screenW, screenH, false);
        syncWindowBounds(townMapTopRoot, 0, 0, screenW, topH, true);
        syncWindowBounds(townMapRightRoot, dockX, dockY, dockW, dockH, true);
        syncWindowBounds(townMapBottomRoot, 0, 0, 1, 1, false);
    }

    /** Screen 48: PR Video Studio — Asset Editor (Archetype C 60/40 Split + Stage Preview). */
    private void renderPrVideoAssetEditorOverlay(
            int mapX, int mapY, int mapW, int mapH, int screenW, int screenH) {
        int bgColor = 0xff061221;
        int panelTop = 0xff0c2440;
        int panelBot = 0xff061528;
        int accentColor = 0xff22d3ee;

        if (uiDualPreviewExpanded) {
            LinearLayout topBar = new LinearLayout(activity);
            topBar.setClickable(true);
            topBar.setOrientation(LinearLayout.HORIZONTAL);
            topBar.setGravity(Gravity.CENTER_VERTICAL);
            topBar.setPadding(dp(12), dp(4), dp(12), dp(4));
            topBar.setBackground(PokeZTheme.glassPanel(activity, panelTop, panelBot, accentColor, 1, 0));
            TextView backSplit = txt("← Asset Grid", 11, 0xffffffff, true);
            backSplit.setPadding(dp(10), dp(5), dp(10), dp(5));
            backSplit.setBackground(PokeZTheme.glossButton(activity, 0xff2563eb, 0xff1d4ed8, 0xff93c5fd, 8));
            backSplit.setOnClickListener(v -> PokeZCompanion.nativeUiAction(70));
            LinearLayout.LayoutParams slp = new LinearLayout.LayoutParams(-2, -2);
            slp.setMarginEnd(dp(10));
            topBar.addView(backSplit, slp);
            topBar.addView(txt("PR ASSET EDITOR  ·  Stage Preview", 13.5f, 0xfff8fafc, true),
                    new LinearLayout.LayoutParams(0, -2, 1f));
            TextView applyBtn = txt("APPLY (A)", 11, 0xffffffff, true);
            applyBtn.setPadding(dp(10), dp(5), dp(10), dp(5));
            applyBtn.setBackground(PokeZTheme.battleGlossCmd(activity, 0xff22c55e, 0xff15803d, 0xff14532d, 0xff86efac, 8));
            applyBtn.setOnClickListener(v -> PokeZCompanion.nativeUiAction(30));
            topBar.addView(applyBtn);
            townMapTopRoot.addView(topBar, new LinearLayout.LayoutParams(-1, -1));
            townMapRingView.setDualWindowFrame(null, null, 0, 0, 0, null);
            townMapRingView.setVisibility(View.GONE);
            townMapTopRoot.setVisibility(View.VISIBLE);
            townMapRightRoot.setVisibility(View.GONE);
            townMapBottomRoot.setVisibility(View.GONE);
            syncWindowBounds(townMapTopRoot, 0, 0, screenW, dp(40), true);
            syncWindowBounds(townMapRightRoot, 0, 0, 1, 1, false);
            syncWindowBounds(townMapBottomRoot, 0, 0, 1, 1, false);
            syncWindowBounds(townMapRingView, 0, 0, 1, 1, false);
            return;
        }

        if (mapW <= 0 || mapH <= 0) {
            hideAllSheet3Panels();
            return;
        }
        int topH = Math.max(dp(42), mapY - dp(4));
        int rightStart = mapX + mapW + dp(10);
        int rightW = Math.max(1, screenW - rightStart - dp(8));

        LinearLayout topBar = new LinearLayout(activity);
        topBar.setClickable(true);
        topBar.setOrientation(LinearLayout.HORIZONTAL);
        topBar.setGravity(Gravity.CENTER_VERTICAL);
        topBar.setPadding(dp(12), dp(4), dp(12), dp(4));
        topBar.setBackground(PokeZTheme.glassPanel(activity, panelTop, panelBot, accentColor, 1, 0));

        TextView backBtn = txt("← BACK (B)", 11, 0xffe2e8f0, true);
        backBtn.setPadding(dp(11), dp(6), dp(11), dp(6));
        backBtn.setBackground(boxBg(0xff1e293b, 0xff22d3ee, 1, 9));
        backBtn.setOnClickListener(v -> PokeZCompanion.nativeUiAction(31));
        topBar.addView(backBtn);

        TextView titleTv = txt("PR ASSET EDITOR  ·  Clip Assets", 14, 0xfff8fafc, true);
        titleTv.setGravity(Gravity.CENTER);
        titleTv.setPadding(dp(10), 0, 0, 0);
        PokeZTheme.setLeftIcon(activity, titleTv, PokeZTheme.ICON_CLAPPER, 18, 6);
        topBar.addView(titleTv, new LinearLayout.LayoutParams(0, -2, 1f));

        TextView fullBtn = txt("⤢ Full Stage", 11, 0xffffffff, true);
        fullBtn.setPadding(dp(11), dp(6), dp(11), dp(6));
        fullBtn.setBackground(PokeZTheme.battleGlossCmd(activity, 0xff0284c7, 0xff0369a1, 0xff0f172a, 0xff7dd3fc, 9));
        fullBtn.setOnClickListener(v -> PokeZCompanion.nativeUiAction(70));
        topBar.addView(fullBtn);
        townMapTopRoot.addView(topBar, new LinearLayout.LayoutParams(-1, -1));

        RectF botRect = new RectF(mapX, mapY, mapX + mapW, mapY + mapH);
        RectF topRect;
        if (lastTopRect[2] > 0 && lastTopRect[3] > 0) {
            topRect = new RectF(lastTopRect[0], lastTopRect[1],
                    lastTopRect[0] + lastTopRect[2], lastTopRect[1] + lastTopRect[3]);
        } else {
            int fbW = Math.max(dp(140), rightW - dp(8));
            int fbH = Math.round(fbW * 0.60f);
            int fbY = topH + dp(28);
            topRect = new RectF(rightStart, fbY, rightStart + fbW, fbY + fbH);
        }

        int dockY = Math.min(screenH - dp(104), Math.round(topRect.bottom) + dp(8));
        int dockH = Math.max(1, screenH - dockY - dp(8));

        LinearLayout rightDock = new LinearLayout(activity);
        rightDock.setClickable(true);
        rightDock.setOrientation(LinearLayout.VERTICAL);
        rightDock.setGravity(Gravity.CENTER_VERTICAL);
        rightDock.setPadding(dp(12), dp(10), dp(12), dp(10));
        rightDock.setBackground(PokeZTheme.glassPanel(activity, panelTop, panelBot, accentColor, 1, 14));

        LinearLayout navRow = new LinearLayout(activity);
        navRow.setOrientation(LinearLayout.HORIZONTAL);
        TextView prevBtn = txt("▲ Prev", 12, 0xffffffff, true);
        prevBtn.setGravity(Gravity.CENTER);
        prevBtn.setPadding(dp(6), dp(8), dp(6), dp(8));
        prevBtn.setBackground(PokeZTheme.glossButton(activity, 0xff1e3a5f, 0xff132743, 0xff38bdf8, 9));
        prevBtn.setOnClickListener(v -> PokeZCompanion.nativeUiAction(66));
        navRow.addView(prevBtn, new LinearLayout.LayoutParams(0, -2, 1f));

        TextView nextBtn = txt("▼ Next", 12, 0xffffffff, true);
        nextBtn.setGravity(Gravity.CENTER);
        nextBtn.setPadding(dp(6), dp(8), dp(6), dp(8));
        nextBtn.setBackground(PokeZTheme.glossButton(activity, 0xff1e3a5f, 0xff132743, 0xff38bdf8, 9));
        nextBtn.setOnClickListener(v -> PokeZCompanion.nativeUiAction(67));
        LinearLayout.LayoutParams nlp = new LinearLayout.LayoutParams(0, -2, 1f);
        nlp.setMarginStart(dp(8));
        navRow.addView(nextBtn, nlp);
        LinearLayout.LayoutParams nrLp = new LinearLayout.LayoutParams(-1, -2);
        nrLp.bottomMargin = dp(8);
        rightDock.addView(navRow, nrLp);

        TextView applyBtn = txt("APPLY TO TIMELINE  (A)", 12.5f, 0xffffffff, true);
        applyBtn.setGravity(Gravity.CENTER);
        applyBtn.setPadding(dp(10), dp(10), dp(10), dp(10));
        applyBtn.setBackground(PokeZTheme.battleGlossCmd(activity, 0xff22c55e, 0xff15803d, 0xff14532d, 0xff86efac, 10));
        applyBtn.setOnClickListener(v -> PokeZCompanion.nativeUiAction(30));
        LinearLayout.LayoutParams aLp = new LinearLayout.LayoutParams(-1, -2);
        aLp.bottomMargin = dp(8);
        rightDock.addView(applyBtn, aLp);

        LinearLayout botBtns = new LinearLayout(activity);
        botBtns.setOrientation(LinearLayout.HORIZONTAL);
        TextView previewBtn = txt("▶ PREVIEW (Y)", 11.5f, 0xfffef3c7, true);
        previewBtn.setGravity(Gravity.CENTER);
        previewBtn.setPadding(dp(6), dp(8), dp(6), dp(8));
        previewBtn.setBackground(PokeZTheme.battleGlossCmd(activity, 0xfff59e0b, 0xffd97706, 0xff78350f, 0xfffef08a, 9));
        previewBtn.setOnClickListener(v -> PokeZCompanion.nativeUiAction(33));
        botBtns.addView(previewBtn, new LinearLayout.LayoutParams(0, -2, 1f));

        TextView cancelBtn = txt("BACK (B)", 11.5f, 0xffe2e8f0, true);
        cancelBtn.setGravity(Gravity.CENTER);
        cancelBtn.setPadding(dp(6), dp(8), dp(6), dp(8));
        cancelBtn.setBackground(PokeZTheme.glossButton(activity, 0xff334155, 0xff1e293b, 0xff64748b, 9));
        cancelBtn.setOnClickListener(v -> PokeZCompanion.nativeUiAction(31));
        LinearLayout.LayoutParams clp = new LinearLayout.LayoutParams(0, -2, 1f);
        clp.setMarginStart(dp(8));
        botBtns.addView(cancelBtn, clp);
        rightDock.addView(botBtns, new LinearLayout.LayoutParams(-1, -2));
        townMapRightRoot.addView(rightDock, new LinearLayout.LayoutParams(-1, -1));

        int botY = Math.min(screenH - dp(38), mapY + mapH + dp(6));
        int botW = Math.max(1, mapX + mapW);
        int botH = Math.max(1, screenH - botY);
        LinearLayout bottomRow = new LinearLayout(activity);
        bottomRow.setClickable(true);
        bottomRow.setOrientation(LinearLayout.HORIZONTAL);
        bottomRow.setGravity(Gravity.CENTER_VERTICAL);
        bottomRow.setPadding(dp(12), dp(6), dp(12), dp(6));
        bottomRow.setBackgroundColor(bgColor);
        TextView hintTv = txt(
                "Tap any pose, camera angle, caption, music or FX tile on the left to customize this clip",
                11, 0xffbae6fd, false);
        hintTv.setGravity(Gravity.CENTER);
        hintTv.setPadding(dp(10), dp(6), dp(10), dp(6));
        hintTv.setBackground(PokeZTheme.glassPanel(activity, panelTop, panelBot, accentColor, 1, 10));
        bottomRow.addView(hintTv, new LinearLayout.LayoutParams(-1, -2));
        townMapBottomRoot.addView(bottomRow, new LinearLayout.LayoutParams(-1, -1));

        townMapRingView.setDualWindowFrame(botRect, topRect, bgColor, accentColor, panelTop, "STAGE PREVIEW (5:3 TOP SCREEN)");
        townMapRingView.setVisibility(View.VISIBLE);
        townMapTopRoot.setVisibility(View.VISIBLE);
        townMapRightRoot.setVisibility(View.VISIBLE);
        townMapBottomRoot.setVisibility(View.VISIBLE);
        syncWindowBounds(townMapRingView, 0, 0, screenW, screenH, false);
        syncWindowBounds(townMapTopRoot, 0, 0, screenW, topH, true);
        syncWindowBounds(townMapRightRoot, rightStart, dockY, rightW, dockH, true);
        syncWindowBounds(townMapBottomRoot, 0, botY, botW, botH, true);
    }

    /** Screens 49 & 50: Coiffure Clips — Hairstyle Select & Hair Color Swatches (Boutique Gold). */
    private void renderSalonOverlay(
            boolean isColor, int mapX, int mapY, int mapW, int mapH, int screenW, int screenH) {
        int bgColor = 0xff28111b;
        int panelTop = 0xff5b2034;
        int panelBot = 0xff3d1423;
        int accentColor = 0xfff59e0b;
        int money = lastLiveObj != null ? Math.max(0, lastLiveObj.optInt("money", 0)) : 0;
        String moneyText = "₽" + String.format(Locale.US, "%,d", money);
        String title = isColor
                ? "COIFFURE CLIPS  ·  HAIR COLOR SWATCH TRAY"
                : "COIFFURE CLIPS  ·  HAIRSTYLE SELECTOR";

        if (uiDualPreviewExpanded || mapW <= 0 || mapH <= 0) {
            LinearLayout topBar = new LinearLayout(activity);
            topBar.setClickable(true);
            topBar.setOrientation(LinearLayout.HORIZONTAL);
            topBar.setGravity(Gravity.CENTER_VERTICAL);
            topBar.setPadding(dp(12), dp(4), dp(12), dp(4));
            topBar.setBackground(PokeZTheme.glassPanel(activity, panelTop, panelBot, accentColor, 1, 0));
            if (uiDualPreviewExpanded) {
                TextView splitBtn = txt("← Salon Controls", 11, 0xffffffff, true);
                splitBtn.setPadding(dp(10), dp(5), dp(10), dp(5));
                splitBtn.setBackground(PokeZTheme.glossButton(activity, 0xff2563eb, 0xff1d4ed8, 0xff93c5fd, 8));
                splitBtn.setOnClickListener(v -> PokeZCompanion.nativeUiAction(70));
                LinearLayout.LayoutParams slp = new LinearLayout.LayoutParams(-2, -2);
                slp.setMarginEnd(dp(10));
                topBar.addView(splitBtn, slp);
            }
            topBar.addView(txt(title, 13.5f, 0xfffef3c7, true),
                    new LinearLayout.LayoutParams(0, -2, 1f));
            TextView okBtn = txt(isColor ? "CONFIRM STYLE (A)" : "APPLY CUT (A)", 11, 0xffffffff, true);
            okBtn.setPadding(dp(10), dp(5), dp(10), dp(5));
            okBtn.setBackground(PokeZTheme.battleGlossCmd(activity, 0xff22c55e, 0xff15803d, 0xff14532d, 0xff86efac, 8));
            okBtn.setOnClickListener(v -> PokeZCompanion.nativeUiAction(30));
            topBar.addView(okBtn);
            townMapTopRoot.addView(topBar, new LinearLayout.LayoutParams(-1, -1));
            townMapRingView.setDualWindowFrame(null, null, 0, 0, 0, null);
            townMapRingView.setVisibility(View.GONE);
            townMapTopRoot.setVisibility(View.VISIBLE);
            townMapRightRoot.setVisibility(View.GONE);
            townMapBottomRoot.setVisibility(View.GONE);
            syncWindowBounds(townMapTopRoot, 0, 0, screenW, dp(40), true);
            syncWindowBounds(townMapRightRoot, 0, 0, 1, 1, false);
            syncWindowBounds(townMapBottomRoot, 0, 0, 1, 1, false);
            syncWindowBounds(townMapRingView, 0, 0, 1, 1, false);
            return;
        }

        RectF botRect = new RectF(mapX, mapY, mapX + mapW, mapY + mapH);
        RectF topRect;
        if (lastTopRect[2] > 0 && lastTopRect[3] > 0) {
            topRect = new RectF(lastTopRect[0], lastTopRect[1],
                    lastTopRect[0] + lastTopRect[2], lastTopRect[1] + lastTopRect[3]);
        } else {
            int fbW = Math.round(screenW * 0.72f);
            int fbH = Math.round(fbW * 0.60f);
            int fbX = (screenW - fbW) / 2;
            topRect = new RectF(fbX, dp(44), fbX + fbW, dp(44) + fbH);
        }
        int topH = Math.max(dp(38), Math.round(topRect.top) - dp(4));

        LinearLayout topBar = new LinearLayout(activity);
        topBar.setClickable(true);
        topBar.setOrientation(LinearLayout.HORIZONTAL);
        topBar.setGravity(Gravity.CENTER_VERTICAL);
        topBar.setPadding(dp(12), dp(4), dp(12), dp(4));
        topBar.setBackground(PokeZTheme.glassPanel(activity, panelTop, panelBot, accentColor, 1, 0));
        TextView salonTitle = txt(title, 13.5f, 0xfffef3c7, true);
        PokeZTheme.setLeftIcon(activity, salonTitle, PokeZTheme.ICON_HANGER, 18, 8);
        topBar.addView(salonTitle, new LinearLayout.LayoutParams(0, -2, 1f));
        TextView moneyPill = txt(moneyText, 11.5f, 0xfffef08a, true);
        moneyPill.setPadding(dp(10), dp(4), dp(10), dp(4));
        moneyPill.setBackground(boxBg(0xff451a03, 0xfff59e0b, 1, 8));
        topBar.addView(moneyPill);
        TextView zoomBtn = txt("⤢ Mirror", 11, 0xffffffff, true);
        zoomBtn.setPadding(dp(10), dp(5), dp(10), dp(5));
        zoomBtn.setBackground(PokeZTheme.battleGlossCmd(activity, 0xff9333ea, 0xff6b21a8, 0xff3b0764, 0xfffde68a, 8));
        zoomBtn.setOnClickListener(v -> PokeZCompanion.nativeUiAction(70));
        LinearLayout.LayoutParams zlp = new LinearLayout.LayoutParams(-2, -2);
        zlp.setMarginStart(dp(8));
        topBar.addView(zoomBtn, zlp);
        townMapTopRoot.addView(topBar, new LinearLayout.LayoutParams(-1, -1));

        int dockX = mapX + mapW + dp(12);
        int dockW = Math.max(1, screenW - dockX - dp(8));
        int dockY = Math.max(Math.round(topRect.bottom) + dp(4), mapY - dp(2));
        int dockH = Math.max(1, screenH - dockY - dp(6));

        LinearLayout rightDock = new LinearLayout(activity);
        rightDock.setClickable(true);
        rightDock.setOrientation(LinearLayout.VERTICAL);
        rightDock.setGravity(Gravity.CENTER_VERTICAL);
        rightDock.setPadding(dp(10), dp(8), dp(10), dp(8));
        rightDock.setBackground(PokeZTheme.glassPanel(activity, panelTop, panelBot, accentColor, 1, 12));

        // Boutique Gold segmented tab selector: HAIRSTYLE (49) | HAIR COLOR (50)
        LinearLayout tabRow = new LinearLayout(activity);
        tabRow.setOrientation(LinearLayout.HORIZONTAL);
        TextView styleTab = txt("HAIRSTYLE", 11, !isColor ? 0xff1f1206 : 0xfffde68a, true);
        styleTab.setGravity(Gravity.CENTER);
        styleTab.setPadding(dp(6), dp(6), dp(6), dp(6));
        styleTab.setBackground(!isColor
                ? PokeZTheme.battleGlossCmd(activity, 0xfffbbf24, 0xffd97706, 0xff78350f, 0xfffef08a, 8)
                : boxBg(0xff31111e, 0xff92400e, 1, 8));
        styleTab.setOnClickListener(v -> PokeZCompanion.nativeUiAction(81));
        tabRow.addView(styleTab, new LinearLayout.LayoutParams(0, -2, 1f));

        TextView colorTab = txt("HAIR COLOR", 11, isColor ? 0xff1f1206 : 0xfffde68a, true);
        colorTab.setGravity(Gravity.CENTER);
        colorTab.setPadding(dp(6), dp(6), dp(6), dp(6));
        colorTab.setBackground(isColor
                ? PokeZTheme.battleGlossCmd(activity, 0xfffbbf24, 0xffd97706, 0xff78350f, 0xfffef08a, 8)
                : boxBg(0xff31111e, 0xff92400e, 1, 8));
        colorTab.setOnClickListener(v -> PokeZCompanion.nativeUiAction(82));
        LinearLayout.LayoutParams ctlp = new LinearLayout.LayoutParams(0, -2, 1f);
        ctlp.setMarginStart(dp(6));
        tabRow.addView(colorTab, ctlp);
        LinearLayout.LayoutParams trWrap = new LinearLayout.LayoutParams(-1, -2);
        trWrap.bottomMargin = dp(7);
        rightDock.addView(tabRow, trWrap);

        if (!isColor) {
            LinearLayout rotRow = new LinearLayout(activity);
            rotRow.setOrientation(LinearLayout.HORIZONTAL);
            TextView rotL = txt("↺ ROTATE L", 11, 0xfffef3c7, true);
            rotL.setGravity(Gravity.CENTER);
            rotL.setPadding(dp(6), dp(6), dp(6), dp(6));
            rotL.setBackground(boxBg(0xff4a192b, 0xfff59e0b, 1, 8));
            rotL.setOnClickListener(v -> PokeZCompanion.nativeUiAction(34));
            rotRow.addView(rotL, new LinearLayout.LayoutParams(0, -2, 1f));

            TextView prevCut = txt("▲", 11.5f, 0xffffffff, true);
            prevCut.setGravity(Gravity.CENTER);
            prevCut.setPadding(dp(6), dp(6), dp(6), dp(6));
            prevCut.setBackground(boxBg(0xff4a192b, 0xfffbbf24, 1, 8));
            prevCut.setOnClickListener(v -> PokeZCompanion.nativeUiAction(66));
            LinearLayout.LayoutParams pclp = new LinearLayout.LayoutParams(0, -2, 0.55f);
            pclp.setMarginStart(dp(5));
            rotRow.addView(prevCut, pclp);

            TextView nextCut = txt("▼", 11.5f, 0xffffffff, true);
            nextCut.setGravity(Gravity.CENTER);
            nextCut.setPadding(dp(6), dp(6), dp(6), dp(6));
            nextCut.setBackground(boxBg(0xff4a192b, 0xfffbbf24, 1, 8));
            nextCut.setOnClickListener(v -> PokeZCompanion.nativeUiAction(67));
            LinearLayout.LayoutParams nclp = new LinearLayout.LayoutParams(0, -2, 0.55f);
            nclp.setMarginStart(dp(5));
            rotRow.addView(nextCut, nclp);

            TextView rotR = txt("ROTATE R ↻", 11, 0xfffef3c7, true);
            rotR.setGravity(Gravity.CENTER);
            rotR.setPadding(dp(6), dp(6), dp(6), dp(6));
            rotR.setBackground(boxBg(0xff4a192b, 0xfff59e0b, 1, 8));
            rotR.setOnClickListener(v -> PokeZCompanion.nativeUiAction(35));
            LinearLayout.LayoutParams rrlp = new LinearLayout.LayoutParams(0, -2, 1f);
            rrlp.setMarginStart(dp(5));
            rotRow.addView(rotR, rrlp);

            LinearLayout.LayoutParams rrWrap = new LinearLayout.LayoutParams(-1, -2);
            rrWrap.bottomMargin = dp(7);
            rightDock.addView(rotRow, rrWrap);
        } else {
            final String[] names = {"Black", "Brown", "Caramel", "Honey", "Orange", "Blond"};
            final int[] colors = {0xff1f2937, 0xff7c4a2d, 0xffb47338, 0xffe5c158, 0xffea580c, 0xfffef08a};
            LinearLayout swRow = new LinearLayout(activity);
            swRow.setOrientation(LinearLayout.HORIZONTAL);
            for (int i = 0; i < colors.length; i++) {
                final int idx = i;
                boolean sel = (salonSwatchIdx == i);
                TextView chip = txt(names[i], 9.5f, (i >= 3) ? 0xff1c1917 : 0xfff8fafc, true);
                chip.setGravity(Gravity.CENTER);
                chip.setSingleLine(true);
                chip.setPadding(dp(3), dp(6), dp(3), dp(6));
                chip.setBackground(boxBg(colors[i], sel ? 0xffffffff : 0xff78350f, sel ? 2 : 1, 10));
                chip.setOnClickListener(v -> {
                    int prev = salonSwatchIdx;
                    salonSwatchIdx = idx;
                    if (idx < prev) PokeZCompanion.nativeUiAction(66);
                    else if (idx > prev) PokeZCompanion.nativeUiAction(67);
                    renderTownMapOverlay();
                });
                LinearLayout.LayoutParams chLp = new LinearLayout.LayoutParams(0, -2, 1f);
                if (i > 0) chLp.setMarginStart(dp(4));
                swRow.addView(chip, chLp);
            }
            LinearLayout.LayoutParams swWrap = new LinearLayout.LayoutParams(-1, -2);
            swWrap.bottomMargin = dp(7);
            rightDock.addView(swRow, swWrap);
        }

        LinearLayout actRow = new LinearLayout(activity);
        actRow.setOrientation(LinearLayout.HORIZONTAL);
        TextView confirmBtn = txt(isColor ? "✓ CONFIRM STYLE (A)" : "✓ APPLY CUT (A)", 11.5f, 0xffffffff, true);
        confirmBtn.setGravity(Gravity.CENTER);
        confirmBtn.setPadding(dp(8), dp(8), dp(8), dp(8));
        confirmBtn.setBackground(PokeZTheme.battleGlossCmd(activity, 0xff22c55e, 0xff15803d, 0xff14532d, 0xff86efac, 8));
        confirmBtn.setOnClickListener(v -> PokeZCompanion.nativeUiAction(30));
        actRow.addView(confirmBtn, new LinearLayout.LayoutParams(0, -2, 1.3f));

        TextView backBtn = txt("BACK (B)", 11.5f, 0xffe2e8f0, true);
        backBtn.setGravity(Gravity.CENTER);
        backBtn.setPadding(dp(6), dp(8), dp(6), dp(8));
        backBtn.setBackground(PokeZTheme.glossButton(activity, 0xff2563eb, 0xff1d4ed8, 0xff93c5fd, 8));
        backBtn.setOnClickListener(v -> PokeZCompanion.nativeUiAction(31));
        LinearLayout.LayoutParams blp = new LinearLayout.LayoutParams(0, -2, 0.7f);
        blp.setMarginStart(dp(6));
        actRow.addView(backBtn, blp);
        rightDock.addView(actRow, new LinearLayout.LayoutParams(-1, -2));

        townMapRightRoot.addView(rightDock, new LinearLayout.LayoutParams(-1, -1));
        townMapRingView.setDualWindowFrame(botRect, topRect, bgColor, accentColor, panelTop, null);
        townMapRingView.setDualTopOverlay(PokeZTheme.optionalResBitmap(activity, "studio_mirror_frame"));
        townMapRingView.setVisibility(View.VISIBLE);
        townMapTopRoot.setVisibility(View.VISIBLE);
        townMapRightRoot.setVisibility(View.VISIBLE);
        townMapBottomRoot.setVisibility(View.GONE);
        syncWindowBounds(townMapRingView, 0, 0, screenW, screenH, false);
        syncWindowBounds(townMapTopRoot, 0, 0, screenW, topH, true);
        syncWindowBounds(townMapRightRoot, dockX, dockY, dockW, dockH, true);
        syncWindowBounds(townMapBottomRoot, 0, 0, 1, 1, false);
    }

    /** Screens 15 & 16: Pokémon-Amie Preview (masked Overworld) & Playroom/Minigames Overlay. */
    private void renderAmieOverlay(
            int mapX, int mapY, int mapW, int mapH, int screenW, int screenH) {
        JSONObject mon = selectedPartyMon();
        String titleName = "Pokémon-Amie";
        int affHearts = 0, fullPips = 0, enjoyPips = 0;
        if (mon != null) {
            int sp = mon.optInt("species", 0);
            JSONObject spObj = speciesById.get(sp);
            String spName = spObj != null ? spObj.optString("name", "#" + sp) : ("#" + sp);
            String nick = mon.optString("nickname", spName);
            titleName = nick.isEmpty() ? spName : nick;
            int aff = mon.optInt("affection", 0);
            int full = mon.optInt("fullness", 0);
            int enjoy = mon.optInt("enjoyment", 0);
            affHearts = aff >= 255 ? 5 : aff >= 150 ? 4 : aff >= 100 ? 3 : aff >= 50 ? 2 : aff >= 1 ? 1 : 0;
            fullPips = Math.min(5, (full + 40) / 51);
            enjoyPips = Math.min(5, (enjoy + 40) / 51);
        }

        if (uiRawOverworld && mapW > 0 && mapH > 0) {
            townMapRightRoot.setVisibility(View.GONE);
            syncWindowBounds(townMapRightRoot, 0, 0, 1, 1, false);

            if (uiAmieSwitchScreen) {
                townMapRingView.setFrameOverlay(null, 1.0f, 0, null);
                townMapRingView.setVisibility(View.GONE);
                syncWindowBounds(townMapRingView, 0, 0, 1, 1, false);
                townMapTopRoot.setVisibility(View.GONE);
                syncWindowBounds(townMapTopRoot, 0, 0, 1, 1, false);
                townMapBottomRoot.setVisibility(View.GONE);
                syncWindowBounds(townMapBottomRoot, 0, 0, 1, 1, false);
                return;
            }

            Bitmap amieFrame = PokeZTheme.optionalResBitmap(activity, "frame_amie");
            if (amieFrame != null) {
                townMapRingView.setFrameOverlay(
                        amieFrame,
                        1.0f,
                        0xfffdf2f8,
                        new RectF(mapX, mapY, mapX + mapW, mapY + mapH));
                townMapRingView.setVisibility(View.VISIBLE);
                syncWindowBounds(townMapRingView, 0, 0, screenW, screenH, false);
            } else {
                townMapRingView.setFrameOverlay(null, 1.0f, 0, null);
                townMapRingView.setVisibility(View.GONE);
                syncWindowBounds(townMapRingView, 0, 0, 1, 1, false);
            }

            int topH = Math.max(dp(40), mapY + Math.round(mapH * 0.105f));
            int bottomY = Math.min(screenH - dp(42), mapY + Math.round(mapH * 0.885f));
            int bottomH = Math.max(1, screenH - bottomY);

            LinearLayout topBar = new LinearLayout(activity);
            topBar.setClickable(true);
            topBar.setOrientation(LinearLayout.HORIZONTAL);
            topBar.setGravity(Gravity.CENTER_VERTICAL);
            topBar.setPadding(dp(12), dp(4), dp(12), dp(4));
            topBar.setBackgroundColor(amieFrame != null ? Color.TRANSPARENT : 0xfffdf2f8);

            TextView exitBtn = txt("← Exit", 11, 0xffffffff, true);
            exitBtn.setPadding(dp(12), dp(5), dp(12), dp(5));
            exitBtn.setBackground(PokeZTheme.glossButton(activity, 0xff9f1239, 0xff881337, 0xfffda4af, 9));
            exitBtn.setOnClickListener(v -> PokeZCompanion.nativeUiAction(53));
            topBar.addView(exitBtn);

            StringBuilder hearts = new StringBuilder();
            for (int i = 0; i < 5; i++) hearts.append(i < affHearts ? "♥" : "♡");
            TextView titleTv = txt("♥ POKÉMON-AMIE  ·  " + titleName + "  (" + hearts + ")", 12.5f, 0xff831843, true);
            titleTv.setGravity(Gravity.CENTER);
            titleTv.setPadding(dp(10), dp(4), dp(10), dp(4));
            titleTv.setBackground(boxBg(0xeefff1f7, 0xffec4899, 1, 12));
            topBar.addView(new View(activity), new LinearLayout.LayoutParams(0, 1, 1f));
            topBar.addView(titleTv, new LinearLayout.LayoutParams(-2, -2));
            topBar.addView(new View(activity), new LinearLayout.LayoutParams(0, 1, 1f));

            TextView pssPill = txt("PSS", 11, 0xffffffff, true);
            pssPill.setPadding(dp(11), dp(5), dp(11), dp(5));
            pssPill.setBackground(PokeZTheme.glossButton(activity, 0xffd97706, 0xff92400e, 0xfffde68a, 9));
            pssPill.setOnClickListener(v -> PokeZCompanion.nativeUiAction(48));
            topBar.addView(pssPill);

            TextView stPill = txt("Super Training", 11, 0xffffffff, true);
            stPill.setPadding(dp(11), dp(5), dp(11), dp(5));
            stPill.setBackground(PokeZTheme.glossButton(activity, 0xff2563eb, 0xff1d4ed8, 0xff93c5fd, 9));
            PokeZTheme.setLeftIcon(activity, stPill, PokeZTheme.ICON_SUPER_TRAINING, 14, 5);
            stPill.setOnClickListener(v -> PokeZCompanion.nativeUiAction(50));
            LinearLayout.LayoutParams stp = new LinearLayout.LayoutParams(-2, -2);
            stp.setMarginStart(dp(6));
            topBar.addView(stPill, stp);
            townMapTopRoot.addView(topBar, new LinearLayout.LayoutParams(-1, -1));

            LinearLayout bottomRow = new LinearLayout(activity);
            bottomRow.setClickable(true);
            bottomRow.setOrientation(LinearLayout.HORIZONTAL);
            bottomRow.setGravity(Gravity.CENTER_VERTICAL);
            bottomRow.setPadding(dp(12), dp(6), dp(12), dp(6));
            bottomRow.setBackgroundColor(amieFrame != null ? Color.TRANSPARENT : 0xfffdf2f8);

            TextView hintTv = txt("Tap Pokémon above to play, feed, or swap.", 10.5f, 0xff831843, true);
            hintTv.setSingleLine(true);
            hintTv.setEllipsize(TextUtils.TruncateAt.END);
            hintTv.setPadding(dp(10), dp(6), dp(10), dp(6));
            hintTv.setBackground(boxBg(0xeefff1f7, 0xfff472b6, 1, 10));
            bottomRow.addView(hintTv, new LinearLayout.LayoutParams(0, -2, 1f));

            TextView pssJump = txt("PSS", 11, 0xffffffff, true);
            pssJump.setGravity(Gravity.CENTER);
            pssJump.setPadding(dp(11), dp(7), dp(11), dp(7));
            pssJump.setBackground(PokeZTheme.glossButton(activity, 0xffd97706, 0xff92400e, 0xfffde68a, 10));
            pssJump.setOnClickListener(v -> PokeZCompanion.nativeUiAction(48));
            LinearLayout.LayoutParams pjp = new LinearLayout.LayoutParams(-2, -2);
            pjp.setMarginStart(dp(8));
            bottomRow.addView(pssJump, pjp);

            TextView stJump = txt("⚽ Super Training", 11, 0xffffffff, true);
            stJump.setGravity(Gravity.CENTER);
            stJump.setPadding(dp(11), dp(7), dp(11), dp(7));
            stJump.setBackground(PokeZTheme.glossButton(activity, 0xff2563eb, 0xff1d4ed8, 0xff93c5fd, 10));
            stJump.setOnClickListener(v -> PokeZCompanion.nativeUiAction(50));
            LinearLayout.LayoutParams sjp = new LinearLayout.LayoutParams(-2, -2);
            sjp.setMarginStart(dp(6));
            bottomRow.addView(stJump, sjp);
            townMapBottomRoot.addView(bottomRow, new LinearLayout.LayoutParams(-1, -1));

            townMapTopRoot.setVisibility(View.VISIBLE);
            townMapBottomRoot.setVisibility(View.VISIBLE);
            syncWindowBounds(townMapTopRoot, 0, 0, screenW, topH, true);
            syncWindowBounds(townMapBottomRoot, 0, bottomY, screenW, bottomH, true);
            return;
        }

        townMapRingView.setFrameOverlay(null, 1.0f, 0, null);

        // 1) Playroom / Minigames Optional Pastel Status Card (docked beside right rail when toggled on)
        int cardW = dp(208);
        int cardH = dp(104);
        int railW = dp(82);
        int railH = dp(236);
        int railTop = Math.max(dp(12), (screenH - railH) / 2);

        if (amieShowStats) {
            LinearLayout statusCard = new LinearLayout(activity);
            statusCard.setOrientation(LinearLayout.VERTICAL);
            statusCard.setBackground(PokeZTheme.glassPanel(activity, 0xf2fff1f7, 0xf2fce7f3, 0xfff472b6, 1, 12));
            statusCard.setPadding(dp(11), dp(8), dp(11), dp(8));
            statusCard.setOnClickListener(v -> {
                JSONArray party = lastLiveObj != null ? lastLiveObj.optJSONArray("party") : null;
                if (party != null && party.length() > 1) {
                    sheet3PartySlot = (sheet3PartySlot + 1) % party.length();
                    renderTownMapOverlay();
                }
            });

            statusCard.addView(txt("♥ " + titleName + " (tap slot)", 11.5f, 0xff831843, true));
            statusCard.addView(amieMeterRow("Affection", affHearts, "♥", 0xffec4899));
            statusCard.addView(amieMeterRow("Fullness", fullPips, "●", 0xfff97316));
            statusCard.addView(amieMeterRow("Enjoyment", enjoyPips, "♪", 0xfff43f5e));
            townMapTopRoot.addView(statusCard, new LinearLayout.LayoutParams(-1, -1));
            townMapTopRoot.setVisibility(View.VISIBLE);
            int cardX = Math.max(dp(10), screenW - railW - cardW - dp(14));
            int cardY = Math.max(dp(12), (screenH - cardH) / 2);
            syncWindowBounds(townMapTopRoot, cardX, cardY, cardW, cardH, true);
        } else {
            townMapTopRoot.setVisibility(View.GONE);
            syncWindowBounds(townMapTopRoot, 0, 0, 1, 1, false);
        }

        // 2) Right Floating Pastel Action Rail
        LinearLayout rail = new LinearLayout(activity);
        rail.setOrientation(LinearLayout.VERTICAL);
        rail.setGravity(Gravity.CENTER_HORIZONTAL);
        rail.setPadding(dp(6), dp(8), dp(6), dp(8));
        rail.setBackground(PokeZTheme.glassPanel(activity, 0xeefdf2f8, 0xeefce7f3, 0xfff472b6, 1, 14));

        rail.addView(amieRailPill(uiAmieStitched ? "1-Screen" : "Stitched",
                uiAmieStitched ? 0xffec4899 : 0xffbe185d, () -> PokeZCompanion.nativeUiAction(56)));
        rail.addView(amieRailPill(amieShowStats ? "Hide ♥" : "♥ Stats",
                amieShowStats ? 0xffbe185d : 0xffdb2777, () -> {
                    amieShowStats = !amieShowStats;
                    renderTownMapOverlay();
                }));
        rail.addView(amieRailPill("PSS", 0xffd97706, () -> PokeZCompanion.nativeUiAction(48)));
        rail.addView(amieRailPill("⚽ ST", 0xff2563eb, () -> PokeZCompanion.nativeUiAction(50)));
        rail.addView(amieRailPill("✕ Exit", 0xff9f1239, () -> PokeZCompanion.nativeUiAction(53)));
        townMapRightRoot.addView(rail, new LinearLayout.LayoutParams(-1, -1));

        townMapRightRoot.setVisibility(View.VISIBLE);
        townMapBottomRoot.setVisibility(View.GONE);
        townMapRingView.setVisibility(View.GONE);

        syncWindowBounds(townMapRightRoot, screenW - railW - dp(8), railTop, railW, railH, true);
        syncWindowBounds(townMapBottomRoot, 0, 0, 1, 1, false);
        syncWindowBounds(townMapRingView, 0, 0, 1, 1, false);
    }

    private LinearLayout amieMeterRow(String label, int filled, String symbol, int fillColor) {
        LinearLayout row = new LinearLayout(activity);
        row.setOrientation(LinearLayout.HORIZONTAL);
        row.setGravity(Gravity.CENTER_VERTICAL);
        row.setPadding(0, dp(3), 0, 0);
        TextView lbl = txt(label, 10.5f, 0xff500724, true);
        row.addView(lbl, new LinearLayout.LayoutParams(dp(74), -2));
        for (int i = 0; i < 5; i++) {
            TextView pip = txt(symbol, 12, i < filled ? fillColor : 0x559d174d, true);
            pip.setPadding(dp(2), 0, dp(2), 0);
            row.addView(pip);
        }
        return row;
    }

    private TextView amieRailPill(String label, int bgColor, Runnable onTap) {
        TextView btn = txt(label, 10.5f, 0xffffffff, true);
        btn.setGravity(Gravity.CENTER);
        btn.setPadding(dp(4), dp(9), dp(4), dp(9));
        btn.setBackground(PokeZTheme.glossButton(activity, bgColor, bgColor, 0xfffbcfe8, 10));
        btn.setOnClickListener(v -> onTap.run());
        LinearLayout.LayoutParams lp = new LinearLayout.LayoutParams(-1, 0, 1f);
        lp.topMargin = dp(4);
        btn.setLayoutParams(lp);
        return btn;
    }

    /** Screens 13 & 14: Offline PSS (Local NPCs, O-Powers & Holo Caster) Zero-Overlap Split. */
    private void renderPssOfflineOverlay(
            int mapX, int mapY, int mapW, int mapH, int screenW, int screenH) {
        int topH = Math.max(dp(40), mapY);
        int rightX = mapX + mapW;
        int rightW = Math.max(1, screenW - rightX);
        int rightH = Math.max(1, screenH - topH);
        int bottomY = mapY + mapH;
        int bottomW = Math.max(1, rightX);
        int bottomH = Math.max(1, screenH - bottomY);

        LinearLayout topBar = new LinearLayout(activity);
        topBar.setClickable(true);
        topBar.setOrientation(LinearLayout.HORIZONTAL);
        topBar.setGravity(Gravity.CENTER_VERTICAL);
        topBar.setPadding(dp(12), dp(4), dp(12), dp(4));
        topBar.setBackground(PokeZTheme.glassPanel(activity, 0xff1b160a, 0xff100d06, 0x99f59e0b, 1, 0));

        TextView exitBtn = txt("← Exit", 11, 0xfffef3c7, true);
        exitBtn.setPadding(dp(12), dp(6), dp(12), dp(6));
        exitBtn.setBackground(boxBg(0xff451a03, 0xfff59e0b, 1, 9));
        exitBtn.setOnClickListener(v -> PokeZCompanion.nativeUiAction(53));
        topBar.addView(exitBtn);

        TextView titleTv = txt("OFFLINE PSS  ·  KALOS NPC & LOCAL HUB", 14.5f, 0xfffef3c7, true);
        titleTv.setGravity(Gravity.CENTER);
        topBar.addView(titleTv, new LinearLayout.LayoutParams(0, -2, 1f));

        TextView amieJumpTop = txt("Amie", 11.5f, 0xfffbcfe8, true);
        amieJumpTop.setPadding(dp(11), dp(6), dp(11), dp(6));
        amieJumpTop.setBackground(boxBg(0xff500724, 0xfff472b6, 1, 9));
        PokeZTheme.setLeftIcon(activity, amieJumpTop, PokeZTheme.ICON_AMIE, 14, 5);
        amieJumpTop.setOnClickListener(v -> PokeZCompanion.nativeUiAction(49));
        topBar.addView(amieJumpTop);

        TextView stJumpTop = txt("ST", 11.5f, 0xffbae6fd, true);
        stJumpTop.setPadding(dp(11), dp(6), dp(11), dp(6));
        stJumpTop.setBackground(boxBg(0xff162642, 0xff38bdf8, 1, 9));
        PokeZTheme.setLeftIcon(activity, stJumpTop, PokeZTheme.ICON_SUPER_TRAINING, 14, 5);
        stJumpTop.setOnClickListener(v -> PokeZCompanion.nativeUiAction(50));
        LinearLayout.LayoutParams sttlp = new LinearLayout.LayoutParams(-2, -2);
        sttlp.setMarginStart(dp(6));
        topBar.addView(stJumpTop, sttlp);
        townMapTopRoot.addView(topBar, new LinearLayout.LayoutParams(-1, -1));

        LinearLayout rightCol = new LinearLayout(activity);
        rightCol.setClickable(true);
        rightCol.setOrientation(LinearLayout.VERTICAL);
        rightCol.setPadding(dp(14), dp(12), dp(14), dp(12));
        rightCol.setBackground(PokeZTheme.glassPanel(activity, 0xfff8de8b, 0xffedc35a, 0xffb45309, 1, 0));

        LinearLayout hdr = new LinearLayout(activity);
        hdr.setOrientation(LinearLayout.HORIZONTAL);
        hdr.setGravity(Gravity.CENTER_VERTICAL);
        hdr.addView(txt("OFFLINE SHORTCUTS", 14, 0xff3b1d06, true), new LinearLayout.LayoutParams(0, -2, 1f));
        TextView offTag = txt("OFFLINE", 9.5f, 0xffffffff, true);
        offTag.setPadding(dp(8), dp(3), dp(8), dp(3));
        offTag.setBackground(boxBg(0xff15803d, 0xff86efac, 1, 8));
        hdr.addView(offTag);
        LinearLayout.LayoutParams hdrLp = new LinearLayout.LayoutParams(-1, -2);
        hdrLp.bottomMargin = dp(10);
        rightCol.addView(hdr, hdrLp);

        LinearLayout gridCol = new LinearLayout(activity);
        gridCol.setOrientation(LinearLayout.VERTICAL);

        LinearLayout row1 = new LinearLayout(activity);
        row1.setOrientation(LinearLayout.HORIZONTAL);
        LinearLayout.LayoutParams t11 = new LinearLayout.LayoutParams(0, -1, 1f);
        t11.setMarginEnd(dp(10));
        row1.addView(pssShortcutTile("O-POWERS", "Self Buffs", "pss_icon_opowers", "⚡", 61), t11);
        row1.addView(pssShortcutTile("HOLO CASTER", "Kalos News", "pss_icon_holocaster", "📡", 62),
                new LinearLayout.LayoutParams(0, -1, 1f));
        LinearLayout.LayoutParams r1Lp = new LinearLayout.LayoutParams(-1, 0, 1f);
        r1Lp.bottomMargin = dp(10);
        gridCol.addView(row1, r1Lp);

        LinearLayout row2 = new LinearLayout(activity);
        row2.setOrientation(LinearLayout.HORIZONTAL);
        LinearLayout.LayoutParams t21 = new LinearLayout.LayoutParams(0, -1, 1f);
        t21.setMarginEnd(dp(10));
        row2.addView(pssShortcutTile("PROFILE", "Avatar & PR Video", "pss_icon_profile", "🪪", 63), t21);
        row2.addView(pssShortcutTile("PSS SETTINGS", "Privacy & Options", "pss_icon_settings", "⚙", 64),
                new LinearLayout.LayoutParams(0, -1, 1f));
        gridCol.addView(row2, new LinearLayout.LayoutParams(-1, 0, 1f));

        rightCol.addView(gridCol, new LinearLayout.LayoutParams(-1, 0, 1f));

        LinearLayout footerRow = new LinearLayout(activity);
        footerRow.setOrientation(LinearLayout.HORIZONTAL);
        footerRow.setGravity(Gravity.CENTER_VERTICAL);
        LinearLayout.LayoutParams fLp = new LinearLayout.LayoutParams(-1, -2);
        fLp.topMargin = dp(10);
        if (uiPssSubscreen || !uiRawOverworld) {
            TextView backPssBtn = txt("↩ Return to PSS", 11.5f, 0xffffffff, true);
            backPssBtn.setGravity(Gravity.CENTER);
            backPssBtn.setPadding(dp(8), dp(10), dp(8), dp(10));
            backPssBtn.setBackground(PokeZTheme.glossButton(activity, 0xff92400e, 0xff78350f, 0xfffde68a, 10));
            backPssBtn.setOnClickListener(v -> PokeZCompanion.nativeUiAction(65));
            LinearLayout.LayoutParams bLp = new LinearLayout.LayoutParams(0, -2, 1f);
            bLp.setMarginEnd(dp(8));
            footerRow.addView(backPssBtn, bLp);

            TextView fullMenuBtn = txt("✦ PSS Menu", 11.5f, 0xffffffff, true);
            fullMenuBtn.setGravity(Gravity.CENTER);
            fullMenuBtn.setPadding(dp(8), dp(10), dp(8), dp(10));
            fullMenuBtn.setBackground(PokeZTheme.glossButton(activity, 0xffd97706, 0xffb45309, 0xfffef3c7, 10));
            fullMenuBtn.setOnClickListener(v -> PokeZCompanion.nativeUiAction(60));
            footerRow.addView(fullMenuBtn, new LinearLayout.LayoutParams(0, -2, 1f));
        } else {
            TextView pssMenuBtn = txt("✦  OPEN FULL PSS MENU", 12, 0xffffffff, true);
            pssMenuBtn.setGravity(Gravity.CENTER);
            pssMenuBtn.setPadding(dp(10), dp(10), dp(10), dp(10));
            pssMenuBtn.setBackground(PokeZTheme.glossButton(activity, 0xffd97706, 0xff92400e, 0xfffef3c7, 10));
            pssMenuBtn.setOnClickListener(v -> PokeZCompanion.nativeUiAction(60));
            footerRow.addView(pssMenuBtn, new LinearLayout.LayoutParams(-1, -2));
        }
        rightCol.addView(footerRow, fLp);
        townMapRightRoot.addView(rightCol, new LinearLayout.LayoutParams(-1, -1));

        LinearLayout bottomRow = new LinearLayout(activity);
        bottomRow.setClickable(true);
        bottomRow.setOrientation(LinearLayout.HORIZONTAL);
        bottomRow.setGravity(Gravity.CENTER_VERTICAL);
        bottomRow.setPadding(dp(10), dp(8), dp(10), dp(8));
        bottomRow.setBackground(PokeZTheme.glassPanel(activity, 0xff1b160a, 0xff100d06, 0x88f59e0b, 1, 0));

        LinearLayout amieCard = new LinearLayout(activity);
        amieCard.setClickable(true);
        amieCard.setOrientation(LinearLayout.HORIZONTAL);
        amieCard.setGravity(Gravity.CENTER_VERTICAL);
        amieCard.setPadding(dp(16), dp(10), dp(16), dp(10));
        amieCard.setBackground(PokeZTheme.battleGlossCmd(activity, 0xfff472b6, 0xffdb2777, 0xff9d174d, 0xfffbcfe8, 12));
        ImageView amieIc = PokeZTheme.iconView(activity, PokeZTheme.ICON_AMIE, 40, 0xffffffff);
        LinearLayout.LayoutParams aicLp = (LinearLayout.LayoutParams) amieIc.getLayoutParams();
        aicLp.setMarginEnd(dp(12));
        amieCard.addView(amieIc, aicLp);
        LinearLayout aTxt = new LinearLayout(activity);
        aTxt.setOrientation(LinearLayout.VERTICAL);
        aTxt.addView(txt("Pokémon-Amie", 15.5f, 0xffffffff, true));
        aTxt.addView(txt("Pet, feed Poké Puffs & play minigames", 11.5f, 0xfffce7f3, false));
        amieCard.addView(aTxt, new LinearLayout.LayoutParams(0, -2, 1f));
        amieCard.setOnClickListener(v -> PokeZCompanion.nativeUiAction(49));
        bottomRow.addView(amieCard, new LinearLayout.LayoutParams(0, -1, 1f));

        LinearLayout stCard = new LinearLayout(activity);
        stCard.setClickable(true);
        stCard.setOrientation(LinearLayout.HORIZONTAL);
        stCard.setGravity(Gravity.CENTER_VERTICAL);
        stCard.setPadding(dp(16), dp(10), dp(16), dp(10));
        stCard.setBackground(PokeZTheme.battleGlossCmd(activity, 0xff38bdf8, 0xff2563eb, 0xff1d4ed8, 0xffbae6fd, 12));
        ImageView stIc = PokeZTheme.iconView(activity, PokeZTheme.ICON_SUPER_TRAINING, 40, 0xffffffff);
        LinearLayout.LayoutParams sicLp = (LinearLayout.LayoutParams) stIc.getLayoutParams();
        sicLp.setMarginEnd(dp(12));
        stCard.addView(stIc, sicLp);
        LinearLayout sTxt = new LinearLayout(activity);
        sTxt.setOrientation(LinearLayout.VERTICAL);
        sTxt.addView(txt("Super Training", 15.5f, 0xffffffff, true));
        sTxt.addView(txt("Core punching bags, EV radar & regimens", 11.5f, 0xffdbeafe, false));
        stCard.addView(sTxt, new LinearLayout.LayoutParams(0, -2, 1f));
        stCard.setOnClickListener(v -> PokeZCompanion.nativeUiAction(50));
        LinearLayout.LayoutParams stlp = new LinearLayout.LayoutParams(0, -1, 1f);
        stlp.setMarginStart(dp(10));
        bottomRow.addView(stCard, stlp);
        townMapBottomRoot.addView(bottomRow, new LinearLayout.LayoutParams(-1, -1));

        Bitmap pssFrame = (uiRawOverworld && !uiPssSubscreen)
                ? PokeZTheme.optionalResBitmap(activity, "frame_pss")
                : null;
        townMapTopRoot.setVisibility(View.VISIBLE);
        townMapRightRoot.setVisibility(View.VISIBLE);
        townMapBottomRoot.setVisibility(View.VISIBLE);
        if (pssFrame != null) {
            townMapRingView.setFrameOverlay(pssFrame, 1.0f, 0, null);
            townMapRingView.setVisibility(View.VISIBLE);
            syncWindowBounds(townMapRingView, mapX, mapY, mapW, mapH, false);
        } else {
            townMapRingView.setFrameOverlay(null, 1.0f, 0, null);
            townMapRingView.setVisibility(View.GONE);
            syncWindowBounds(townMapRingView, 0, 0, 1, 1, false);
        }
        syncWindowBounds(townMapTopRoot, 0, 0, screenW, topH, true);
        syncWindowBounds(townMapRightRoot, rightX, topH, rightW, rightH, true);
        syncWindowBounds(townMapBottomRoot, 0, bottomY, bottomW, bottomH, true);
    }

    private LinearLayout pssShortcutTile(
            String title, String subtitle, String iconRes, String fallbackEmoji, int actionCode) {
        LinearLayout card = new LinearLayout(activity);
        card.setClickable(true);
        card.setOrientation(LinearLayout.VERTICAL);
        card.setGravity(Gravity.CENTER);
        card.setPadding(dp(8), dp(10), dp(8), dp(10));
        card.setBackground(PokeZTheme.glassPanel(activity, 0xfffffdf7, 0xfffef3c7, 0xffd97706, 2, 14));
        card.setOnClickListener(v -> PokeZCompanion.nativeUiAction(actionCode));

        Bitmap bmp = PokeZTheme.optionalResBitmap(activity, iconRes);
        if (bmp != null) {
            ImageView iv = new ImageView(activity);
            iv.setImageBitmap(bmp);
            iv.setScaleType(ImageView.ScaleType.FIT_CENTER);
            LinearLayout.LayoutParams ivLp = new LinearLayout.LayoutParams(-1, 0, 1f);
            ivLp.bottomMargin = dp(6);
            card.addView(iv, ivLp);
        } else {
            TextView em = txt(fallbackEmoji, 26, 0xffb45309, true);
            em.setGravity(Gravity.CENTER);
            LinearLayout.LayoutParams emLp = new LinearLayout.LayoutParams(-1, 0, 1f);
            emLp.bottomMargin = dp(4);
            card.addView(em, emLp);
        }

        TextView titleTv = txt(title, 13, 0xff291807, true);
        titleTv.setGravity(Gravity.CENTER);
        titleTv.setSingleLine(true);
        titleTv.setEllipsize(TextUtils.TruncateAt.END);
        card.addView(titleTv);

        TextView subTv = txt(subtitle, 9.5f, 0xff78350f, false);
        subTv.setGravity(Gravity.CENTER);
        subTv.setSingleLine(true);
        subTv.setPadding(0, dp(2), 0, 0);
        card.addView(subTv);
        return card;
    }

    /** Screens 11, 12, 41 & 42: Poké Mart Sell Item, Boutique Wardrobe, Berry Fields & Juice Shoppe. */
    private void renderDualBottomPrimaryOverlay(
            boolean isWardrobe, int mapX, int mapY, int mapW, int mapH, int screenW, int screenH) {
        int zid = lastLiveObj != null ? lastLiveObj.optInt("zone_id", -1) : -1;
        String zName = zid >= 0 ? zoneNames.get(zid) : "";
        String zl = zName != null ? zName.toLowerCase(Locale.ROOT) : "";
        boolean isBerryFields = !isWardrobe && (zl.contains("berry field") || zl.contains("route 7"));
        boolean isJuiceShoppe = !isWardrobe && zl.contains("juice");

        boolean isSellItem = !isWardrobe && !isBerryFields && !isJuiceShoppe;
        int bgColor = isWardrobe ? 0xff28111b : (isBerryFields ? 0xff071d12 : (isJuiceShoppe ? 0xff10182b : 0xff261206));
        int panelTop = isWardrobe ? 0xff5b2034 : (isBerryFields ? 0xff14532d : (isJuiceShoppe ? 0xff1f3557 : 0xff6e3512));
        int panelBot = isWardrobe ? 0xff3d1423 : (isBerryFields ? 0xff092b18 : (isJuiceShoppe ? 0xff112038 : 0xff431e09));
        int accentColor = isWardrobe ? 0xfff59e0b : (isBerryFields ? 0xff4ade80 : (isJuiceShoppe ? 0xfff59e0b : 0xfff59e0b));
        String screenTitle = isWardrobe ? "BOUTIQUE  ·  WARDROBE & FITTING"
                : isBerryFields ? "BERRY FIELDS  ·  Route 7"
                : isJuiceShoppe ? "JUICE SHOPPE  ·  Autumnal Avenue"
                : "POKÉ MART  ·  SELL ITEM";
        String topFrameTitle = isWardrobe ? "FITTING PREVIEW (TOP SCREEN)"
                : isBerryFields ? "3D BERRY PLOT (5:3 TOP SCREEN)"
                : isJuiceShoppe ? "BLEND PREVIEW (5:3 TOP SCREEN)"
                : "TOP SCREEN INFO";
        int money = lastLiveObj != null ? Math.max(0, lastLiveObj.optInt("money", 0)) : 0;
        String moneyText = (isWardrobe ? "Money: ₽" : "Wallet: ₽") + String.format(Locale.US, "%,d", money);

        if (uiDualPreviewExpanded) {
            LinearLayout topBar = new LinearLayout(activity);
            topBar.setClickable(true);
            topBar.setOrientation(LinearLayout.HORIZONTAL);
            topBar.setGravity(Gravity.CENTER_VERTICAL);
            topBar.setPadding(dp(12), dp(4), dp(12), dp(4));
            topBar.setBackground(PokeZTheme.glassPanel(activity, panelTop, panelBot, accentColor, 1, 0));

            TextView backSplit = txt("← Back to Controls", 11, 0xffffffff, true);
            backSplit.setPadding(dp(11), dp(6), dp(11), dp(6));
            backSplit.setBackground(PokeZTheme.glossButton(activity, 0xff2563eb, 0xff1d4ed8, 0xff93c5fd, 9));
            backSplit.setOnClickListener(v -> PokeZCompanion.nativeUiAction(70));
            topBar.addView(backSplit);

            TextView titleTv = txt(screenTitle, 13.5f, isWardrobe ? 0xfffef3c7 : 0xfff8fafc, true);
            titleTv.setGravity(Gravity.CENTER);
            topBar.addView(titleTv, new LinearLayout.LayoutParams(0, -2, 1f));

            if (isBerryFields) {
                topBar.addView(badge("NATIVE 5:3", 0xff15803d));
            } else {
                if (isJuiceShoppe) topBar.addView(badge("2-BERRY BLENDER", 0xffb45309));
                TextView moneyPill = txt(moneyText, 11.5f, 0xfffef08a, true);
                moneyPill.setPadding(dp(10), dp(5), dp(10), dp(5));
                moneyPill.setBackground(boxBg(isWardrobe ? 0xff451a03 : 0xff1e293b, 0xfff59e0b, 1, 9));
                topBar.addView(moneyPill);
            }

            String expOkLbl = isWardrobe ? "TRY ON (A)"
                    : isBerryFields ? "WATER / PLANT (A)"
                    : isJuiceShoppe ? "BLEND JUICE (A)"
                    : "SELL (A)";
            TextView okBtn = txt(expOkLbl, 11, 0xffffffff, true);
            okBtn.setPadding(dp(10), dp(6), dp(10), dp(6));
            okBtn.setBackground(PokeZTheme.battleGlossCmd(activity,
                    isWardrobe ? 0xff0284c7 : 0xff22c55e,
                    isWardrobe ? 0xff0369a1 : 0xff15803d,
                    0xff0f172a,
                    isWardrobe ? 0xff7dd3fc : 0xff86efac, 9));
            okBtn.setOnClickListener(v -> PokeZCompanion.nativeUiAction(30));
            LinearLayout.LayoutParams olp = new LinearLayout.LayoutParams(-2, -2);
            olp.setMarginStart(dp(8));
            topBar.addView(okBtn, olp);

            TextView cancelBtn = txt("BACK (B)", 11, 0xffe2e8f0, true);
            cancelBtn.setPadding(dp(10), dp(6), dp(10), dp(6));
            cancelBtn.setBackground(boxBg(0xff1e293b, 0xff64748b, 1, 9));
            cancelBtn.setOnClickListener(v -> PokeZCompanion.nativeUiAction(31));
            LinearLayout.LayoutParams clp = new LinearLayout.LayoutParams(-2, -2);
            clp.setMarginStart(dp(6));
            topBar.addView(cancelBtn, clp);

            townMapTopRoot.addView(topBar, new LinearLayout.LayoutParams(-1, -1));
            townMapTopRoot.setVisibility(View.VISIBLE);
            townMapRightRoot.setVisibility(View.GONE);
            townMapBottomRoot.setVisibility(View.GONE);
            townMapRingView.setDualWindowFrame(null, null, 0, 0, 0, null);
            townMapRingView.setVisibility(View.GONE);
            syncWindowBounds(townMapTopRoot, 0, 0, screenW, dp(42), true);
            syncWindowBounds(townMapRightRoot, 0, 0, 1, 1, false);
            syncWindowBounds(townMapBottomRoot, 0, 0, 1, 1, false);
            syncWindowBounds(townMapRingView, 0, 0, 1, 1, false);
            return;
        }

        if (mapW <= 0 || mapH <= 0) {
            hideAllSheet3Panels();
            return;
        }

        int topH = Math.max(dp(42), mapY - dp(4));
        int rightStart = mapX + mapW + dp(10);
        int rightW = Math.max(1, screenW - rightStart - dp(8));

        LinearLayout topBar = new LinearLayout(activity);
        topBar.setClickable(true);
        topBar.setOrientation(LinearLayout.HORIZONTAL);
        topBar.setGravity(Gravity.CENTER_VERTICAL);
        topBar.setPadding(dp(12), dp(4), dp(12), dp(4));
        topBar.setBackground(PokeZTheme.glassPanel(activity, panelTop, panelBot, accentColor, 1, 0));

        TextView backBtn = txt("← BACK (B)", 11.5f, isSellItem ? 0xfffef3c7 : 0xffe2e8f0, true);
        backBtn.setPadding(dp(11), dp(6), dp(11), dp(6));
        backBtn.setBackground(boxBg(isSellItem ? 0xff3d1c0a : 0xff1e293b,
                (isWardrobe || isSellItem) ? 0xfff59e0b : 0xff64748b, 1, 9));
        backBtn.setOnClickListener(v -> PokeZCompanion.nativeUiAction(31));
        topBar.addView(backBtn);

        if (isSellItem) {
            Bitmap bagBmp = PokeZTheme.optionalResBitmap(activity, "bag_satchel_kalos");
            if (bagBmp != null) {
                ImageView bagIv = new ImageView(activity);
                bagIv.setImageBitmap(bagBmp);
                bagIv.setScaleType(ImageView.ScaleType.FIT_CENTER);
                LinearLayout.LayoutParams blp = new LinearLayout.LayoutParams(dp(26), dp(26));
                blp.setMarginStart(dp(10));
                topBar.addView(bagIv, blp);
            }
        } else if (isWardrobe) {
            View hangerIv = PokeZTheme.iconView(activity, PokeZTheme.ICON_HANGER, 22, 0xfffef3c7);
            LinearLayout.LayoutParams hlp = new LinearLayout.LayoutParams(dp(24), dp(24));
            hlp.setMarginStart(dp(10));
            topBar.addView(hangerIv, hlp);
        }

        TextView titleTv = txt(screenTitle, 14.5f, (isWardrobe || isSellItem) ? 0xfffef3c7 : 0xfff8fafc, true);
        titleTv.setGravity(Gravity.CENTER);
        topBar.addView(titleTv, new LinearLayout.LayoutParams(0, -2, 1f));

        if (isBerryFields) {
            topBar.addView(badge("NATIVE 5:3", 0xff15803d));
        } else {
            if (isJuiceShoppe) topBar.addView(badge("2-BERRY BLENDER", 0xffb45309));
            TextView moneyPill = txt(moneyText, 12f, 0xfffef08a, true);
            moneyPill.setPadding(dp(10), dp(5), dp(10), dp(5));
            moneyPill.setBackground(boxBg(0xff451a03, 0xfff59e0b, 1, 9));
            topBar.addView(moneyPill);
        }

        String expLbl = isWardrobe ? "⤢ Zoom Mirror"
                : isBerryFields ? "⤢ Expand Plot"
                : isJuiceShoppe ? "⤢ Expand Blender"
                : "⤢ Expand Top";
        TextView expandBtn = txt(expLbl, 11.5f, 0xffffffff, true);
        expandBtn.setPadding(dp(11), dp(6), dp(11), dp(6));
        expandBtn.setBackground(PokeZTheme.battleGlossCmd(activity,
                isWardrobe ? 0xff9333ea : (isSellItem ? 0xffd97706 : 0xff0284c7),
                isWardrobe ? 0xff6b21a8 : (isSellItem ? 0xff92400e : 0xff0369a1),
                isSellItem ? 0xff451a03 : 0xff0f172a,
                (isWardrobe || isSellItem) ? 0xfffde68a : 0xff7dd3fc, 9));
        expandBtn.setOnClickListener(v -> PokeZCompanion.nativeUiAction(70));
        LinearLayout.LayoutParams elp = new LinearLayout.LayoutParams(-2, -2);
        elp.setMarginStart(dp(8));
        topBar.addView(expandBtn, elp);
        townMapTopRoot.addView(topBar, new LinearLayout.LayoutParams(-1, -1));

        RectF botRect = new RectF(mapX, mapY, mapX + mapW, mapY + mapH);
        RectF topRect;
        if (lastTopRect[2] > 0 && lastTopRect[3] > 0) {
            topRect = new RectF(lastTopRect[0], lastTopRect[1],
                    lastTopRect[0] + lastTopRect[2], lastTopRect[1] + lastTopRect[3]);
        } else {
            int fbW = Math.max(dp(140), rightW - dp(8));
            int fbH = Math.round(fbW * 0.60f);
            int fbY = topH + dp(28);
            topRect = new RectF(rightStart, fbY, rightStart + fbW, fbY + fbH);
        }

        int dockY = Math.min(screenH - dp(96), Math.round(topRect.bottom) + dp(8));
        int dockH = Math.max(1, screenH - dockY - dp(8));

        LinearLayout rightDock = new LinearLayout(activity);
        rightDock.setClickable(true);
        rightDock.setOrientation(LinearLayout.VERTICAL);
        rightDock.setPadding(dp(12), dp(12), dp(12), dp(12));
        rightDock.setBackground(PokeZTheme.glassPanel(activity, panelTop, panelBot, accentColor, 1, 14));

        if (isSellItem) {
            LinearLayout walletCard = new LinearLayout(activity);
            walletCard.setOrientation(LinearLayout.VERTICAL);
            walletCard.setGravity(Gravity.CENTER);
            walletCard.setPadding(dp(12), dp(12), dp(12), dp(12));
            walletCard.setBackground(PokeZTheme.glassPanel(activity, 0xff3b1907, 0xff281004, 0x99f59e0b, 1, 11));
            walletCard.addView(txt("TRAINER WALLET", 13f, 0xfffbbf24, true));
            TextView bigMoney = txt("₽" + String.format(Locale.US, "%,d", money), 24f, 0xfffef08a, true);
            bigMoney.setPadding(0, dp(4), 0, dp(5));
            walletCard.addView(bigMoney);
            TextView sellHint = txt("Select an item on the left satchel, adjust quantity below, then press SELL (A).",
                    14f, 0xfffde68a, false);
            sellHint.setGravity(Gravity.CENTER);
            sellHint.setLineSpacing(dp(3), 1f);
            walletCard.addView(sellHint);
            LinearLayout.LayoutParams wlp = new LinearLayout.LayoutParams(-1, 0, 1f);
            wlp.bottomMargin = dp(10);
            rightDock.addView(walletCard, wlp);

            TextView qHdr = txt("How many to sell?", 14f, 0xfffef3c7, true);
            qHdr.setGravity(Gravity.CENTER);
            LinearLayout.LayoutParams qLp = new LinearLayout.LayoutParams(-1, -2);
            qLp.bottomMargin = dp(8);
            rightDock.addView(qHdr, qLp);

            LinearLayout stepRow = new LinearLayout(activity);
            stepRow.setOrientation(LinearLayout.HORIZONTAL);
            stepRow.setGravity(Gravity.CENTER_VERTICAL);
            String[] sLabels = {"-10", "-1", "+1", "+10"};
            int[] sActs = {68, 67, 66, 69};
            for (int i = 0; i < 4; i++) {
                final int act = sActs[i];
                TextView sb = txt(sLabels[i], 15.5f, 0xffffffff, true);
                sb.setGravity(Gravity.CENTER);
                sb.setPadding(dp(4), dp(14), dp(4), dp(14));
                sb.setBackground(PokeZTheme.glossButton(activity, 0xffb45309, 0xff78350f, 0xfffde68a, 9));
                sb.setOnClickListener(v -> PokeZCompanion.nativeUiAction(act));
                LinearLayout.LayoutParams slp = new LinearLayout.LayoutParams(0, -2, 1f);
                if (i > 0) slp.setMarginStart(dp(6));
                stepRow.addView(sb, slp);
            }
            LinearLayout.LayoutParams srLp = new LinearLayout.LayoutParams(-1, -2);
            srLp.bottomMargin = dp(10);
            rightDock.addView(stepRow, srLp);

            TextView primaryBtn = txt("SELL  (A)", 16f, 0xffffffff, true);
            primaryBtn.setGravity(Gravity.CENTER);
            primaryBtn.setPadding(dp(12), dp(14), dp(12), dp(14));
            primaryBtn.setBackground(PokeZTheme.battleGlossCmd(activity, 0xff22c55e, 0xff15803d, 0xff14532d, 0xff86efac, 10));
            primaryBtn.setOnClickListener(v -> PokeZCompanion.nativeUiAction(30));
            LinearLayout.LayoutParams pLp = new LinearLayout.LayoutParams(-1, -2);
            pLp.bottomMargin = dp(8);
            rightDock.addView(primaryBtn, pLp);

            TextView cancelBtn = txt("CANCEL  (B)", 14.5f, 0xfffef3c7, true);
            cancelBtn.setGravity(Gravity.CENTER);
            cancelBtn.setPadding(dp(12), dp(12), dp(12), dp(12));
            cancelBtn.setBackground(PokeZTheme.glossButton(activity, 0xff57331d, 0xff381e0f, 0xfff59e0b, 10));
            cancelBtn.setOnClickListener(v -> PokeZCompanion.nativeUiAction(31));
            rightDock.addView(cancelBtn, new LinearLayout.LayoutParams(-1, -2));
        } else if (isBerryFields || isJuiceShoppe) {
            LinearLayout navRow = new LinearLayout(activity);
            navRow.setOrientation(LinearLayout.HORIZONTAL);
            navRow.setGravity(Gravity.CENTER_VERTICAL);
            String[] fLabels = {"▲ Prev", "▼ Next", "⤢ Zoom"};
            int[] fActs = {66, 67, 70};
            for (int i = 0; i < 3; i++) {
                final int act = fActs[i];
                TextView fb = txt(fLabels[i], 11.5f, 0xfff8fafc, true);
                fb.setGravity(Gravity.CENTER);
                fb.setPadding(dp(4), dp(8), dp(4), dp(8));
                fb.setBackground(PokeZTheme.glossButton(activity,
                        isBerryFields ? 0xff166534 : 0xff1e3a5f,
                        isBerryFields ? 0xff0d3b1f : 0xff132743, accentColor, 9));
                fb.setOnClickListener(v -> PokeZCompanion.nativeUiAction(act));
                LinearLayout.LayoutParams flp = new LinearLayout.LayoutParams(0, -2, 1f);
                if (i > 0) flp.setMarginStart(dp(6));
                navRow.addView(fb, flp);
            }
            LinearLayout.LayoutParams nrLp = new LinearLayout.LayoutParams(-1, -2);
            nrLp.bottomMargin = dp(10);
            rightDock.addView(navRow, nrLp);

            TextView primaryBtn = txt(isBerryFields ? "WATER / PLANT  (A)" : "BLEND JUICE  (A)", 13, 0xffffffff, true);
            primaryBtn.setGravity(Gravity.CENTER);
            primaryBtn.setPadding(dp(10), dp(11), dp(10), dp(11));
            primaryBtn.setBackground(PokeZTheme.battleGlossCmd(activity, 0xff22c55e, 0xff15803d, 0xff14532d, 0xff86efac, 10));
            primaryBtn.setOnClickListener(v -> PokeZCompanion.nativeUiAction(30));
            LinearLayout.LayoutParams pLp = new LinearLayout.LayoutParams(-1, -2);
            pLp.bottomMargin = dp(8);
            rightDock.addView(primaryBtn, pLp);

            TextView cancelBtn = txt("BACK  (B)", 12, 0xffe2e8f0, true);
            cancelBtn.setGravity(Gravity.CENTER);
            cancelBtn.setPadding(dp(10), dp(9), dp(10), dp(9));
            cancelBtn.setBackground(PokeZTheme.glossButton(activity, 0xff334155, 0xff1e293b, 0xff64748b, 10));
            cancelBtn.setOnClickListener(v -> PokeZCompanion.nativeUiAction(31));
            rightDock.addView(cancelBtn, new LinearLayout.LayoutParams(-1, -2));
        } else {
            LinearLayout boutiqueCard = new LinearLayout(activity);
            boutiqueCard.setOrientation(LinearLayout.VERTICAL);
            boutiqueCard.setGravity(Gravity.CENTER);
            boutiqueCard.setPadding(dp(12), dp(12), dp(12), dp(12));
            boutiqueCard.setBackground(PokeZTheme.glassPanel(activity, 0xff491526, 0xff2d0b16, 0x99f59e0b, 1, 11));
            boutiqueCard.addView(txt("KALOS BOUTIQUE FITTING", 13f, 0xfffbbf24, true));
            TextView bigMoney = txt("₽" + String.format(Locale.US, "%,d", money), 24f, 0xfffef08a, true);
            bigMoney.setPadding(0, dp(4), 0, dp(5));
            boutiqueCard.addView(bigMoney);
            TextView fitHint = txt("Select items on the left rack and check the fitting mirror above before trying on.",
                    14f, 0xfffde68a, false);
            fitHint.setGravity(Gravity.CENTER);
            fitHint.setLineSpacing(dp(3), 1f);
            boutiqueCard.addView(fitHint);
            LinearLayout.LayoutParams bclp = new LinearLayout.LayoutParams(-1, 0, 1f);
            bclp.bottomMargin = dp(10);
            rightDock.addView(boutiqueCard, bclp);

            LinearLayout navRow = new LinearLayout(activity);
            navRow.setOrientation(LinearLayout.HORIZONTAL);
            navRow.setGravity(Gravity.CENTER_VERTICAL);
            String[] wLabels = {"▲ Prev", "▼ Next", "⤢ Zoom"};
            int[] wActs = {66, 67, 70};
            for (int i = 0; i < 3; i++) {
                final int act = wActs[i];
                TextView wb = txt(wLabels[i], 14f, 0xfffef3c7, true);
                wb.setGravity(Gravity.CENTER);
                wb.setPadding(dp(4), dp(14), dp(4), dp(14));
                wb.setBackground(PokeZTheme.battleGlossCmd(activity, 0xff70243d, 0xff491526, 0xff2c0c17, 0xfff59e0b, 9));
                wb.setOnClickListener(v -> PokeZCompanion.nativeUiAction(act));
                LinearLayout.LayoutParams wlp = new LinearLayout.LayoutParams(0, -2, 1f);
                if (i > 0) wlp.setMarginStart(dp(6));
                navRow.addView(wb, wlp);
            }
            LinearLayout.LayoutParams nrLp = new LinearLayout.LayoutParams(-1, -2);
            nrLp.bottomMargin = dp(10);
            rightDock.addView(navRow, nrLp);

            TextView primaryBtn = txt("TRY ON / EQUIP  (A)", 16f, 0xffffffff, true);
            primaryBtn.setGravity(Gravity.CENTER);
            primaryBtn.setPadding(dp(12), dp(14), dp(12), dp(14));
            primaryBtn.setBackground(PokeZTheme.battleGlossCmd(activity, 0xff38bdf8, 0xff0284c7, 0xff0c4a6e, 0xffbae6fd, 10));
            primaryBtn.setOnClickListener(v -> PokeZCompanion.nativeUiAction(30));
            LinearLayout.LayoutParams pLp = new LinearLayout.LayoutParams(-1, -2);
            pLp.bottomMargin = dp(8);
            rightDock.addView(primaryBtn, pLp);

            TextView cancelBtn = txt("BACK  (B)", 14.5f, 0xfffef3c7, true);
            cancelBtn.setGravity(Gravity.CENTER);
            cancelBtn.setPadding(dp(12), dp(12), dp(12), dp(12));
            cancelBtn.setBackground(PokeZTheme.glossButton(activity, 0xff475569, 0xff334155, 0xfff59e0b, 10));
            cancelBtn.setOnClickListener(v -> PokeZCompanion.nativeUiAction(31));
            rightDock.addView(cancelBtn, new LinearLayout.LayoutParams(-1, -2));
        }

        townMapRightRoot.addView(rightDock, new LinearLayout.LayoutParams(-1, -1));

        int botY = Math.min(screenH - dp(48), mapY + mapH + dp(6));
        int botW = Math.max(1, mapX + mapW);
        int botH = Math.max(1, screenH - botY);
        LinearLayout bottomRow = new LinearLayout(activity);
        bottomRow.setClickable(true);
        bottomRow.setOrientation(LinearLayout.HORIZONTAL);
        bottomRow.setGravity(Gravity.CENTER_VERTICAL);
        bottomRow.setPadding(dp(10), dp(6), dp(10), dp(6));
        bottomRow.setBackgroundColor(bgColor);

        LinearLayout botCard = new LinearLayout(activity);
        botCard.setOrientation(LinearLayout.HORIZONTAL);
        botCard.setGravity(Gravity.CENTER_VERTICAL);
        botCard.setPadding(dp(16), dp(12), dp(16), dp(12));
        botCard.setBackground(PokeZTheme.glassPanel(activity, panelTop, panelBot, accentColor, 1, 11));

        LinearLayout botInfoCluster = new LinearLayout(activity);
        botInfoCluster.setOrientation(LinearLayout.HORIZONTAL);
        botInfoCluster.setGravity(Gravity.CENTER_VERTICAL);

        LinearLayout iconTile = new LinearLayout(activity);
        iconTile.setGravity(Gravity.CENTER);
        iconTile.setPadding(dp(8), dp(8), dp(8), dp(8));
        iconTile.setBackground(PokeZTheme.glassPanel(activity,
                isSellItem ? 0xff451a03 : (isWardrobe ? 0xff491526 : 0xff1e293b),
                isSellItem ? 0xff281004 : (isWardrobe ? 0xff2d0b16 : 0xff0f172a),
                accentColor, 1, 12));
        if (isSellItem) {
            Bitmap bagBmp = PokeZTheme.optionalResBitmap(activity, "bag_satchel_kalos");
            if (bagBmp != null) {
                ImageView bagIv = new ImageView(activity);
                bagIv.setImageBitmap(bagBmp);
                bagIv.setScaleType(ImageView.ScaleType.FIT_CENTER);
                iconTile.addView(bagIv, new LinearLayout.LayoutParams(dp(32), dp(32)));
            } else {
                iconTile.addView(PokeZTheme.iconView(activity, PokeZTheme.ICON_BAG, 30, 0xfffef3c7));
            }
        } else if (isWardrobe) {
            iconTile.addView(PokeZTheme.iconView(activity, PokeZTheme.ICON_HANGER, 30, 0xfffef3c7));
        } else {
            iconTile.addView(PokeZTheme.iconView(activity, PokeZTheme.ICON_BAG, 30, 0xffe2e8f0));
        }
        botInfoCluster.addView(iconTile, new LinearLayout.LayoutParams(dp(48), dp(48)));

        LinearLayout textCol = new LinearLayout(activity);
        textCol.setOrientation(LinearLayout.VERTICAL);
        textCol.setGravity(Gravity.CENTER_VERTICAL);
        String botTitle = isWardrobe ? "Kalos Boutique Catalog"
                : isSellItem ? "Poké Mart Satchel"
                : isBerryFields ? "Route 7 Berry Fields"
                : "Lumiose Juice Shoppe";
        String botSub = isWardrobe ? "Browse garments above & inspect in the mirror"
                : isSellItem ? "Tap items above & set sell quantity on the right"
                : isBerryFields ? "Tap berries or mulch plots above to tend"
                : "Choose two berries above to blend";
        TextView botTitleTv = txt(botTitle, 16.5f,
                (isWardrobe || isSellItem) ? 0xfffef3c7 : (isBerryFields ? 0xffbbf7d0 : 0xfff8fafc), true);
        TextView botSubTv = txt(botSub, 13.5f,
                (isWardrobe || isSellItem) ? 0xfffde68a : (isBerryFields ? 0xff86efac : 0xffcbd5e1), false);
        botSubTv.setLineSpacing(dp(2), 1f);
        botSubTv.setPadding(0, dp(2), 0, 0);
        textCol.addView(botTitleTv);
        textCol.addView(botSubTv);
        LinearLayout.LayoutParams tcLp = new LinearLayout.LayoutParams(0, -2, 1f);
        tcLp.setMarginStart(dp(12));
        botInfoCluster.addView(textCol, tcLp);
        botCard.addView(botInfoCluster, new LinearLayout.LayoutParams(0, -1, 1.35f));

        LinearLayout botActionCluster = new LinearLayout(activity);
        botActionCluster.setOrientation(LinearLayout.HORIZONTAL);
        botActionCluster.setGravity(Gravity.CENTER_VERTICAL);

        TextView botPrimaryBtn = txt(isWardrobe ? "TRY ON  (A)" : (isSellItem ? "SELL  (A)" : "CONFIRM  (A)"),
                15.5f, 0xffffffff, true);
        botPrimaryBtn.setGravity(Gravity.CENTER);
        botPrimaryBtn.setPadding(dp(12), dp(8), dp(12), dp(8));
        botPrimaryBtn.setBackground(isWardrobe
                ? PokeZTheme.battleGlossCmd(activity, 0xff38bdf8, 0xff0284c7, 0xff0c4a6e, 0xffbae6fd, 10)
                : PokeZTheme.battleGlossCmd(activity, 0xff22c55e, 0xff15803d, 0xff14532d, 0xff86efac, 10));
        botPrimaryBtn.setOnClickListener(v -> PokeZCompanion.nativeUiAction(30));
        botActionCluster.addView(botPrimaryBtn, new LinearLayout.LayoutParams(0, -1, 1.15f));

        TextView botBackBtn = txt("BACK  (B)", 14.5f,
                (isSellItem || isWardrobe) ? 0xfffef3c7 : 0xffe2e8f0, true);
        botBackBtn.setGravity(Gravity.CENTER);
        botBackBtn.setPadding(dp(10), dp(8), dp(10), dp(8));
        botBackBtn.setBackground(isSellItem
                ? PokeZTheme.glossButton(activity, 0xff57331d, 0xff381e0f, 0xfff59e0b, 10)
                : isWardrobe
                        ? PokeZTheme.glossButton(activity, 0xff475569, 0xff334155, 0xfff59e0b, 10)
                        : PokeZTheme.glossButton(activity, 0xff334155, 0xff1e293b, 0xff64748b, 10));
        botBackBtn.setOnClickListener(v -> PokeZCompanion.nativeUiAction(31));
        LinearLayout.LayoutParams bbLp = new LinearLayout.LayoutParams(0, -1, 0.85f);
        bbLp.setMarginStart(dp(8));
        botActionCluster.addView(botBackBtn, bbLp);

        LinearLayout.LayoutParams acLp = new LinearLayout.LayoutParams(0, -1, 0.95f);
        acLp.setMarginStart(dp(12));
        botCard.addView(botActionCluster, acLp);
        bottomRow.addView(botCard, new LinearLayout.LayoutParams(-1, -1));
        townMapBottomRoot.addView(bottomRow, new LinearLayout.LayoutParams(-1, -1));

        townMapRingView.setDualWindowFrame(botRect, topRect, bgColor, accentColor, panelTop, topFrameTitle);
        if (isWardrobe) {
            townMapRingView.setDualTopOverlay(PokeZTheme.optionalResBitmap(activity, "studio_mirror_frame"));
        }
        townMapRingView.setVisibility(View.VISIBLE);
        townMapTopRoot.setVisibility(View.VISIBLE);
        townMapRightRoot.setVisibility(View.VISIBLE);
        townMapBottomRoot.setVisibility(View.VISIBLE);
        syncWindowBounds(townMapRingView, 0, 0, screenW, screenH, false);
        syncWindowBounds(townMapTopRoot, 0, 0, screenW, topH, true);
        syncWindowBounds(townMapRightRoot, rightStart, dockY, rightW, dockH, true);
        syncWindowBounds(townMapBottomRoot, 0, botY, botW, botH, true);
    }

    private static final class TownMapRingView extends View {
        private int filterMode = KalosTownMapData.FILTER_ALL;
        private KalosTownMapData.KalosNode selectedNode = null;
        private Bitmap frameBitmap = null;
        private Bitmap dualTopOverlayBmp = null;
        private float frameBottomScale = 1.0f;
        private int frameOuterFillColor = 0;
        private RectF frameInnerRect = null;
        private RectF dualBotRect = null;
        private RectF dualTopRect = null;
        private int dualBgColor = 0;
        private int dualAccentColor = 0xff38bdf8;
        private int dualCardBgColor = 0xff162642;
        private String dualTopTitle = null;
        private final Paint framePaint = new Paint(Paint.ANTI_ALIAS_FLAG);
        private final Paint ringPaint = new Paint(Paint.ANTI_ALIAS_FLAG);
        private final Paint fillPaint = new Paint(Paint.ANTI_ALIAS_FLAG);
        private final Paint selOuterPaint = new Paint(Paint.ANTI_ALIAS_FLAG);
        private final Paint selInnerPaint = new Paint(Paint.ANTI_ALIAS_FLAG);
        private final Paint bmpPaint = new Paint(Paint.ANTI_ALIAS_FLAG | Paint.FILTER_BITMAP_FLAG);
        private final Paint solidFillPaint = new Paint(Paint.ANTI_ALIAS_FLAG);
        private final Paint dualTitlePaint = new Paint(Paint.ANTI_ALIAS_FLAG);
        private final RectF frameRect = new RectF();
        private final Rect srcRect = new Rect();
        private final RectF dstRect = new RectF();

        TownMapRingView(Activity ctx) {
            super(ctx);
            framePaint.setStyle(Paint.Style.STROKE);
            framePaint.setStrokeWidth(ctx.getResources().getDisplayMetrics().density * 2.5f);
            framePaint.setColor(0xff38bdf8);

            ringPaint.setStyle(Paint.Style.STROKE);
            ringPaint.setStrokeWidth(ctx.getResources().getDisplayMetrics().density * 2.0f);

            fillPaint.setStyle(Paint.Style.FILL);
            solidFillPaint.setStyle(Paint.Style.FILL);

            selOuterPaint.setStyle(Paint.Style.STROKE);
            selOuterPaint.setStrokeWidth(ctx.getResources().getDisplayMetrics().density * 2.5f);
            selOuterPaint.setColor(0xfffacc15);

            selInnerPaint.setStyle(Paint.Style.STROKE);
            selInnerPaint.setStrokeWidth(ctx.getResources().getDisplayMetrics().density * 1.5f);
            selInnerPaint.setColor(0xffffffff);

            dualTitlePaint.setColor(0xfff8fafc);
            dualTitlePaint.setTypeface(Typeface.DEFAULT_BOLD);
            dualTitlePaint.setTextSize(ctx.getResources().getDisplayMetrics().density * 10.5f);
            dualTitlePaint.setTextAlign(Paint.Align.CENTER);
        }

        void setState(int filterMode, KalosTownMapData.KalosNode selectedNode) {
            this.frameBitmap = null;
            this.dualTopOverlayBmp = null;
            this.frameBottomScale = 1.0f;
            this.frameOuterFillColor = 0;
            this.frameInnerRect = null;
            this.dualBotRect = null;
            this.dualTopRect = null;
            this.dualTopTitle = null;
            this.filterMode = filterMode;
            this.selectedNode = selectedNode;
            invalidate();
        }

        void setFrameOverlay(Bitmap bmp, float bottomScale, int outerFillColor, RectF innerRect) {
            this.frameBitmap = bmp;
            this.dualTopOverlayBmp = null;
            this.frameBottomScale = bottomScale;
            this.frameOuterFillColor = outerFillColor;
            this.frameInnerRect = innerRect;
            this.dualBotRect = null;
            this.dualTopRect = null;
            this.dualTopTitle = null;
            invalidate();
        }

        void setDualWindowFrame(
                RectF botRect, RectF topRect, int bgColor, int accentColor, int cardBgColor, String topTitle) {
            this.frameBitmap = null;
            this.dualTopOverlayBmp = null;
            this.frameBottomScale = 1.0f;
            this.frameOuterFillColor = 0;
            this.frameInnerRect = null;
            this.dualBotRect = botRect;
            this.dualTopRect = topRect;
            this.dualBgColor = bgColor;
            this.dualAccentColor = accentColor;
            this.dualCardBgColor = cardBgColor;
            this.dualTopTitle = topTitle;
            invalidate();
        }

        void setDualTopOverlay(Bitmap bmp) {
            this.dualTopOverlayBmp = bmp;
            invalidate();
        }

        @Override
        protected void onDraw(Canvas canvas) {
            super.onDraw(canvas);
            float w = getWidth();
            float h = getHeight();
            if (w <= 0f || h <= 0f) return;

            if (dualBotRect != null || dualTopRect != null) {
                float dens = getResources().getDisplayMetrics().density;
                canvas.save();
                if (dualBotRect != null && dualBotRect.width() > 1f && dualBotRect.height() > 1f) {
                    canvas.clipOutRect(dualBotRect);
                }
                if (dualTopRect != null && dualTopRect.width() > 1f && dualTopRect.height() > 1f) {
                    canvas.clipOutRect(dualTopRect);
                }
                solidFillPaint.setColor(dualBgColor);
                canvas.drawRect(0f, 0f, w, h, solidFillPaint);
                canvas.restore();

                framePaint.setColor(dualAccentColor);
                framePaint.setStrokeWidth(dens * 2f);
                if (dualBotRect != null && dualBotRect.width() > 1f && dualBotRect.height() > 1f) {
                    canvas.drawRoundRect(dualBotRect, dens * 8f, dens * 8f, framePaint);
                }
                if (dualTopRect != null && dualTopRect.width() > 1f && dualTopRect.height() > 1f) {
                    if (dualTopTitle != null && !dualTopTitle.isEmpty()) {
                        float hdrH = dens * 22f;
                        float hdrTop = Math.max(0f, dualTopRect.top - hdrH - dens * 2f);
                        frameRect.set(dualTopRect.left, hdrTop, dualTopRect.right, hdrTop + hdrH);
                        solidFillPaint.setColor(dualCardBgColor);
                        canvas.drawRoundRect(frameRect, dens * 8f, dens * 8f, solidFillPaint);
                        framePaint.setStrokeWidth(dens * 1.4f);
                        canvas.drawRoundRect(frameRect, dens * 8f, dens * 8f, framePaint);
                        Paint.FontMetrics fm = dualTitlePaint.getFontMetrics();
                        float ty = frameRect.centerY() - (fm.ascent + fm.descent) * 0.5f;
                        canvas.drawText(dualTopTitle, frameRect.centerX(), ty, dualTitlePaint);
                    }
                    framePaint.setStrokeWidth(dens * 2f);
                    canvas.drawRoundRect(dualTopRect, dens * 8f, dens * 8f, framePaint);
                    if (dualTopOverlayBmp != null && !dualTopOverlayBmp.isRecycled()) {
                        srcRect.set(0, 0, dualTopOverlayBmp.getWidth(), dualTopOverlayBmp.getHeight());
                        canvas.drawBitmap(dualTopOverlayBmp, srcRect, dualTopRect, bmpPaint);
                    }
                }
                return;
            }

            if (frameBitmap != null && !frameBitmap.isRecycled()) {
                float vx = frameInnerRect != null ? frameInnerRect.left : 0f;
                float vy = frameInnerRect != null ? frameInnerRect.top : 0f;
                float vr = frameInnerRect != null ? frameInnerRect.right : w;
                float vb = frameInnerRect != null ? frameInnerRect.bottom : h;
                float vw = Math.max(1f, vr - vx);
                float vh = Math.max(1f, vb - vy);

                if (frameOuterFillColor != 0 && frameInnerRect != null) {
                    solidFillPaint.setColor(frameOuterFillColor);
                    if (vx > 0f) canvas.drawRect(0f, 0f, vx, h, solidFillPaint);
                    if (vr < w) canvas.drawRect(vr, 0f, w, h, solidFillPaint);
                    if (vy > 0f) canvas.drawRect(vx, 0f, vr, vy, solidFillPaint);
                    if (vb < h) canvas.drawRect(vx, vb, vr, h, solidFillPaint);
                }

                int bw = frameBitmap.getWidth();
                int bh = frameBitmap.getHeight();
                if (frameBottomScale < 0.999f) {
                    int midY = bh / 2;
                    float midDstY = vy + vh * 0.50f;
                    float liftEndY = vy + vh * frameBottomScale;
                    srcRect.set(0, 0, bw, midY);
                    dstRect.set(vx, vy, vx + vw, midDstY);
                    canvas.drawBitmap(frameBitmap, srcRect, dstRect, bmpPaint);

                    srcRect.set(0, midY, bw, bh);
                    dstRect.set(vx, midDstY, vx + vw, liftEndY);
                    canvas.drawBitmap(frameBitmap, srcRect, dstRect, bmpPaint);

                    solidFillPaint.setColor(0xff0d1521);
                    canvas.drawRect(vx, liftEndY - 1f, vx + vw, vy + vh, solidFillPaint);
                } else if (frameBottomScale > 1.001f) {
                    int midY = bh / 2;
                    float shift = frameBottomScale - 1.0f;
                    canvas.save();
                    canvas.clipRect(vx, vy, vr, vb);
                    srcRect.set(0, 0, bw, midY);
                    dstRect.set(vx, vy, vx + vw, vy + vh * 0.50f);
                    canvas.drawBitmap(frameBitmap, srcRect, dstRect, bmpPaint);

                    srcRect.set(0, midY, bw, bh);
                    dstRect.set(vx, vy + vh * (0.50f + shift), vx + vw, vy + vh * (1.0f + shift));
                    canvas.drawBitmap(frameBitmap, srcRect, dstRect, bmpPaint);
                    canvas.restore();
                } else {
                    srcRect.set(0, 0, bw, bh);
                    dstRect.set(vx, vy, vx + vw, vy + vh);
                    canvas.drawBitmap(frameBitmap, srcRect, dstRect, bmpPaint);
                }
                return;
            }

            float dens = getResources().getDisplayMetrics().density;
            float inset = dens * 2f;
            frameRect.set(inset, inset, w - inset, h - inset);
            canvas.drawRoundRect(frameRect, dens * 10f, dens * 10f, framePaint);

            if (filterMode != KalosTownMapData.FILTER_ALL) {
                int ringColor = filterMode == KalosTownMapData.FILTER_TOWNS ? 0xff38bdf8
                        : (filterMode == KalosTownMapData.FILTER_ROUTES ? 0xff4ade80 : 0xfffacc15);
                ringPaint.setColor(ringColor);
                fillPaint.setColor((ringColor & 0x00ffffff) | 0x33000000);
                float r = dens * 9f;
                for (KalosTownMapData.KalosNode n : KalosTownMapData.nodesForFilter(filterMode)) {
                    float cx = (n.mapX / 320f) * w;
                    float cy = (n.mapY / 240f) * h;
                    canvas.drawCircle(cx, cy, r, fillPaint);
                    canvas.drawCircle(cx, cy, r, ringPaint);
                }
            }

            if (selectedNode != null) {
                float sx = (selectedNode.mapX / 320f) * w;
                float sy = (selectedNode.mapY / 240f) * h;
                canvas.drawCircle(sx, sy, dens * 12.5f, selOuterPaint);
                canvas.drawCircle(sx, sy, dens * 8f, selInnerPaint);
            }
        }
    }

    private void pollStrInput() {
        String raw = PokeZCompanion.nativeStrInputStateJson();
        if (raw == null || raw.isEmpty()) return;
        try {
            JSONObject obj = new JSONObject(raw);
            boolean active = obj.optBoolean("active", false);
            int sessionId = obj.optInt("session_id", 0);
            if (!active || uiRawBottomVisible || !cfg.oneScreenMode || !cfg.nativeGen6Ui) {
                if (strInputDialog != null) {
                    dismissStrInputOverlay();
                }
                return;
            }
            if (sessionId > 0 && sessionId != lastStrInputSessionId) {
                lastStrInputSessionId = sessionId;
                showStrInputOverlay(
                        obj.optString("prompt_title", "ENTER NAME"),
                        obj.optString("prompt_subtitle", "Enter text"),
                        obj.optString("initial_text", ""),
                        Math.max(1, Math.min(16, obj.optInt("max_len", 12))),
                        obj.optInt("mode", 3));
            }
        } catch (Exception ignored) {
        }
    }

    void dismissStrInputOverlay() {
        Dialog d = strInputDialog;
        strInputDialog = null;
        if (d != null) {
            try {
                if (d.isShowing()) d.dismiss();
            } catch (Exception ignored) {
            }
        }
    }

    private void showStrInputOverlay(String promptTitle, String promptSubtitle, String initialText, int maxLen, int mode) {
        dismissStrInputOverlay();
        if (activity.isFinishing() || activity.isDestroyed()) return;

        Dialog dialog = new Dialog(activity);
        dialog.requestWindowFeature(Window.FEATURE_NO_TITLE);
        dialog.setCancelable(false);

        FrameLayout outer = new FrameLayout(activity);
        outer.setPadding(dp(12), dp(4), dp(12), dp(8));

        LinearLayout card = new LinearLayout(activity);
        card.setOrientation(LinearLayout.VERTICAL);
        card.setBackground(PokeZTheme.glassPanel(activity, 0xf610203a, 0xf808111f, 0xbb38bdf8, 1, 14));
        card.setPadding(dp(14), dp(10), dp(14), dp(10));

        // Sheet 6 Frosted-Light Top Input Banner (Nickname prompt + counter + white input box)
        LinearLayout lightBanner = new LinearLayout(activity);
        lightBanner.setOrientation(LinearLayout.VERTICAL);
        lightBanner.setBackground(boxBg(0xfff1f5f9, 0xff7dd3fc, 1, 11));
        lightBanner.setPadding(dp(12), dp(8), dp(12), dp(10));

        LinearLayout hdrRow = new LinearLayout(activity);
        hdrRow.setOrientation(LinearLayout.HORIZONTAL);
        hdrRow.setGravity(Gravity.CENTER_VERTICAL);

        LinearLayout titleWrap = new LinearLayout(activity);
        titleWrap.setOrientation(LinearLayout.HORIZONTAL);
        titleWrap.setGravity(Gravity.CENTER_VERTICAL);
        titleWrap.addView(txt(promptTitle, 12.5f, 0xff0f172a, true));
        titleWrap.addView(txt("  ·  " + promptSubtitle, 11.5f, 0xff334155, false));
        hdrRow.addView(titleWrap, new LinearLayout.LayoutParams(0, -2, 1f));

        String seed = initialText == null ? "" : initialText;
        TextView countTv = txt(seed.length() + " / " + maxLen, 11, 0xff1e40af, true);
        countTv.setPadding(dp(8), dp(2), dp(8), dp(2));
        countTv.setBackground(boxBg(0xffe2e8f0, 0xff94a3b8, 1, 8));
        hdrRow.addView(countTv);
        lightBanner.addView(hdrRow);

        // High-contrast EditText input field
        EditText edit = new EditText(activity);
        edit.setSingleLine(true);
        edit.setText(seed);
        edit.setSelection(edit.getText().length());
        edit.setTextColor(0xff0f172a);
        edit.setHintTextColor(0xff64748b);
        edit.setHint(promptSubtitle);
        edit.setTextSize(18f);
        edit.setTypeface(Typeface.DEFAULT_BOLD);
        edit.setBackground(boxBg(0xffffffff, 0xff38bdf8, 1, 9));
        edit.setPadding(dp(12), dp(7), dp(12), dp(7));
        edit.setFilters(new InputFilter[]{new InputFilter.LengthFilter(maxLen)});
        edit.setImeOptions(EditorInfo.IME_ACTION_DONE | EditorInfo.IME_FLAG_NO_EXTRACT_UI);

        LinearLayout.LayoutParams editLp = new LinearLayout.LayoutParams(-1, -2);
        editLp.topMargin = dp(7);
        lightBanner.addView(edit, editLp);

        LinearLayout.LayoutParams lbLp = new LinearLayout.LayoutParams(-1, -2);
        lbLp.bottomMargin = dp(9);
        card.addView(lightBanner, lbLp);

        Runnable hideIme = () -> {
            try {
                InputMethodManager imm = (InputMethodManager) activity.getSystemService(Context.INPUT_METHOD_SERVICE);
                if (imm != null) imm.hideSoftInputFromWindow(edit.getWindowToken(), 0);
            } catch (Exception ignored) {
            }
        };
        Runnable doConfirm = () -> {
            String val = edit.getText() == null ? "" : edit.getText().toString();
            hideIme.run();
            PokeZCompanion.nativeStrInputConfirm(val);
            dismissStrInputOverlay();
        };
        Runnable doCancel = () -> {
            hideIme.run();
            PokeZCompanion.nativeStrInputCancel();
            dismissStrInputOverlay();
        };

        edit.addTextChangedListener(new TextWatcher() {
            @Override public void beforeTextChanged(CharSequence s, int start, int count, int after) {}
            @Override public void onTextChanged(CharSequence s, int start, int before, int count) {}
            @Override public void afterTextChanged(Editable s) {
                countTv.setText(s.length() + " / " + maxLen);
            }
        });
        edit.setOnEditorActionListener((v, actionId, event) -> {
            if (actionId == EditorInfo.IME_ACTION_DONE
                    || (event != null && event.getKeyCode() == KeyEvent.KEYCODE_ENTER
                    && event.getAction() == KeyEvent.ACTION_UP)) {
                doConfirm.run();
                return true;
            }
            return false;
        });

        // Sheet 6 Toolbar: CANCEL (B) | DEFAULT | <spacer> | CONFIRM (A)
        LinearLayout bar = new LinearLayout(activity);
        bar.setOrientation(LinearLayout.HORIZONTAL);
        bar.setGravity(Gravity.CENTER_VERTICAL);

        TextView cancelBtn = txt("CANCEL (B)", 11.5f, 0xffffffff, true);
        cancelBtn.setGravity(Gravity.CENTER);
        cancelBtn.setPadding(dp(12), dp(7), dp(12), dp(7));
        cancelBtn.setBackground(PokeZTheme.battleGlossCmd(activity, 0xff3b82f6, 0xff1d4ed8, 0xff1e3a8a, 0xff93c5fd, 8));
        cancelBtn.setOnClickListener(v -> doCancel.run());
        bar.addView(cancelBtn);

        TextView defaultBtn = txt("DEFAULT", 11.5f, 0xffffffff, true);
        defaultBtn.setGravity(Gravity.CENTER);
        defaultBtn.setPadding(dp(12), dp(7), dp(12), dp(7));
        defaultBtn.setBackground(PokeZTheme.battleGlossCmd(activity, 0xfffbbf24, 0xffd97706, 0xff92400e, 0xfffde68a, 8));
        defaultBtn.setOnClickListener(v -> {
            String defText = !seed.isEmpty() ? seed : (mode == 0 ? "Calem" : "");
            if (defText.length() > maxLen) defText = defText.substring(0, maxLen);
            edit.setText(defText);
            edit.setSelection(edit.getText().length());
        });
        LinearLayout.LayoutParams defLp = new LinearLayout.LayoutParams(-2, -2);
        defLp.setMarginStart(dp(8));
        bar.addView(defaultBtn, defLp);

        bar.addView(new View(activity), new LinearLayout.LayoutParams(0, dp(1), 1f));

        TextView confirmBtn = txt("✓ CONFIRM (A)", 11.5f, 0xffffffff, true);
        confirmBtn.setGravity(Gravity.CENTER);
        confirmBtn.setPadding(dp(14), dp(7), dp(14), dp(7));
        confirmBtn.setBackground(PokeZTheme.battleGlossCmd(activity, 0xff22c55e, 0xff15803d, 0xff14532d, 0xff86efac, 8));
        confirmBtn.setOnClickListener(v -> doConfirm.run());
        bar.addView(confirmBtn);

        card.addView(bar);

        int screenW = activity.getResources().getDisplayMetrics().widthPixels;
        int cardW = Math.min(dp(760), Math.max(dp(300), screenW - dp(24)));
        FrameLayout.LayoutParams clp = new FrameLayout.LayoutParams(cardW, -2, Gravity.CENTER_HORIZONTAL);
        outer.addView(card, clp);

        dialog.setContentView(outer);
        PokeZTheme.applyTreeFont(activity, card);
        PokeZTheme.makeClickablesInteractive(card);
        dialog.setOnKeyListener((d, code, event) -> {
            if (event.getAction() != KeyEvent.ACTION_UP) return false;
            if (code == KeyEvent.KEYCODE_BUTTON_B || code == KeyEvent.KEYCODE_BACK) {
                doCancel.run();
                return true;
            }
            if (code == KeyEvent.KEYCODE_BUTTON_START) {
                doConfirm.run();
                return true;
            }
            return false;
        });

        Window w = dialog.getWindow();
        if (w != null) {
            w.setBackgroundDrawable(new ColorDrawable(0));
            w.setGravity(Gravity.BOTTOM | Gravity.FILL_HORIZONTAL);
            WindowManager.LayoutParams wlp = w.getAttributes();
            wlp.width = WindowManager.LayoutParams.MATCH_PARENT;
            wlp.dimAmount = 0.0f;
            w.setAttributes(wlp);
            w.clearFlags(WindowManager.LayoutParams.FLAG_DIM_BEHIND);
            w.setSoftInputMode(WindowManager.LayoutParams.SOFT_INPUT_ADJUST_RESIZE
                    | WindowManager.LayoutParams.SOFT_INPUT_STATE_ALWAYS_VISIBLE);
        }

        strInputDialog = dialog;
        dialog.show();
        edit.requestFocus();
        edit.post(() -> {
            try {
                InputMethodManager imm = (InputMethodManager) activity.getSystemService(Context.INPUT_METHOD_SERVICE);
                if (imm != null) imm.showSoftInput(edit, InputMethodManager.SHOW_IMPLICIT);
            } catch (Exception ignored) {
            }
        });
    }

    // ── Screens 29–31: Language Select, Trainer Appearance & Starter Select ─

    private void pollIntroOverlay() {
        if (!cfg.oneScreenMode || !cfg.nativeGen6Ui || uiRawBottomVisible || uiSceneCode == 12) {
            dismissIntroOverlay();
            return;
        }
        String raw = PokeZCompanion.nativeIntroStateJson();
        if (raw == null || raw.isEmpty()) return;
        try {
            JSONObject obj = new JSONObject(raw);
            boolean langCroLoaded = obj.optBoolean("lang_cro_loaded", false);
            boolean langActive = obj.optBoolean("lang_active", false);
            int langSess = obj.optInt("lang_session_id", 0);
            int langState = obj.optInt("lang_state", 0);
            boolean introActive = obj.optBoolean("intro_active", false);
            int introSess = obj.optInt("intro_session_id", 0);
            int introState = obj.optInt("intro_state", 0);
            int gender = obj.optInt("gender", 0);
            int skin = obj.optInt("skin", 0);
            boolean starterActive = obj.optBoolean("starter_active", false);
            int starterSess = obj.optInt("starter_session_id", 0);
            int starterTrio = obj.optInt("starter_trio", 0);

            if (!langCroLoaded
                    || (langState >= 3 && langState <= 8)
                    || (confirmedLangSession >= 0
                        && confirmedLangAtMs > 0L
                        && (System.currentTimeMillis() - confirmedLangAtMs) > 5000L)) {
                confirmedLangSession = -1;
                confirmedLangAtMs = 0L;
            } else if (confirmedLangSession >= 0) {
                // Keep our fullscreen overlay up while DllLangSelect finishes state[1] teardown and unloads.
                return;
            }

            if (langActive) {
                String key = "lang:" + langSess + ":" + introSelectedLangId;
                if (!key.equals(lastIntroOverlayKey) || introOverlayDialog == null) {
                    lastIntroOverlayKey = key;
                    showLanguageSelectOverlay(langSess);
                }
            } else if (introActive && (introState == 13 || introState == 16)) {
                introSelectedSkin = Math.max(0, Math.min(2, skin));
                String key = "intro:" + introSess + ":" + introState + ":" + gender + ":" + introSelectedSkin;
                if (!key.equals(lastIntroOverlayKey) || introOverlayDialog == null) {
                    lastIntroOverlayKey = key;
                    showIntroAppearanceOverlay(introState, gender, introSelectedSkin);
                }
            } else if (starterActive) {
                if (introSelectedStarterIdx < 0 || introSelectedStarterIdx > 2) {
                    introSelectedStarterIdx = 1; // default middle starter highlight
                }
                String key = "starter:" + starterSess + ":" + starterTrio + ":" + introSelectedStarterIdx;
                if (!key.equals(lastIntroOverlayKey) || introOverlayDialog == null) {
                    lastIntroOverlayKey = key;
                    showStarterSelectOverlay(starterSess, starterTrio, introSelectedStarterIdx);
                }
            } else {
                dismissIntroOverlay();
            }
        } catch (Exception ignored) {
        }
    }

    void dismissIntroOverlay() {
        lastIntroOverlayKey = "";
        confirmedLangSession = -1;
        confirmedLangAtMs = 0L;
        introSelectedStarterIdx = -1;
        Dialog d = introOverlayDialog;
        introOverlayDialog = null;
        if (d != null) {
            try {
                if (d.isShowing()) d.dismiss();
            } catch (Exception ignored) {
            }
        }
    }

    private Dialog buildBottomGlassDialog(View card, boolean blockTouchesOutside) {
        if (activity.isFinishing() || activity.isDestroyed()) return null;

        Dialog dialog = new Dialog(activity);
        dialog.requestWindowFeature(Window.FEATURE_NO_TITLE);
        dialog.setCancelable(false);

        FrameLayout outer = new FrameLayout(activity);
        outer.setPadding(dp(12), dp(4), dp(12), dp(10));
        int screenW = activity.getResources().getDisplayMetrics().widthPixels;
        int cardW = Math.min(dp(780), Math.max(dp(300), screenW - dp(24)));
        outer.addView(card, new FrameLayout.LayoutParams(cardW, -2, Gravity.CENTER_HORIZONTAL));
        dialog.setContentView(outer);
        PokeZTheme.applyTreeFont(activity, card);
        PokeZTheme.makeClickablesInteractive(card);

        Window w = dialog.getWindow();
        if (w != null) {
            w.setBackgroundDrawable(new ColorDrawable(0));
            w.setGravity(Gravity.BOTTOM | Gravity.FILL_HORIZONTAL);
            WindowManager.LayoutParams wlp = w.getAttributes();
            wlp.width = WindowManager.LayoutParams.MATCH_PARENT;
            wlp.dimAmount = 0.0f;
            w.setAttributes(wlp);
            w.clearFlags(WindowManager.LayoutParams.FLAG_DIM_BEHIND);
            if (!blockTouchesOutside) {
                w.addFlags(WindowManager.LayoutParams.FLAG_NOT_TOUCH_MODAL
                        | WindowManager.LayoutParams.FLAG_NOT_FOCUSABLE);
            }
        }
        dialog.show();
        return dialog;
    }

    private void showIntroDialogCard(View card, boolean blockTouchesOutside) {
        Dialog prev = introOverlayDialog;
        introOverlayDialog = null;
        if (prev != null) {
            try {
                if (prev.isShowing()) prev.dismiss();
            } catch (Exception ignored) {
            }
        }
        introOverlayDialog = buildBottomGlassDialog(card, blockTouchesOutside);
    }

    private void showIntroFullscreenCard(View card) {
        Dialog prev = introOverlayDialog;
        introOverlayDialog = null;
        if (prev != null) {
            try {
                if (prev.isShowing()) prev.dismiss();
            } catch (Exception ignored) {
            }
        }
        if (activity.isFinishing() || activity.isDestroyed()) return;
        card.setClickable(true);
        Dialog d = PokeZTheme.createFullscreenDialog(activity, card, 0xee070f1d);
        d.setCancelable(false);
        Window w = d.getWindow();
        if (w != null) {
            // Keep Game NativeActivity focused so 3DS frames run continuously while unloading DllLangSelect.
            w.addFlags(WindowManager.LayoutParams.FLAG_NOT_FOCUSABLE);
        }
        d.show();
        introOverlayDialog = d;
    }

    /** Screen 29: Full-Screen Archetype C 60/40 Language Select Grid + Confirmation Panel. */
    private void showLanguageSelectOverlay(int langSess) {
        LinearLayout root = new LinearLayout(activity);
        root.setOrientation(LinearLayout.VERTICAL);
        root.setBackground(PokeZTheme.glassPanel(activity, 0xff0d1b33, 0xff060d1b, 0xff38bdf8, 1, 0));
        root.setPadding(dp(18), dp(14), dp(18), dp(16));

        LinearLayout hdr = new LinearLayout(activity);
        hdr.setOrientation(LinearLayout.HORIZONTAL);
        hdr.setGravity(Gravity.CENTER_VERTICAL);
        hdr.addView(txt("SELECT LANGUAGE  —  Please choose the language you will play in.",
                14.5f, 0xffffffff, true), new LinearLayout.LayoutParams(0, -2, 1f));
        hdr.addView(badge("PERMANENT", 0xff1d4ed8));
        root.addView(hdr);

        final int[] ids = {2, 1, 3, 4, 5, 7, 8};
        final String[] names = {"English", "日本語", "Français", "Italiano", "Deutsch", "Español", "한국어"};
        final String[] subs = {"English (US)", "Japanese", "French", "Italian", "German", "Spanish", "Korean"};

        int selIdx = 0;
        for (int i = 0; i < ids.length; i++) {
            if (ids[i] == introSelectedLangId) selIdx = i;
        }

        LinearLayout split = new LinearLayout(activity);
        split.setOrientation(LinearLayout.HORIZONTAL);
        LinearLayout.LayoutParams slp = new LinearLayout.LayoutParams(-1, 0, 1f);
        slp.topMargin = dp(12);

        // Left (60%): 2-Column 7-Language Grid
        LinearLayout grid = new LinearLayout(activity);
        grid.setOrientation(LinearLayout.VERTICAL);
        grid.setPadding(dp(10), dp(10), dp(10), dp(10));
        grid.setBackground(PokeZTheme.glassPanel(activity, 0xff10223e, 0xff081224, 0x8838bdf8, 1, 14));
        for (int r = 0; r < 4; r++) {
            LinearLayout row = new LinearLayout(activity);
            row.setOrientation(LinearLayout.HORIZONTAL);
            if (r > 0) row.setPadding(0, dp(8), 0, 0);
            for (int c = 0; c < 2; c++) {
                int idx = r * 2 + c;
                if (idx < ids.length) {
                    final int fLangId = ids[idx];
                    boolean isSel = (fLangId == introSelectedLangId);
                    LinearLayout tile = new LinearLayout(activity);
                    tile.setOrientation(LinearLayout.HORIZONTAL);
                    tile.setGravity(Gravity.CENTER_VERTICAL);
                    tile.setPadding(dp(14), dp(12), dp(14), dp(12));
                    tile.setBackground(isSel
                            ? PokeZTheme.battleGlossCmd(activity, 0xff3b82f6, 0xff1d4ed8, 0xff1e3a8a, 0xff93c5fd, 11)
                            : PokeZTheme.battleGlossCmd(activity, 0xff1b314f, 0xff112136, 0xff0b1626, 0x88475569, 11));
                    tile.addView(txt(names[idx], 15f, 0xffffffff, true), new LinearLayout.LayoutParams(0, -2, 1f));
                    if (isSel) {
                        tile.addView(txt("✓", 15f, 0xff7dd3fc, true));
                    }
                    tile.setOnClickListener(v -> {
                        if (confirmedLangSession == langSess) return;
                        introSelectedLangId = fLangId;
                        lastIntroOverlayKey = "";
                        showLanguageSelectOverlay(langSess);
                    });
                    LinearLayout.LayoutParams tlp = new LinearLayout.LayoutParams(0, -1, 1f);
                    if (c > 0) tlp.setMarginStart(dp(8));
                    row.addView(tile, tlp);
                } else {
                    LinearLayout.LayoutParams elp = new LinearLayout.LayoutParams(0, dp(1), 1f);
                    elp.setMarginStart(dp(8));
                    row.addView(new View(activity), elp);
                }
            }
            grid.addView(row, new LinearLayout.LayoutParams(-1, 0, 1f));
        }
        split.addView(grid, new LinearLayout.LayoutParams(0, -1, 1.5f));

        // Right (40%): Selected Language Inspector & Emerald Confirm Button
        LinearLayout right = new LinearLayout(activity);
        right.setOrientation(LinearLayout.VERTICAL);
        right.setPadding(dp(14), dp(14), dp(14), dp(14));
        right.setBackground(PokeZTheme.glassPanel(activity, 0xff132744, 0xff0a1528, 0xaa38bdf8, 1, 14));

        right.addView(txt("SELECTED LANGUAGE", 11.5f, 0xff93c5fd, true));
        LinearLayout.LayoutParams nmLp = new LinearLayout.LayoutParams(-1, -2);
        nmLp.topMargin = dp(8);
        right.addView(txt(names[selIdx] + "  ✓", 22f, 0xffffffff, true), nmLp);
        right.addView(txt(subs[selIdx], 12f, 0xff7dd3fc, false));

        LinearLayout warnBox = new LinearLayout(activity);
        warnBox.setOrientation(LinearLayout.VERTICAL);
        warnBox.setPadding(dp(10), dp(10), dp(10), dp(10));
        warnBox.setBackground(PokeZTheme.recessedSlot(activity, 10));
        warnBox.addView(txt("Language cannot be changed once your Kalos adventure begins.",
                12f, 0xffcbd5e1, false));
        LinearLayout.LayoutParams wlp = new LinearLayout.LayoutParams(-1, -2);
        wlp.topMargin = dp(14);
        right.addView(warnBox, wlp);

        right.addView(new View(activity), new LinearLayout.LayoutParams(dp(1), 0, 1f));

        final int confirmLangId = ids[selIdx];
        TextView confirmBtn = txt("✓  CONFIRM  (A)", 14f, 0xffffffff, true);
        confirmBtn.setGravity(Gravity.CENTER);
        confirmBtn.setPadding(dp(14), dp(13), dp(14), dp(13));
        confirmBtn.setBackground(PokeZTheme.battleGlossCmd(activity, 0xff22c55e, 0xff15803d, 0xff14532d, 0xff86efac, 11));
        confirmBtn.setOnClickListener(v -> {
            if (confirmedLangSession == langSess) return;
            confirmedLangSession = langSess;
            confirmedLangAtMs = System.currentTimeMillis();
            confirmBtn.setEnabled(false);
            confirmBtn.setText("Starting Kalos Adventure…");
            PokeZCompanion.nativeLangSelectConfirm(confirmLangId);
        });
        right.addView(confirmBtn, new LinearLayout.LayoutParams(-1, -2));

        LinearLayout.LayoutParams rlp = new LinearLayout.LayoutParams(0, -1, 1.0f);
        rlp.setMarginStart(dp(12));
        split.addView(right, rlp);

        root.addView(split, slp);
        showIntroFullscreenCard(root);
    }

    /** Screen 30: Archetype B 70/30 Stack Trainer Appearance Bar w/ 6 Custom Bust Portraits. */
    private void showIntroAppearanceOverlay(int introState, int gender, int skin) {
        LinearLayout card = new LinearLayout(activity);
        card.setOrientation(LinearLayout.VERTICAL);
        card.setBackground(PokeZTheme.glassPanel(activity, 0xf410203a, 0xf808111f, 0xaa38bdf8, 1, 14));
        card.setPadding(dp(12), dp(8), dp(12), dp(10));

        LinearLayout hdr = new LinearLayout(activity);
        hdr.setOrientation(LinearLayout.HORIZONTAL);
        hdr.setGravity(Gravity.CENTER_VERTICAL);
        hdr.addView(txt("CHOOSE YOUR LOOK  ·  Trainer Appearance", 12.5f, 0xffffffff, true),
                new LinearLayout.LayoutParams(0, -2, 1f));
        hdr.addView(badge(introState == 13 ? "STEP 1: GENDER" : "STEP 2: SKIN & HAIR", 0xff1d4ed8));
        card.addView(hdr);

        LinearLayout body = new LinearLayout(activity);
        body.setOrientation(LinearLayout.HORIZONTAL);
        body.setGravity(Gravity.CENTER_VERTICAL);
        LinearLayout.LayoutParams blp = new LinearLayout.LayoutParams(-1, -2);
        blp.topMargin = dp(6);

        LinearLayout pRow = new LinearLayout(activity);
        pRow.setOrientation(LinearLayout.HORIZONTAL);
        final String[] styleTags = {"Style A", "Style B", "Style C"};

        for (int p = 0; p < 6; p++) {
            final int pg = (p < 3) ? 0 : 1;
            final int ps = p % 3;
            boolean sel = (introState == 13)
                    ? (gender == pg && introSelectedSkin == ps)
                    : (gender == pg && skin == ps);
            boolean sameGender = (gender == pg);

            LinearLayout tile = new LinearLayout(activity);
            tile.setOrientation(LinearLayout.VERTICAL);
            tile.setGravity(Gravity.CENTER_HORIZONTAL);
            tile.setPadding(dp(4), dp(4), dp(4), dp(4));
            if (sel) {
                tile.setBackground(PokeZTheme.battleGlossCmd(activity,
                        pg == 0 ? 0xff1d4ed8 : 0xffbe185d,
                        pg == 0 ? 0xff1e3a8a : 0xff831843,
                        0xff091224,
                        pg == 0 ? 0xff7dd3fc : 0xfff9a8d4, 9));
            } else {
                tile.setBackground(PokeZTheme.glassPanel(activity, 0xff14253d, 0xff0b1526,
                        sameGender ? 0x8838bdf8 : 0x55475569, 1, 9));
            }
            tile.setAlpha((introState != 13 && !sameGender) ? 0.45f : 1.0f);

            ImageView pv = PokeZTheme.introPortraitView(activity, pg, ps, 48);
            tile.addView(pv);
            tile.addView(txt((pg == 0 ? "Boy " : "Girl ") + styleTags[ps], 8.5f,
                    sel ? 0xffffffff : 0xffcbd5e1, sel));

            tile.setOnClickListener(v -> {
                introSelectedSkin = ps;
                if (introState == 13) {
                    PokeZCompanion.nativeIntroGender(pg, false);
                    lastIntroOverlayKey = "";
                    showIntroAppearanceOverlay(introState, pg, ps);
                } else if (pg == gender) {
                    PokeZCompanion.nativeIntroSkin(ps, false);
                    lastIntroOverlayKey = "";
                    showIntroAppearanceOverlay(introState, gender, ps);
                }
            });
            LinearLayout.LayoutParams tlp = new LinearLayout.LayoutParams(0, -2, 1f);
            if (p > 0) tlp.setMarginStart(dp(5));
            pRow.addView(tile, tlp);
        }
        body.addView(pRow, new LinearLayout.LayoutParams(0, -2, 1f));

        LinearLayout actCol = new LinearLayout(activity);
        actCol.setOrientation(LinearLayout.VERTICAL);
        LinearLayout.LayoutParams aclp = new LinearLayout.LayoutParams(dp(152), -2);
        aclp.setMarginStart(dp(10));

        TextView confirmBtn = txt("CONFIRM  (A)", 12f, 0xffffffff, true);
        confirmBtn.setGravity(Gravity.CENTER);
        confirmBtn.setPadding(dp(10), dp(10), dp(10), dp(10));
        confirmBtn.setBackground(PokeZTheme.battleGlossCmd(activity, 0xff22c55e, 0xff15803d, 0xff14532d, 0xff86efac, 9));
        confirmBtn.setOnClickListener(v -> {
            if (introState == 13) {
                PokeZCompanion.nativeIntroGender(gender, true);
            } else {
                PokeZCompanion.nativeIntroSkin(skin, true);
            }
        });
        actCol.addView(confirmBtn, new LinearLayout.LayoutParams(-1, -2));

        TextView backBtn = txt("BACK  (B)", 11.5f, 0xffffffff, true);
        backBtn.setGravity(Gravity.CENTER);
        backBtn.setPadding(dp(10), dp(8), dp(10), dp(8));
        if (introState == 13) {
            backBtn.setAlpha(0.55f);
            backBtn.setBackground(PokeZTheme.glassPanel(activity, 0xff1e293b, 0xff0f172a, 0xff475569, 1, 9));
        } else {
            backBtn.setBackground(PokeZTheme.battleGlossCmd(activity, 0xff3b82f6, 0xff1d4ed8, 0xff1e3a8a, 0xff93c5fd, 9));
            backBtn.setOnClickListener(v -> PokeZCompanion.nativeIntroBack());
        }
        LinearLayout.LayoutParams bblp = new LinearLayout.LayoutParams(-1, -2);
        bblp.topMargin = dp(6);
        actCol.addView(backBtn, bblp);

        body.addView(actCol, aclp);
        card.addView(body, blp);
        showIntroDialogCard(card, false);
    }

    /** Screen 31: Archetype B 70/30 Tabletop First Partner Pokémon Selection Bar. */
    private void showStarterSelectOverlay(int session, int trio, int selectedIdx) {
        final int[] speciesIds = (trio == 0) ? new int[]{650, 653, 656} : new int[]{1, 4, 7};
        final int[] typeIds = {11, 9, 10}; // Grass, Fire, Water
        final String[] names = (trio == 0)
                ? new String[]{"Chespin", "Fennekin", "Froakie"}
                : new String[]{"Bulbasaur", "Charmander", "Squirtle"};
        final String[] typeWords = {"Grass", "Fire", "Water"};
        final String[] typeTags = (trio == 0)
                ? new String[]{"GRS", "FIR", "WTR"}
                : new String[]{"GRS / PSN", "FIR", "WTR"};
        final int[] topColors = {0xff22c55e, 0xffef4444, 0xff3b82f6};
        final int[] botColors = {0xff15803d, 0xffb91c1c, 0xff1d4ed8};
        final int[] rimColors = {0xff86efac, 0xfffca5a5, 0xff93c5fd};

        LinearLayout card = new LinearLayout(activity);
        card.setOrientation(LinearLayout.VERTICAL);
        card.setBackground(PokeZTheme.glassPanel(activity, 0xf410203a, 0xf808111f, 0xaa38bdf8, 1, 14));
        card.setPadding(dp(12), dp(8), dp(12), dp(10));

        LinearLayout hdr = new LinearLayout(activity);
        hdr.setOrientation(LinearLayout.HORIZONTAL);
        hdr.setGravity(Gravity.CENTER_VERTICAL);
        hdr.addView(txt(trio == 0 ? "FIRST PARTNER POKÉMON · Choose Your Kalos Starter" : "FIRST PARTNER POKÉMON · Choose Your Kanto Starter",
                12.5f, 0xffffffff, true), new LinearLayout.LayoutParams(0, -2, 1f));
        hdr.addView(badge("Lv. 5", 0xff0284c7));
        card.addView(hdr);

        LinearLayout body = new LinearLayout(activity);
        body.setOrientation(LinearLayout.HORIZONTAL);
        body.setGravity(Gravity.CENTER_VERTICAL);
        LinearLayout.LayoutParams blp = new LinearLayout.LayoutParams(-1, -2);
        blp.topMargin = dp(6);

        LinearLayout trioRow = new LinearLayout(activity);
        trioRow.setOrientation(LinearLayout.HORIZONTAL);
        for (int i = 0; i < 3; i++) {
            final int fi = i;
            boolean sel = (selectedIdx == i);
            LinearLayout slot = new LinearLayout(activity);
            slot.setOrientation(LinearLayout.VERTICAL);
            slot.setGravity(Gravity.CENTER_HORIZONTAL);
            slot.setPadding(dp(6), dp(5), dp(6), dp(6));
            slot.setBackground(sel
                    ? PokeZTheme.battleGlossCmd(activity, topColors[i], botColors[i], 0xff0f172a, 0xfffef08a, 10)
                    : PokeZTheme.glassPanel(activity, 0xff162947, 0xff0c182c, topColors[i], 1, 10));

            if (sel) {
                slot.addView(badge("✓ SELECTED", 0xff0f172a));
            }
            ImageView sprite = PokeZSprites.pokemonIconView(activity, speciesIds[i], 46, topColors[i]);
            slot.addView(sprite, new LinearLayout.LayoutParams(dp(46), dp(46)));
            slot.addView(txt(names[i], 12f, 0xffffffff, true));

            LinearLayout meta = new LinearLayout(activity);
            meta.setOrientation(LinearLayout.HORIZONTAL);
            meta.setGravity(Gravity.CENTER_VERTICAL);
            meta.addView(PokeZTheme.typeEmblemView(activity, typeIds[i], 13));
            TextView tvTag = txt(" " + typeTags[i] + "  ·  Lv. 5", 9f, sel ? 0xfffef08a : rimColors[i], true);
            meta.addView(tvTag);
            slot.addView(meta);

            slot.setOnClickListener(v -> {
                introSelectedStarterIdx = fi;
                lastIntroOverlayKey = "starter:" + session + ":" + trio + ":" + fi;
                showStarterSelectOverlay(session, trio, fi);
            });
            LinearLayout.LayoutParams slp = new LinearLayout.LayoutParams(0, -1, 1f);
            if (i > 0) slp.setMarginStart(dp(6));
            trioRow.addView(slot, slp);
        }
        body.addView(trioRow, new LinearLayout.LayoutParams(0, -2, 1.35f));

        int safeSel = Math.max(0, Math.min(2, selectedIdx));
        LinearLayout promptBox = new LinearLayout(activity);
        promptBox.setOrientation(LinearLayout.VERTICAL);
        promptBox.setGravity(Gravity.CENTER_VERTICAL);
        promptBox.setPadding(dp(10), dp(10), dp(10), dp(10));
        promptBox.setBackground(PokeZTheme.recessedSlot(activity, 10));
        promptBox.addView(txt("Will you choose the " + typeWords[safeSel] + "-type Pokémon " + names[safeSel] + "?",
                11.5f, 0xfff8fafc, true));
        LinearLayout.LayoutParams plp = new LinearLayout.LayoutParams(0, -1, 0.9f);
        plp.setMarginStart(dp(8));
        body.addView(promptBox, plp);

        LinearLayout actCol = new LinearLayout(activity);
        actCol.setOrientation(LinearLayout.VERTICAL);
        LinearLayout.LayoutParams aclp = new LinearLayout.LayoutParams(dp(144), -2);
        aclp.setMarginStart(dp(8));

        TextView chooseBtn = txt("CHOOSE  (A)", 12f, 0xffffffff, true);
        chooseBtn.setGravity(Gravity.CENTER);
        chooseBtn.setPadding(dp(10), dp(11), dp(10), dp(11));
        chooseBtn.setBackground(PokeZTheme.battleGlossCmd(activity, 0xff22c55e, 0xff15803d, 0xff14532d, 0xff86efac, 9));
        chooseBtn.setOnClickListener(v -> {
            int idx = Math.max(0, Math.min(2, introSelectedStarterIdx));
            PokeZCompanion.nativeStarterSelectConfirm(idx);
            dismissIntroOverlay();
        });
        actCol.addView(chooseBtn, new LinearLayout.LayoutParams(-1, -2));

        TextView backBtn = txt("BACK  (B)", 11.5f, 0xffffffff, true);
        backBtn.setGravity(Gravity.CENTER);
        backBtn.setPadding(dp(10), dp(9), dp(10), dp(9));
        backBtn.setBackground(PokeZTheme.battleGlossCmd(activity, 0xff3b82f6, 0xff1d4ed8, 0xff1e3a8a, 0xff93c5fd, 9));
        backBtn.setOnClickListener(v -> dismissIntroOverlay());
        LinearLayout.LayoutParams bblp = new LinearLayout.LayoutParams(-1, -2);
        bblp.topMargin = dp(6);
        actCol.addView(backBtn, bblp);

        body.addView(actCol, aclp);
        card.addView(body, blp);
        showIntroDialogCard(card, false);
    }

    // ── Screens 38, 39, 14: 5-Move Replacement, Move Relearner & Facility ──

    private void pollFacilityOverlay() {
        if (!cfg.oneScreenMode || !cfg.nativeGen6Ui || uiRawBottomVisible || uiSceneCode == 12 || uiFacilityKind == 0) {
            dismissFacilityOverlay();
            return;
        }
        String raw = PokeZCompanion.nativeFacilityStateJson();
        if (raw == null || raw.isEmpty()) return;
        try {
            JSONObject obj = new JSONObject(raw);
            int kind = obj.optInt("kind", 0);
            int sessionId = obj.optInt("session_id", 0);
            if (kind == 1) {
                JSONArray mvArr = obj.optJSONArray("oboe_moves");
                int newMv = obj.optInt("oboe_new_move", 0);
                boolean allowHm = obj.optBoolean("oboe_allow_hm", false);
                int[] curMoves = new int[4];
                int nonZero = 0;
                if (mvArr != null && mvArr.length() >= 4) {
                    for (int i = 0; i < 4; i++) {
                        curMoves[i] = mvArr.optInt(i, 0);
                        if (curMoves[i] > 0) nonZero++;
                    }
                }
                if (mvArr == null || mvArr.length() < 4 || (newMv <= 0 && nonZero == 0)) {
                    dismissFacilityOverlay();
                    return;
                }
                int sel = Math.max(0, Math.min(3, facilitySelectedIdx));
                if (curMoves[sel] <= 0) {
                    for (int i = 0; i < 4; i++) {
                        if (curMoves[i] > 0) {
                            sel = i;
                            facilitySelectedIdx = i;
                            break;
                        }
                    }
                }
                String key = "oboe:" + sessionId + ":" + newMv + ":" + sel + ":" + nonZero;
                if (!key.equals(lastFacilityOverlayKey) || facilityOverlayDialog == null) {
                    lastFacilityOverlayKey = key;
                    showWazaOboeOverlay(sessionId, curMoves, newMv, allowHm, sel);
                }
            } else if (kind == 2) {
                JSONArray mvArr = obj.optJSONArray("omoidashi_moves");
                if (mvArr == null || mvArr.length() == 0) {
                    dismissFacilityOverlay();
                    return;
                }
                int[] moves = new int[mvArr.length()];
                for (int i = 0; i < mvArr.length(); i++) moves[i] = mvArr.optInt(i, 0);
                int sel = Math.max(0, Math.min(moves.length - 1, facilitySelectedIdx));
                String key = "omoi:" + sessionId + ":" + moves.length + ":" + sel;
                if (!key.equals(lastFacilityOverlayKey) || facilityOverlayDialog == null) {
                    lastFacilityOverlayKey = key;
                    showWazaOmoidashiOverlay(sessionId, moves, sel);
                }
            } else if (kind == 3) {
                String key = "bps:" + sessionId;
                if (!key.equals(lastFacilityOverlayKey) || facilityOverlayDialog == null) {
                    lastFacilityOverlayKey = key;
                    showBattlePartySelectOverlay();
                }
            } else {
                dismissFacilityOverlay();
            }
        } catch (Exception ignored) {
        }
    }

    void dismissFacilityOverlay() {
        lastFacilityOverlayKey = "";
        facilitySelectedIdx = 0;
        Dialog d = facilityOverlayDialog;
        facilityOverlayDialog = null;
        if (d != null) {
            try {
                if (d.isShowing()) d.dismiss();
            } catch (Exception ignored) {
            }
        }
        dismissBattlePartyOverlay();
        syncOverlaySoftPause();
    }

    private void showFacilityFullscreenCard(View card) {
        if (activity.isFinishing() || activity.isDestroyed()) return;
        replacingOverlayDialog = true;
        Dialog prev = facilityOverlayDialog;
        facilityOverlayDialog = null;
        if (prev != null) {
            try {
                if (prev.isShowing()) prev.dismiss();
            } catch (Exception ignored) {
            }
        }
        setHudSoftPause(true);
        Dialog d = PokeZTheme.createFullscreenDialog(activity, card, 0xee070f1d);
        d.setCancelable(false);
        d.setOnDismissListener(dlg -> syncOverlaySoftPause());
        d.show();
        facilityOverlayDialog = d;
        replacingOverlayDialog = false;
        syncOverlaySoftPause();
    }

    private static boolean isHmMoveId(int mvId) {
        return mvId == 15 || mvId == 19 || mvId == 57 || mvId == 70 || mvId == 127;
    }

    private LinearLayout buildFacilityMoveRow(int mvId, boolean selected, String tag, Runnable onClick) {
        JSONObject mvMeta = (dexReady && mvId > 0) ? moveById.get(mvId) : null;
        String mvName = mvMeta != null ? mvMeta.optString("name", "Move #" + mvId) : ("Move #" + mvId);
        int mvType = mvMeta != null ? mvMeta.optInt("t", 0) : 0;
        int mvCat = mvMeta != null ? mvMeta.optInt("cat", 1) : 1;
        int power = mvMeta != null ? mvMeta.optInt("pwr", 0) : 0;
        int acc = mvMeta != null ? mvMeta.optInt("acc", 0) : 0;
        int pp = mvMeta != null ? mvMeta.optInt("pp", 0) : 0;
        int typeColor = (mvType >= 0 && mvType < TYPE_COLORS.length) ? TYPE_COLORS[mvType] : 0xff64748b;

        LinearLayout chip = new LinearLayout(activity);
        chip.setOrientation(LinearLayout.HORIZONTAL);
        chip.setGravity(Gravity.CENTER_VERTICAL);
        chip.setBackground(selected
                ? PokeZTheme.battleMoveCard(activity, typeColor)
                : PokeZTheme.glassPanel(activity, 0xd8132238, 0xd80b1526, typeColor, 1, 10));
        chip.setPadding(dp(10), dp(8), dp(10), dp(8));
        if (onClick != null) chip.setOnClickListener(v -> onClick.run());

        View emblem = PokeZTheme.typeEmblemView(activity, mvType, 22);
        LinearLayout.LayoutParams elp = (LinearLayout.LayoutParams) emblem.getLayoutParams();
        elp.setMarginEnd(dp(8));
        chip.addView(emblem, elp);

        LinearLayout col = new LinearLayout(activity);
        col.setOrientation(LinearLayout.VERTICAL);

        LinearLayout topLine = new LinearLayout(activity);
        topLine.setOrientation(LinearLayout.HORIZONTAL);
        topLine.setGravity(Gravity.CENTER_VERTICAL);
        TextView nm = txt(mvName, 13f, 0xffffffff, true);
        nm.setSingleLine(true);
        nm.setEllipsize(TextUtils.TruncateAt.END);
        topLine.addView(nm, new LinearLayout.LayoutParams(0, -2, 1f));
        if (pp > 0) {
            TextView ppTv = txt("PP " + pp + "/" + pp, 10.5f, 0xffe2e8f0, true);
            topLine.addView(ppTv);
        }
        col.addView(topLine);

        LinearLayout subRow = new LinearLayout(activity);
        subRow.setOrientation(LinearLayout.HORIZONTAL);
        subRow.setGravity(Gravity.CENTER_VERTICAL);
        subRow.setPadding(0, dp(3), 0, 0);
        ImageView catIv = PokeZTheme.moveCategoryIconView(activity, mvCat, 14);
        LinearLayout.LayoutParams cilp = (LinearLayout.LayoutParams) catIv.getLayoutParams();
        cilp.setMarginEnd(dp(6));
        subRow.addView(catIv, cilp);

        String typeShort = (mvType >= 0 && mvType < TYPE_SHORT.length) ? TYPE_SHORT[mvType] : "---";
        String statTxt = typeShort
                + (power > 0 ? "  ·  PWR " + power : "  ·  PWR —")
                + (acc > 0 ? "  ·  ACC " + acc + "%" : "  ·  ACC —");
        TextView sub = txt(statTxt, 10f, 0xffcbd5e1, false);
        sub.setSingleLine(true);
        subRow.addView(sub, new LinearLayout.LayoutParams(0, -2, 1f));
        col.addView(subRow);

        chip.addView(col, new LinearLayout.LayoutParams(0, -2, 1f));

        if (isHmMoveId(mvId)) {
            LinearLayout.LayoutParams hlp = new LinearLayout.LayoutParams(-2, -2);
            hlp.setMarginStart(dp(6));
            chip.addView(badge("HM", 0xff475569), hlp);
        }
        if (tag != null && !tag.isEmpty()) {
            LinearLayout.LayoutParams tlp = new LinearLayout.LayoutParams(-2, -2);
            tlp.setMarginStart(dp(8));
            chip.addView(badge(tag, selected ? 0xffdc2626 : 0xff1d4ed8), tlp);
        }
        return chip;
    }

    private LinearLayout buildMoveDetailCard(int mvId, String labelTag) {
        JSONObject mvMeta = (dexReady && mvId > 0) ? moveById.get(mvId) : null;
        String mvName = mvMeta != null ? mvMeta.optString("name", "Move #" + mvId) : ("Move #" + mvId);
        int mvType = mvMeta != null ? mvMeta.optInt("t", 0) : 0;
        int mvCat = mvMeta != null ? mvMeta.optInt("cat", 1) : 1;
        int power = mvMeta != null ? mvMeta.optInt("pwr", 0) : 0;
        int acc = mvMeta != null ? mvMeta.optInt("acc", 0) : 0;
        int pp = mvMeta != null ? mvMeta.optInt("pp", 0) : 0;
        int typeColor = (mvType >= 0 && mvType < TYPE_COLORS.length) ? TYPE_COLORS[mvType] : 0xff64748b;
        String catName = mvCat == 0 ? "Status" : (mvCat == 2 ? "Special" : "Physical");
        String typeShort = (mvType >= 0 && mvType < TYPE_SHORT.length) ? TYPE_SHORT[mvType] : "---";

        LinearLayout card = new LinearLayout(activity);
        card.setOrientation(LinearLayout.VERTICAL);
        card.setBackground(PokeZTheme.glassPanel(activity, 0xf0132744, 0xf20a1528, typeColor, 1, 12));
        card.setPadding(dp(12), dp(10), dp(12), dp(10));

        LinearLayout hdr = new LinearLayout(activity);
        hdr.setOrientation(LinearLayout.HORIZONTAL);
        hdr.setGravity(Gravity.CENTER_VERTICAL);
        View em = PokeZTheme.typeEmblemView(activity, mvType, 22);
        LinearLayout.LayoutParams elp = (LinearLayout.LayoutParams) em.getLayoutParams();
        elp.setMarginEnd(dp(8));
        hdr.addView(em, elp);
        hdr.addView(txt(mvName, 15f, 0xffffffff, true), new LinearLayout.LayoutParams(0, -2, 1f));
        if (isHmMoveId(mvId)) {
            LinearLayout.LayoutParams hlp = new LinearLayout.LayoutParams(-2, -2);
            hlp.setMarginEnd(dp(4));
            hdr.addView(badge("HM", 0xff475569), hlp);
        }
        if (labelTag != null && !labelTag.isEmpty()) {
            hdr.addView(badge(labelTag, "NEW MOVE".equals(labelTag) ? 0xffd97706 : 0xff1d4ed8));
        }
        card.addView(hdr);

        LinearLayout statRow = new LinearLayout(activity);
        statRow.setOrientation(LinearLayout.HORIZONTAL);
        statRow.setGravity(Gravity.CENTER_VERTICAL);
        statRow.setPadding(0, dp(6), 0, dp(4));
        statRow.addView(badge(typeShort, typeColor));
        ImageView catIv = PokeZTheme.moveCategoryIconView(activity, mvCat, 16);
        LinearLayout.LayoutParams cilp = (LinearLayout.LayoutParams) catIv.getLayoutParams();
        cilp.setMarginStart(dp(6));
        statRow.addView(catIv, cilp);
        TextView statsTv = txt(
                "   PWR " + (power > 0 ? power : "—")
                        + "  ·  ACC " + (acc > 0 ? acc + "%" : "—")
                        + "  ·  PP " + (pp > 0 ? pp : "—"),
                11.5f, 0xfff8fafc, true);
        statRow.addView(statsTv);
        card.addView(statRow);

        card.addView(txt(catName + " move · Type: " + typeShort, 11f, 0xff94a3b8, false));
        String mvDesc = (dexReady && mvId > 0) ? moveDescs.get(mvId) : null;
        if (mvDesc != null && !mvDesc.isEmpty()) {
            TextView dTv = txt(mvDesc, 11f, 0xffcbd5e1, false);
            dTv.setPadding(0, dp(5), 0, 0);
            card.addView(dTv);
        }
        return card;
    }

    private int bagHeartScaleCount() {
        try {
            String raw = PokeZCompanion.nativeLiveBagJson();
            if (raw == null || raw.isEmpty()) return 0;
            JSONObject obj = new JSONObject(raw);
            JSONArray items = obj.optJSONArray("items");
            if (items != null) {
                for (int i = 0; i < items.length(); i++) {
                    JSONObject it = items.optJSONObject(i);
                    if (it != null && it.optInt("id", 0) == 93) {
                        return Math.max(0, it.optInt("qty", 0));
                    }
                }
            }
        } catch (Exception ignored) {
        }
        return 0;
    }

    /** Screens 38 & 40: Full-Screen Archetype C 60/40 Split 5-Move Replacement & Move Deleter. */
    private void showWazaOboeOverlay(int sessionId, int[] curMoves, int newMoveId, boolean allowHm, int selSlot) {
        boolean isDeleter = (newMoveId <= 0);
        int moveCount = 0;
        for (int mv : curMoves) {
            if (mv > 0) moveCount++;
        }

        LinearLayout root = new LinearLayout(activity);
        root.setOrientation(LinearLayout.VERTICAL);
        root.setBackground(PokeZTheme.glassPanel(activity, 0xff0d1b33, 0xff060d1b, 0xff38bdf8, 1, 0));
        root.setPadding(dp(16), dp(12), dp(16), dp(14));

        LinearLayout hdr = new LinearLayout(activity);
        hdr.setOrientation(LinearLayout.HORIZONTAL);
        hdr.setGravity(Gravity.CENTER_VERTICAL);
        hdr.addView(txt(isDeleter
                        ? "MOVE DELETER  ·  Dendemille Town"
                        : "FORGET A MOVE?  ·  5-Move Replacement",
                15f, 0xffffffff, true),
                new LinearLayout.LayoutParams(0, -2, 1f));
        if (isDeleter) {
            LinearLayout.LayoutParams mplp = new LinearLayout.LayoutParams(-2, -2);
            mplp.setMarginEnd(dp(6));
            hdr.addView(badge("MOVES: " + moveCount + "/4", 0xff1d4ed8), mplp);
            if (allowHm) {
                hdr.addView(badge("HM-SAFE", 0xff15803d));
            }
        } else {
            hdr.addView(badge(allowHm ? "HMs ALLOWED" : "HMs PROTECTED", allowHm ? 0xff15803d : 0xffb91c1c));
        }
        root.addView(hdr);

        LinearLayout split = new LinearLayout(activity);
        split.setOrientation(LinearLayout.HORIZONTAL);
        LinearLayout.LayoutParams slp = new LinearLayout.LayoutParams(-1, 0, 1f);
        slp.topMargin = dp(10);

        // Left (58%): Existing Moves (+ NEW MOVE Card in Screen 38)
        LinearLayout leftCol = new LinearLayout(activity);
        leftCol.setOrientation(LinearLayout.VERTICAL);
        leftCol.setPadding(dp(10), dp(10), dp(10), dp(10));
        leftCol.setBackground(PokeZTheme.glassPanel(activity, 0xff10223e, 0xff081224, 0x8838bdf8, 1, 14));
        leftCol.addView(txt("SELECT A MOVE TO FORGET", 11f, 0xff93c5fd, true));

        ScrollView listScroll = new ScrollView(activity);
        LinearLayout list = new LinearLayout(activity);
        list.setOrientation(LinearLayout.VERTICAL);
        for (int slot = 0; slot < 4; slot++) {
            if (isDeleter && curMoves[slot] <= 0) continue;
            final int fSlot = slot;
            boolean isSel = (slot == selSlot);
            LinearLayout mvView = buildFacilityMoveRow(curMoves[slot], isSel, isSel ? "SELECTED" : null, () -> {
                facilitySelectedIdx = fSlot;
                lastFacilityOverlayKey = "oboe:" + sessionId + ":" + newMoveId + ":" + fSlot;
                showWazaOboeOverlay(sessionId, curMoves, newMoveId, allowHm, fSlot);
            });
            LinearLayout.LayoutParams mlp = new LinearLayout.LayoutParams(-1, -2);
            mlp.topMargin = dp(6);
            list.addView(mvView, mlp);
        }

        if (!isDeleter) {
            TextView sep = txt("NEW MOVE", 10.5f, 0xfffbbf24, true);
            sep.setGravity(Gravity.CENTER);
            sep.setPadding(0, dp(8), 0, dp(4));
            list.addView(sep);
            list.addView(buildFacilityMoveRow(newMoveId, true, "NEW", null));
        }

        listScroll.addView(list);
        leftCol.addView(listScroll, new LinearLayout.LayoutParams(-1, 0, 1f));
        split.addView(leftCol, new LinearLayout.LayoutParams(0, -1, 1.38f));

        // Right (42%): Move Detail / Comparison + Crimson Forget / Blue Cancel Actions
        LinearLayout rightCol = new LinearLayout(activity);
        rightCol.setOrientation(LinearLayout.VERTICAL);
        rightCol.setPadding(dp(12), dp(10), dp(12), dp(10));
        rightCol.setBackground(PokeZTheme.glassPanel(activity, 0xff132744, 0xff0a1528, 0xaa38bdf8, 1, 14));

        rightCol.addView(txt(isDeleter ? "MOVE INSPECTOR" : "MOVE COMPARISON", 11f, 0xff93c5fd, true));
        int selMvId = curMoves[selSlot];
        String detailTag = isDeleter ? (isHmMoveId(selMvId) ? "HM MOVE" : "SELECTED MOVE") : "SELECTED MOVE";
        LinearLayout selDetail = buildMoveDetailCard(selMvId, detailTag);
        LinearLayout.LayoutParams sdl = new LinearLayout.LayoutParams(-1, -2);
        sdl.topMargin = dp(8);
        rightCol.addView(selDetail, sdl);

        if (!isDeleter) {
            LinearLayout newDetail = buildMoveDetailCard(newMoveId, "NEW MOVE");
            LinearLayout.LayoutParams ndl = new LinearLayout.LayoutParams(-1, -2);
            ndl.topMargin = dp(8);
            rightCol.addView(newDetail, ndl);
        } else if (isHmMoveId(selMvId)) {
            TextView hmNote = txt("Can also remove HM moves from a Pokémon's moveset.", 11f, 0xffbae6fd, false);
            hmNote.setPadding(dp(4), dp(10), dp(4), 0);
            rightCol.addView(hmNote);
        }

        rightCol.addView(new View(activity), new LinearLayout.LayoutParams(dp(1), 0, 1f));

        JSONObject selMeta = (dexReady && selMvId > 0) ? moveById.get(selMvId) : null;
        String selName = selMeta != null ? selMeta.optString("name", "Slot " + (selSlot + 1)) : ("Slot " + (selSlot + 1));

        boolean hmBlocked = !allowHm && isHmMoveId(selMvId);
        boolean tooFewMoves = isDeleter && moveCount <= 1;
        boolean canForget = selMvId > 0 && !hmBlocked && !tooFewMoves;

        if (tooFewMoves) {
            TextView warn = txt("Must keep at least 1 move", 11f, 0xfffca5a5, true);
            warn.setGravity(Gravity.CENTER);
            warn.setPadding(0, 0, 0, dp(6));
            rightCol.addView(warn);
        } else if (hmBlocked) {
            TextView warn = txt("HM moves cannot be forgotten here", 11f, 0xfffca5a5, true);
            warn.setGravity(Gravity.CENTER);
            warn.setPadding(0, 0, 0, dp(6));
            rightCol.addView(warn);
        }

        TextView forgetBtn = txt("✕  FORGET " + selName.toUpperCase(Locale.ROOT) + "  (A)", 13f, 0xffffffff, true);
        forgetBtn.setGravity(Gravity.CENTER);
        forgetBtn.setPadding(dp(12), dp(11), dp(12), dp(11));
        if (canForget) {
            forgetBtn.setBackground(PokeZTheme.battleGlossCmd(activity, 0xffef4444, 0xffb91c1c, 0xff7f1d1d, 0xfffca5a5, 10));
            forgetBtn.setOnClickListener(v -> {
                PokeZCompanion.nativeWazaOboeForget(selSlot);
                dismissFacilityOverlay();
            });
        } else {
            forgetBtn.setAlpha(0.45f);
            forgetBtn.setBackground(PokeZTheme.glassPanel(activity, 0xff1e293b, 0xff0f172a, 0xff475569, 1, 10));
        }
        rightCol.addView(forgetBtn, new LinearLayout.LayoutParams(-1, -2));

        TextView cancelBtn = txt(isDeleter ? "BACK  (B)" : "CANCEL  (B)", 12.5f, 0xffffffff, true);
        cancelBtn.setGravity(Gravity.CENTER);
        cancelBtn.setPadding(dp(12), dp(10), dp(12), dp(10));
        cancelBtn.setBackground(PokeZTheme.battleGlossCmd(activity, 0xff3b82f6, 0xff1d4ed8, 0xff1e3a8a, 0xff93c5fd, 10));
        cancelBtn.setOnClickListener(v -> {
            PokeZCompanion.nativeWazaOboeCancel();
            dismissFacilityOverlay();
        });
        LinearLayout.LayoutParams cblp = new LinearLayout.LayoutParams(-1, -2);
        cblp.topMargin = dp(7);
        rightCol.addView(cancelBtn, cblp);

        LinearLayout.LayoutParams rclp = new LinearLayout.LayoutParams(0, -1, 1.0f);
        rclp.setMarginStart(dp(12));
        split.addView(rightCol, rclp);

        root.addView(split, slp);
        showFacilityFullscreenCard(root);
    }

    /** Screen 39: Full-Screen Archetype C 60/40 Split Move Relearner & Tutors w/ Heart Scales Badge. */
    private void showWazaOmoidashiOverlay(int sessionId, int[] moves, int selIdx) {
        LinearLayout root = new LinearLayout(activity);
        root.setOrientation(LinearLayout.VERTICAL);
        root.setBackground(PokeZTheme.glassPanel(activity, 0xff0d1b33, 0xff060d1b, 0xff38bdf8, 1, 0));
        root.setPadding(dp(16), dp(12), dp(16), dp(14));

        LinearLayout hdr = new LinearLayout(activity);
        hdr.setOrientation(LinearLayout.HORIZONTAL);
        hdr.setGravity(Gravity.CENTER_VERTICAL);
        hdr.addView(txt("MOVE RELEARNER  ·  Dendemille Town", 15f, 0xffffffff, true),
                new LinearLayout.LayoutParams(0, -2, 1f));

        int heartScales = bagHeartScaleCount();
        LinearLayout hsPill = new LinearLayout(activity);
        hsPill.setOrientation(LinearLayout.HORIZONTAL);
        hsPill.setGravity(Gravity.CENTER_VERTICAL);
        hsPill.setPadding(dp(10), dp(4), dp(10), dp(4));
        hsPill.setBackground(boxBg(0xff3b1630, 0xfff472b6, 1, 10));
        ImageView hsIv = PokeZTheme.heartScaleIconView(activity, 18);
        hsPill.addView(hsIv);
        hsPill.addView(txt("  HEART SCALES: " + heartScales, 11.5f, 0xfffce7f3, true));
        hdr.addView(hsPill);
        root.addView(hdr);

        LinearLayout split = new LinearLayout(activity);
        split.setOrientation(LinearLayout.HORIZONTAL);
        LinearLayout.LayoutParams slp = new LinearLayout.LayoutParams(-1, 0, 1f);
        slp.topMargin = dp(10);

        // Left (58%): Scrollable Move List
        LinearLayout leftCol = new LinearLayout(activity);
        leftCol.setOrientation(LinearLayout.VERTICAL);
        leftCol.setPadding(dp(10), dp(10), dp(10), dp(10));
        leftCol.setBackground(PokeZTheme.glassPanel(activity, 0xff10223e, 0xff081224, 0x8838bdf8, 1, 14));
        leftCol.addView(txt(moves.length + " RELEARNABLE MOVES", 11f, 0xff93c5fd, true));

        ScrollView scroller = new ScrollView(activity);
        LinearLayout list = new LinearLayout(activity);
        list.setOrientation(LinearLayout.VERTICAL);
        for (int i = 0; i < moves.length; i++) {
            final int fi = i;
            boolean isSel = (i == selIdx);
            LinearLayout row = buildFacilityMoveRow(moves[i], isSel, isSel ? "SELECTED" : null, () -> {
                facilitySelectedIdx = fi;
                lastFacilityOverlayKey = "omoi:" + sessionId + ":" + moves.length + ":" + fi;
                showWazaOmoidashiOverlay(sessionId, moves, fi);
            });
            LinearLayout.LayoutParams rlp = new LinearLayout.LayoutParams(-1, -2);
            rlp.topMargin = dp(6);
            list.addView(row, rlp);
        }
        scroller.addView(list);
        leftCol.addView(scroller, new LinearLayout.LayoutParams(-1, 0, 1f));
        split.addView(leftCol, new LinearLayout.LayoutParams(0, -1, 1.38f));

        // Right (42%): Inspector + Cost + Emerald Relearn / Back
        int selMv = moves[selIdx];
        JSONObject selMeta = (dexReady && selMv > 0) ? moveById.get(selMv) : null;
        String selName = selMeta != null ? selMeta.optString("name", "Move #" + selMv) : ("Move #" + selMv);

        LinearLayout rightCol = new LinearLayout(activity);
        rightCol.setOrientation(LinearLayout.VERTICAL);
        rightCol.setPadding(dp(12), dp(10), dp(12), dp(10));
        rightCol.setBackground(PokeZTheme.glassPanel(activity, 0xff132744, 0xff0a1528, 0xaa38bdf8, 1, 14));
        rightCol.addView(txt("MOVE INSPECTOR", 11f, 0xff93c5fd, true));

        LinearLayout detail = buildMoveDetailCard(selMv, "SELECTED");
        LinearLayout.LayoutParams dlp = new LinearLayout.LayoutParams(-1, -2);
        dlp.topMargin = dp(8);
        rightCol.addView(detail, dlp);

        LinearLayout costBox = new LinearLayout(activity);
        costBox.setOrientation(LinearLayout.HORIZONTAL);
        costBox.setGravity(Gravity.CENTER_VERTICAL);
        costBox.setPadding(dp(10), dp(8), dp(10), dp(8));
        costBox.setBackground(boxBg(0xff451a03, 0xfff59e0b, 1, 9));
        costBox.addView(PokeZTheme.heartScaleIconView(activity, 16));
        costBox.addView(txt("  COST: 1 Heart Scale", 12f, 0xfffef08a, true));
        LinearLayout.LayoutParams costLp = new LinearLayout.LayoutParams(-1, -2);
        costLp.topMargin = dp(10);
        rightCol.addView(costBox, costLp);

        rightCol.addView(new View(activity), new LinearLayout.LayoutParams(dp(1), 0, 1f));

        TextView teachBtn = txt("RELEARN " + selName.toUpperCase(Locale.ROOT) + "  (A)", 13f, 0xffffffff, true);
        teachBtn.setGravity(Gravity.CENTER);
        teachBtn.setPadding(dp(12), dp(11), dp(12), dp(11));
        teachBtn.setBackground(PokeZTheme.battleGlossCmd(activity, 0xff22c55e, 0xff15803d, 0xff14532d, 0xff86efac, 10));
        teachBtn.setOnClickListener(v -> {
            PokeZCompanion.nativeWazaOmoidashiSelect(selMv);
            dismissFacilityOverlay();
        });
        rightCol.addView(teachBtn, new LinearLayout.LayoutParams(-1, -2));

        TextView cancelBtn = txt("BACK  (B)", 12.5f, 0xffffffff, true);
        cancelBtn.setGravity(Gravity.CENTER);
        cancelBtn.setPadding(dp(12), dp(10), dp(12), dp(10));
        cancelBtn.setBackground(PokeZTheme.battleGlossCmd(activity, 0xff3b82f6, 0xff1d4ed8, 0xff1e3a8a, 0xff93c5fd, 10));
        cancelBtn.setOnClickListener(v -> {
            PokeZCompanion.nativeWazaOmoidashiCancel();
            dismissFacilityOverlay();
        });
        LinearLayout.LayoutParams cblp = new LinearLayout.LayoutParams(-1, -2);
        cblp.topMargin = dp(7);
        rightCol.addView(cancelBtn, cblp);

        LinearLayout.LayoutParams rclp = new LinearLayout.LayoutParams(0, -1, 1.0f);
        rclp.setMarginStart(dp(12));
        split.addView(rightCol, rclp);

        root.addView(split, slp);
        showFacilityFullscreenCard(root);
    }

    /** Screen 14: Full-Screen Archetype C Adapted X-Menu Battle Maison / Institute Registration. */
    private void showBattlePartySelectOverlay() {
        LinearLayout root = new LinearLayout(activity);
        root.setOrientation(LinearLayout.VERTICAL);
        root.setBackground(PokeZTheme.glassPanel(activity, 0xff0d1b33, 0xff060d1b, 0xff38bdf8, 1, 0));
        root.setPadding(dp(16), dp(12), dp(16), dp(14));

        LinearLayout hdr = new LinearLayout(activity);
        hdr.setOrientation(LinearLayout.HORIZONTAL);
        hdr.setGravity(Gravity.CENTER_VERTICAL);
        hdr.addView(txt("BATTLE MAISON / INSTITUTE  ·  TEAM REGISTRATION", 15f, 0xffffffff, true),
                new LinearLayout.LayoutParams(0, -2, 1f));
        hdr.addView(badge("LV. 50 FLAT RULES", 0xff1d4ed8));
        root.addView(hdr);

        LinearLayout split = new LinearLayout(activity);
        split.setOrientation(LinearLayout.HORIZONTAL);
        LinearLayout.LayoutParams slp = new LinearLayout.LayoutParams(-1, 0, 1f);
        slp.topMargin = dp(10);

        // Left (62%): 2x3 Live Party Grid with ELIGIBLE / RESTRICTED badges
        LinearLayout grid = new LinearLayout(activity);
        grid.setOrientation(LinearLayout.VERTICAL);
        grid.setPadding(dp(10), dp(10), dp(10), dp(10));
        grid.setBackground(PokeZTheme.glassPanel(activity, 0xff10223e, 0xff081224, 0x8838bdf8, 1, 14));
        JSONArray party = lastLiveObj != null ? lastLiveObj.optJSONArray("party") : null;

        for (int r = 0; r < 2; r++) {
            LinearLayout row = new LinearLayout(activity);
            row.setOrientation(LinearLayout.HORIZONTAL);
            if (r > 0) row.setPadding(0, dp(8), 0, 0);
            for (int c = 0; c < 3; c++) {
                int idx = r * 3 + c;
                if (party != null && idx < party.length()) {
                    JSONObject mon = party.optJSONObject(idx);
                    boolean isEgg = mon != null && mon.optBoolean("is_egg");
                    int sp = mon != null ? mon.optInt("species") : 0;
                    int hp = mon != null ? mon.optInt("hp") : 0;
                    int hpMax = mon != null ? Math.max(1, mon.optInt("hp_max", 1)) : 1;
                    int gender = mon != null ? mon.optInt("gender", 2) : 2;
                    boolean restricted = isEgg || isFacilityRestrictedSpecies(sp);
                    JSONObject spObj = speciesById.get(sp);
                    int t1 = spObj != null ? spObj.optInt("t1", 0) : 0;
                    int typeC = (t1 >= 0 && t1 < TYPE_COLORS.length) ? TYPE_COLORS[t1] : KALOS_BLUE;
                    String monName = isEgg ? "Egg" : (spObj != null ? spObj.optString("name", "#" + sp) : ("#" + sp));
                    String gSym = isEgg ? "" : (gender == 0 ? " ♂" : (gender == 1 ? " ♀" : ""));

                    LinearLayout card = new LinearLayout(activity);
                    card.setOrientation(LinearLayout.VERTICAL);
                    card.setPadding(dp(9), dp(8), dp(9), dp(8));
                    card.setBackground(PokeZTheme.glassPanel(activity,
                            restricted ? 0xff2b141a : 0xff16294b,
                            restricted ? 0xff160a0e : 0xff0c182f,
                            restricted ? 0xffef4444 : typeC, 1, 11));

                    LinearLayout topR = new LinearLayout(activity);
                    topR.setOrientation(LinearLayout.HORIZONTAL);
                    topR.setGravity(Gravity.CENTER_VERTICAL);
                    topR.addView(PokeZSprites.pokemonIconView(activity, isEgg ? 0 : sp, 38, typeC));
                    LinearLayout meta = new LinearLayout(activity);
                    meta.setOrientation(LinearLayout.VERTICAL);
                    meta.setPadding(dp(6), 0, 0, 0);
                    TextView nTv = txt(monName + gSym, 12.5f, 0xffffffff, true);
                    nTv.setSingleLine(true);
                    nTv.setEllipsize(TextUtils.TruncateAt.END);
                    meta.addView(nTv);
                    meta.addView(txt(isEgg ? "EGG" : ("Lv." + mon.optInt("level")), 10.5f, 0xff93c5fd, false));
                    topR.addView(meta, new LinearLayout.LayoutParams(0, -2, 1f));
                    card.addView(topR);

                    if (!isEgg) {
                        LinearLayout hlp = new LinearLayout(activity);
                        hlp.setPadding(0, dp(6), 0, dp(4));
                        hlp.addView(makeHpBar(hp, hpMax, 5));
                        card.addView(hlp);
                    }
                    card.addView(new View(activity), new LinearLayout.LayoutParams(dp(1), 0, 1f));

                    LinearLayout bRow = new LinearLayout(activity);
                    bRow.setGravity(Gravity.END);
                    bRow.addView(badge(restricted ? "RESTRICTED" : "ELIGIBLE", restricted ? 0xffdc2626 : 0xff15803d));
                    card.addView(bRow);

                    LinearLayout.LayoutParams clp = new LinearLayout.LayoutParams(0, -1, 1f);
                    if (c > 0) clp.setMarginStart(dp(8));
                    row.addView(card, clp);
                } else {
                    LinearLayout empty = new LinearLayout(activity);
                    empty.setGravity(Gravity.CENTER);
                    empty.setBackground(PokeZTheme.recessedSlot(activity, 11));
                    empty.addView(txt("Empty", 11f, 0xff475569, true));
                    LinearLayout.LayoutParams elp = new LinearLayout.LayoutParams(0, -1, 1f);
                    if (c > 0) elp.setMarginStart(dp(8));
                    row.addView(empty, elp);
                }
            }
            grid.addView(row, new LinearLayout.LayoutParams(-1, 0, 1f));
        }
        split.addView(grid, new LinearLayout.LayoutParams(0, -1, 1.55f));

        // Right (38%): Facility Rules + Source Selection Action Stack
        LinearLayout rightCol = new LinearLayout(activity);
        rightCol.setOrientation(LinearLayout.VERTICAL);
        rightCol.setPadding(dp(12), dp(10), dp(12), dp(10));
        rightCol.setBackground(PokeZTheme.glassPanel(activity, 0xff132744, 0xff0a1528, 0xaa38bdf8, 1, 14));

        rightCol.addView(txt("FACILITY RULES & TEAM", 11.5f, 0xff93c5fd, true));
        LinearLayout rulesBox = new LinearLayout(activity);
        rulesBox.setOrientation(LinearLayout.VERTICAL);
        rulesBox.setPadding(dp(10), dp(8), dp(10), dp(8));
        rulesBox.setBackground(PokeZTheme.recessedSlot(activity, 10));
        rulesBox.addView(txt("Level Cap: Auto Lv. 50 Flat Rules\nNo duplicate species or held items.\nSpecial Mythical/Box Legendaries restricted.",
                11f, 0xffcbd5e1, false));
        LinearLayout.LayoutParams rblp = new LinearLayout.LayoutParams(-1, -2);
        rblp.topMargin = dp(8);
        rightCol.addView(rulesBox, rblp);

        rightCol.addView(new View(activity), new LinearLayout.LayoutParams(dp(1), 0, 1f));

        final String[] labels = {"ENTER WITH PARTY  (A)", "USE BATTLE BOX", "VIEW FACILITY RULES", "BACK  (B)"};
        final int[] tops = {0xff22c55e, 0xff3b82f6, 0xfff59e0b, 0xff475569};
        final int[] bots = {0xff15803d, 0xff1d4ed8, 0xffb45309, 0xff334155};
        final int[] rims = {0xff86efac, 0xff93c5fd, 0xfffde68a, 0xff94a3b8};

        for (int i = 0; i < labels.length; i++) {
            final int choice = i;
            TextView pill = txt(labels[i], 12.5f, 0xffffffff, true);
            pill.setGravity(Gravity.CENTER);
            pill.setPadding(dp(10), dp(10), dp(10), dp(10));
            pill.setBackground(PokeZTheme.battleGlossCmd(activity, tops[i], bots[i], 0xff0f172a, rims[i], 9));
            pill.setOnClickListener(v -> {
                PokeZCompanion.nativeBattlePartySelect(choice);
                dismissFacilityOverlay();
            });
            LinearLayout.LayoutParams plp = new LinearLayout.LayoutParams(-1, -2);
            if (i > 0) plp.topMargin = dp(7);
            rightCol.addView(pill, plp);
        }

        LinearLayout.LayoutParams rclp = new LinearLayout.LayoutParams(0, -1, 1.0f);
        rclp.setMarginStart(dp(12));
        split.addView(rightCol, rclp);

        root.addView(split, slp);
        showFacilityFullscreenCard(root);
    }

    void dismissBattlePartyOverlay() {
        lastBattlePartyKey = "";
        battlePartySummaryOpen = false;
        Dialog d = battlePartyDialog;
        battlePartyDialog = null;
        if (d != null) {
            try {
                if (d.isShowing()) d.dismiss();
            } catch (Exception ignored) {
            }
        }
        syncOverlaySoftPause();
    }

    void dismissBattleMoveForgetOverlay() {
        lastMoveForgetKey = "";
        Dialog d = battleMoveForgetDialog;
        battleMoveForgetDialog = null;
        if (d != null) {
            try {
                if (d.isShowing()) d.dismiss();
            } catch (Exception ignored) {
            }
        }
        syncOverlaySoftPause();
    }

    /** Full-Screen Custom Move Forget Selector driven by DllBattle PollWazaSelect hook. */
    private void showBattleMoveForgetOverlay() {
        if (activity.isFinishing() || activity.isDestroyed()) return;
        JSONArray party = lastLiveObj != null ? lastLiveObj.optJSONArray("party") : null;
        int pLen = party != null ? party.length() : 0;
        int activeIdx = getActiveBattlePartyIdx(lastLiveObj);
        JSONObject learnMon = lastLiveObj != null ? lastLiveObj.optJSONObject("pending_learn_mon") : null;
        int learnSlot = lastLiveObj != null ? lastLiveObj.optInt("pending_learn_slot", -1) : -1;
        boolean hasDirectLearnMon = learnMon != null && learnMon.optInt("species", 0) > 0;
        if (!hasDirectLearnMon && (learnSlot < 0 || learnSlot >= pLen)) {
            if (uiSceneCode == 18) {
                return;
            }
            learnSlot = activeIdx >= 0 ? activeIdx : 0;
        }
        int newMvId = lastLiveObj != null ? lastLiveObj.optInt("pending_learn_move_id", 0) : 0;
        JSONObject mon = (party != null && learnSlot >= 0 && learnSlot < pLen)
                ? party.optJSONObject(learnSlot) : null;
        JSONArray directMoves = hasDirectLearnMon ? learnMon.optJSONArray("moves") : null;
        JSONArray mvs = mon != null ? mon.optJSONArray("moves") : null;
        int selIdx = Math.max(0, Math.min(3, moveForgetSelectedIdx));

        int keySp = hasDirectLearnMon ? learnMon.optInt("species", 0) : (mon != null ? mon.optInt("species", 0) : 0);
        int keyLvl = hasDirectLearnMon ? learnMon.optInt("level", 1) : (mon != null ? mon.optInt("level", 1) : 1);
        String movesKey = directMoves != null ? directMoves.toString() : (mvs != null ? mvs.toString() : "");
        String key = keySp + ":" + keyLvl + ":" + learnSlot + ":" + newMvId + ":" + selIdx + ":" + movesKey;
        if (key.equals(lastMoveForgetKey) && battleMoveForgetDialog != null && battleMoveForgetDialog.isShowing()) {
            return;
        }
        lastMoveForgetKey = key;

        LinearLayout root = new LinearLayout(activity);
        root.setOrientation(LinearLayout.VERTICAL);
        root.setBackground(PokeZTheme.glassPanel(activity, 0xff0d1b33, 0xff060d1b, 0xff38bdf8, 1, 0));
        root.setPadding(dp(16), dp(12), dp(16), dp(14));

        // Top Header
        LinearLayout hdr = new LinearLayout(activity);
        hdr.setOrientation(LinearLayout.HORIZONTAL);
        hdr.setGravity(Gravity.CENTER_VERTICAL);
        hdr.addView(txt("LEARN NEW MOVE  ·  Choose a move to forget", 15f, 0xffffffff, true),
                new LinearLayout.LayoutParams(0, -2, 1f));
        TextView rawBtn = actionPill("3DS Screen", 0xff1e293b, 0xff64748b, () -> {
            PokeZSfx.playSelect();
            PokeZCompanion.nativeSetRawBottomScreen(true);
        });
        LinearLayout.LayoutParams rawLp = new LinearLayout.LayoutParams(-2, -2);
        rawLp.setMarginEnd(dp(8));
        hdr.addView(rawBtn, rawLp);
        TextView cancelTop = txt("Don't Learn  (B)", 12.5f, 0xffffffff, true);
        cancelTop.setPadding(dp(14), dp(7), dp(14), dp(7));
        cancelTop.setBackground(PokeZTheme.battleGlossCmd(activity, 0xff3b82f6, 0xff1d4ed8, 0xff1e3a8a, 0xff93c5fd, 9));
        cancelTop.setOnClickListener(v -> {
            PokeZSfx.playCancel();
            wazaForgetSentAtMs = SystemClock.uptimeMillis();
            dismissBattleMoveForgetOverlay();
            PokeZCompanion.nativeUiAction(89);
        });
        hdr.addView(cancelTop);
        root.addView(hdr);

        LinearLayout split = new LinearLayout(activity);
        split.setOrientation(LinearLayout.HORIZONTAL);
        LinearLayout.LayoutParams slp = new LinearLayout.LayoutParams(-1, 0, 1f);
        slp.topMargin = dp(10);

        // Left (~44%): Learning Pokémon summary + Highlighted NEW MOVE card + Confirm button
        LinearLayout leftCol = new LinearLayout(activity);
        leftCol.setOrientation(LinearLayout.VERTICAL);
        leftCol.setPadding(dp(12), dp(10), dp(12), dp(10));
        leftCol.setBackground(PokeZTheme.glassPanel(activity, 0xff132744, 0xff0a1528, 0xaa38bdf8, 1, 14));

        int sp = hasDirectLearnMon ? learnMon.optInt("species") : (mon != null ? mon.optInt("species") : 0);
        int form = hasDirectLearnMon ? learnMon.optInt("form", 0) : (mon != null ? mon.optInt("form", 0) : 0);
        boolean shiny = hasDirectLearnMon ? learnMon.optBoolean("is_shiny") : (mon != null && mon.optBoolean("is_shiny"));
        int lvl = hasDirectLearnMon ? learnMon.optInt("level", 1) : (mon != null ? mon.optInt("level", 1) : 1);
        int gender = hasDirectLearnMon && learnMon.optInt("gender", 2) != 2
                ? learnMon.optInt("gender", 2)
                : (mon != null ? mon.optInt("gender", 2) : 2);
        JSONObject spObj = speciesById.get(sp);
        int t1 = spObj != null ? spObj.optInt("t1", 0) : 0;
        int t2 = spObj != null ? spObj.optInt("t2", 255) : 255;
        int monTypeColor = (t1 >= 0 && t1 < TYPE_COLORS.length) ? TYPE_COLORS[t1] : KALOS_BLUE;
        String monName = (shiny ? "★ " : "")
                + (spObj != null ? spObj.optString("name", "#" + sp) : (sp > 0 ? "#" + sp : "Pokémon"));
        String gSym = gender == 0 ? " ♂" : (gender == 1 ? " ♀" : "");

        LinearLayout monCard = new LinearLayout(activity);
        monCard.setOrientation(LinearLayout.HORIZONTAL);
        monCard.setGravity(Gravity.CENTER_VERTICAL);
        monCard.setPadding(dp(10), dp(8), dp(10), dp(8));
        monCard.setBackground(PokeZTheme.recessedSlot(activity, 11));
        ImageView monIv = sp > 0
                ? PokeZSprites.pokemonModelView(activity, sp, form, gender == 1, shiny, 76, -14, monTypeColor)
                : PokeZSprites.pokemonIconView(activity, 0, 60, KALOS_BLUE);
        monCard.addView(monIv, new LinearLayout.LayoutParams(dp(76), dp(76)));

        LinearLayout monInfo = new LinearLayout(activity);
        monInfo.setOrientation(LinearLayout.VERTICAL);
        monInfo.setPadding(dp(10), 0, 0, 0);
        TextView mnTv = txt(monName + gSym, 16.5f, 0xffffffff, true);
        mnTv.setSingleLine(true);
        mnTv.setEllipsize(TextUtils.TruncateAt.END);
        monInfo.addView(mnTv);
        LinearLayout metaRow = new LinearLayout(activity);
        metaRow.setOrientation(LinearLayout.HORIZONTAL);
        metaRow.setGravity(Gravity.CENTER_VERTICAL);
        metaRow.setPadding(0, dp(4), 0, 0);
        metaRow.addView(txt("Lv." + lvl + "  ", 12.5f, 0xff7dd3fc, true));
        if (sp > 0 && t1 >= 0 && t1 < TYPE_SHORT.length) {
            metaRow.addView(badge(TYPE_SHORT[t1], TYPE_COLORS[t1]));
        }
        if (sp > 0 && t2 >= 0 && t2 < TYPE_SHORT.length && t2 != t1) {
            TextView b2 = badge(TYPE_SHORT[t2], TYPE_COLORS[t2]);
            LinearLayout.LayoutParams b2lp = new LinearLayout.LayoutParams(-2, -2);
            b2lp.setMarginStart(dp(4));
            metaRow.addView(b2, b2lp);
        }
        monInfo.addView(metaRow);
        monInfo.addView(txt("Select 1 of the 4 moves on the right to replace.", 11f, 0xffcbd5e1, false));
        monCard.addView(monInfo, new LinearLayout.LayoutParams(0, -2, 1f));
        leftCol.addView(monCard, new LinearLayout.LayoutParams(-1, -2));

        LinearLayout newCard = newMvId > 0
                ? buildMoveDetailCard(newMvId, "NEW MOVE")
                : new LinearLayout(activity);
        if (newMvId <= 0) {
            newCard.setOrientation(LinearLayout.VERTICAL);
            newCard.setPadding(dp(12), dp(10), dp(12), dp(10));
            newCard.setBackground(PokeZTheme.recessedSlot(activity, 12));
            newCard.addView(txt("Loading new move data…", 13f, 0xff94a3b8, true));
        }
        LinearLayout.LayoutParams nclp = new LinearLayout.LayoutParams(-1, -2);
        nclp.topMargin = dp(10);
        leftCol.addView(newCard, nclp);

        leftCol.addView(new View(activity), new LinearLayout.LayoutParams(dp(1), 0, 1f));

        JSONObject newMeta = (dexReady && newMvId > 0) ? moveById.get(newMvId) : null;
        String newMvName = newMeta != null
                ? newMeta.optString("name", "Move #" + newMvId)
                : (newMvId > 0 ? ("Move #" + newMvId) : "New Move");
        JSONObject directSelMv = (directMoves != null && selIdx < directMoves.length())
                ? directMoves.optJSONObject(selIdx) : null;
        int selMvId = directSelMv != null
                ? directSelMv.optInt("id", 0)
                : ((mvs != null && selIdx < mvs.length()) ? mvs.optInt(selIdx, 0) : 0);
        JSONObject selMeta = (dexReady && selMvId > 0) ? moveById.get(selMvId) : null;
        String selMvName = selMeta != null
                ? selMeta.optString("name", "Move #" + selMvId)
                : (selMvId > 0 ? ("Move #" + selMvId) : ("Slot " + (selIdx + 1)));

        TextView confirmBtn = txt("FORGET " + selMvName + " & LEARN " + newMvName + "  (A)",
                14f, 0xffffffff, true);
        confirmBtn.setGravity(Gravity.CENTER);
        confirmBtn.setPadding(dp(12), dp(13), dp(12), dp(13));
        confirmBtn.setBackground(PokeZTheme.battleGlossCmd(activity, 0xff22c55e, 0xff15803d, 0xff14532d, 0xff86efac, 10));
        confirmBtn.setOnClickListener(v -> {
            PokeZSfx.playDecide();
            wazaForgetSentAtMs = SystemClock.uptimeMillis();
            dismissBattleMoveForgetOverlay();
            PokeZCompanion.nativeUiAction(85 + selIdx);
        });
        LinearLayout.LayoutParams cblp = new LinearLayout.LayoutParams(-1, -2);
        cblp.topMargin = dp(10);
        leftCol.addView(confirmBtn, cblp);

        split.addView(leftCol, new LinearLayout.LayoutParams(0, -1, 0.92f));

        // Right (~56%): 4 Current Moves to choose from
        LinearLayout rightCol = new LinearLayout(activity);
        rightCol.setOrientation(LinearLayout.VERTICAL);
        rightCol.setPadding(dp(12), dp(10), dp(12), dp(10));
        rightCol.setBackground(PokeZTheme.glassPanel(activity, 0xff10223e, 0xff081224, 0x8838bdf8, 1, 14));

        JSONObject pBtl = lastLiveObj != null ? lastLiveObj.optJSONObject("player_battler") : null;
        JSONArray btlMoves = (learnSlot == activeIdx && pBtl != null) ? pBtl.optJSONArray("moves") : null;

        for (int m = 0; m < 4; m++) {
            final int slotIdx = m;
            JSONObject directMv = (directMoves != null && m < directMoves.length()) ? directMoves.optJSONObject(m) : null;
            int mvId = directMv != null ? directMv.optInt("id", 0) : 0;
            if (mvId <= 0) mvId = (mvs != null && m < mvs.length()) ? mvs.optInt(m, 0) : 0;
            JSONObject btlMv = directMv != null ? directMv
                    : ((btlMoves != null && m < btlMoves.length()) ? btlMoves.optJSONObject(m) : null);
            if (mvId <= 0 && btlMv != null) mvId = btlMv.optInt("id", 0);

            JSONObject mvMeta = (dexReady && mvId > 0) ? moveById.get(mvId) : null;
            int mvType = mvMeta != null ? mvMeta.optInt("t", 0) : 0;
            int mvCat = mvMeta != null ? mvMeta.optInt("cat", 1) : 1;
            int pwr = mvMeta != null ? mvMeta.optInt("pwr", 0) : 0;
            int acc = mvMeta != null ? mvMeta.optInt("acc", 0) : 0;
            int maxPp = mvMeta != null ? mvMeta.optInt("pp", 0) : 0;
            int curPp = (btlMv != null && btlMv.optInt("id", 0) == mvId)
                    ? btlMv.optInt("pp", maxPp) : maxPp;
            if (btlMv != null && btlMv.optInt("id", 0) == mvId && btlMv.optInt("pp_max", 0) > 0) {
                maxPp = btlMv.optInt("pp_max", maxPp);
            }
            int tCol = (mvType >= 0 && mvType < TYPE_COLORS.length) ? TYPE_COLORS[mvType] : KALOS_BLUE;
            String tShort = (mvType >= 0 && mvType < TYPE_SHORT.length) ? TYPE_SHORT[mvType] : "---";
            String catName = mvCat == 0 ? "Status" : (mvCat == 2 ? "Special" : "Physical");
            String mName = mvMeta != null ? mvMeta.optString("name", "Move #" + mvId)
                    : (mvId > 0 ? ("Move #" + mvId) : ("Move Slot " + (m + 1)));
            boolean isSel = (m == selIdx);

            LinearLayout mc = new LinearLayout(activity);
            mc.setOrientation(LinearLayout.VERTICAL);
            mc.setGravity(Gravity.CENTER_VERTICAL);
            mc.setPadding(dp(12), dp(10), dp(12), dp(10));
            mc.setBackground(PokeZTheme.glassPanel(activity,
                    isSel ? 0xff1e3a5f : 0xff16294b,
                    isSel ? 0xff122744 : 0xff0d182d,
                    isSel ? 0xfffacc15 : tCol,
                    isSel ? 2 : 1,
                    11));
            mc.setOnClickListener(v -> {
                if (moveForgetSelectedIdx == slotIdx) {
                    PokeZSfx.playDecide();
                    wazaForgetSentAtMs = SystemClock.uptimeMillis();
                    dismissBattleMoveForgetOverlay();
                    PokeZCompanion.nativeUiAction(85 + slotIdx);
                } else {
                    PokeZSfx.playSelect();
                    moveForgetSelectedIdx = slotIdx;
                    lastMoveForgetKey = "";
                    showBattleMoveForgetOverlay();
                }
            });

            LinearLayout topR = new LinearLayout(activity);
            topR.setOrientation(LinearLayout.HORIZONTAL);
            topR.setGravity(Gravity.CENTER_VERTICAL);
            View emb = PokeZTheme.typeEmblemView(activity, mvType, 22);
            LinearLayout.LayoutParams embLp = (LinearLayout.LayoutParams) emb.getLayoutParams();
            embLp.setMarginEnd(dp(8));
            topR.addView(emb, embLp);

            TextView nameTv = txt(mName, 15.5f, 0xffffffff, true);
            nameTv.setSingleLine(true);
            nameTv.setEllipsize(TextUtils.TruncateAt.END);
            topR.addView(nameTv, new LinearLayout.LayoutParams(0, -2, 1f));

            if (isSel) {
                TextView sb = badge("FORGET?", 0xffca8a04);
                LinearLayout.LayoutParams sblp = new LinearLayout.LayoutParams(-2, -2);
                sblp.setMarginEnd(dp(5));
                topR.addView(sb, sblp);
            }
            topR.addView(badge(tShort, tCol));
            ImageView catIv = PokeZTheme.moveCategoryIconView(activity, mvCat, 15);
            LinearLayout.LayoutParams cilp = (LinearLayout.LayoutParams) catIv.getLayoutParams();
            cilp.setMarginStart(dp(6));
            topR.addView(catIv, cilp);
            mc.addView(topR);

            LinearLayout subR = new LinearLayout(activity);
            subR.setOrientation(LinearLayout.HORIZONTAL);
            subR.setGravity(Gravity.CENTER_VERTICAL);
            subR.setPadding(0, dp(5), 0, 0);
            subR.addView(txt(
                    catName
                            + "  ·  PWR " + (pwr > 0 ? pwr : "—")
                            + "  ·  ACC " + (acc > 0 ? acc + "%" : "—")
                            + "  ·  PP " + (maxPp > 0 ? (curPp + "/" + maxPp) : "—"),
                    12f, 0xffe2e8f0, true),
                    new LinearLayout.LayoutParams(0, -2, 1f));
            if (isSel) {
                subR.addView(txt("Tap again to confirm", 11f, 0xfffde047, true));
            }
            mc.addView(subR);

            String mDesc = (dexReady && mvId > 0) ? moveDescs.get(mvId) : null;
            if (mDesc != null && !mDesc.isEmpty()) {
                TextView dTv = txt(mDesc, 11f, 0xff94a3b8, false);
                dTv.setMaxLines(2);
                dTv.setEllipsize(TextUtils.TruncateAt.END);
                dTv.setPadding(0, dp(4), 0, 0);
                mc.addView(dTv);
            }

            LinearLayout.LayoutParams mlp = new LinearLayout.LayoutParams(-1, 0, 1f);
            if (m > 0) mlp.topMargin = dp(8);
            rightCol.addView(mc, mlp);
        }

        LinearLayout.LayoutParams rclp = new LinearLayout.LayoutParams(0, -1, 1.08f);
        rclp.setMarginStart(dp(12));
        split.addView(rightCol, rclp);
        root.addView(split, slp);

        replacingOverlayDialog = true;
        Dialog prev = battleMoveForgetDialog;
        battleMoveForgetDialog = null;
        if (prev != null) {
            try {
                if (prev.isShowing()) prev.dismiss();
            } catch (Exception ignored) {
            }
        }
        setHudSoftPause(true);
        Dialog d = PokeZTheme.createFullscreenDialog(activity, root, 0xee070f1d);
        d.setCancelable(false);
        d.setOnDismissListener(dlg -> syncOverlaySoftPause());
        d.setOnKeyListener((dlg, code, ev) -> {
            if (ev.getAction() == KeyEvent.ACTION_UP
                    && (code == KeyEvent.KEYCODE_BUTTON_B || code == KeyEvent.KEYCODE_BACK)) {
                PokeZSfx.playCancel();
                wazaForgetSentAtMs = SystemClock.uptimeMillis();
                dismissBattleMoveForgetOverlay();
                PokeZCompanion.nativeUiAction(89);
                return true;
            }
            return false;
        });
        d.show();
        battleMoveForgetDialog = d;
        replacingOverlayDialog = false;
        syncOverlaySoftPause();
    }

    /** Screen 34: Full-Screen Adapted Battle Party Grid + Live Move/Item Inspector + Summary View. */
    private void showBattlePartyOverlay() {
        if (activity.isFinishing() || activity.isDestroyed()) return;
        JSONArray party = lastLiveObj != null ? lastLiveObj.optJSONArray("party") : null;
        int pLen = party != null ? party.length() : 0;
        int activeMask = getActiveBattlePartyMask(lastLiveObj);
        if (pLen > 0 && battlePartySelectedIdx >= pLen) battlePartySelectedIdx = 0;
        String key = uiBattlePromptState + ":" + activeMask + ":" + battlePartySelectedIdx + ":"
                + (battlePartySummaryOpen ? 1 : 0) + ":" + (party != null ? party.toString().hashCode() : 0);
        if (key.equals(lastBattlePartyKey) && battlePartyDialog != null && battlePartyDialog.isShowing()) {
            return;
        }
        lastBattlePartyKey = key;

        LinearLayout root = new LinearLayout(activity);
        root.setOrientation(LinearLayout.VERTICAL);
        root.setBackground(PokeZTheme.glassPanel(activity, 0xff0d1b33, 0xff060d1b, 0xff38bdf8, 1, 0));
        root.setPadding(dp(16), dp(12), dp(16), dp(14));

        // Top Header
        LinearLayout hdr = new LinearLayout(activity);
        hdr.setOrientation(LinearLayout.HORIZONTAL);
        hdr.setGravity(Gravity.CENTER_VERTICAL);
        String title = uiBattlePromptState == 3 ? "FORCED SWITCH  ·  Choose next Pokémon"
                : uiBattlePromptState == 4 ? "SHIFT SWITCH  ·  Choose Pokémon to switch in"
                : "BATTLE PARTY  ·  Choose a Pokémon to switch in";
        hdr.addView(txt(title, 15f, 0xffffffff, true), new LinearLayout.LayoutParams(0, -2, 1f));
        if (uiBattlePromptState != 3) {
            TextView backTop = txt("← Back to Battle  (B)", 12f, 0xffffffff, true);
            backTop.setPadding(dp(12), dp(7), dp(12), dp(7));
            backTop.setBackground(PokeZTheme.battleGlossCmd(activity, 0xff3b82f6, 0xff1d4ed8, 0xff1e3a8a, 0xff93c5fd, 9));
            backTop.setOnClickListener(v -> {
                PokeZSfx.playCancel();
                if (uiBattlePromptState == 4) {
                    PokeZCompanion.nativeUiAction(79);
                }
                battlePartyOpen = false;
                dismissBattlePartyOverlay();
            });
            hdr.addView(backTop);
        }
        root.addView(hdr);

        LinearLayout split = new LinearLayout(activity);
        split.setOrientation(LinearLayout.HORIZONTAL);
        LinearLayout.LayoutParams slp = new LinearLayout.LayoutParams(-1, 0, 1f);
        slp.topMargin = dp(10);

        // Left (62%): 2x3 Live Party Grid
        LinearLayout grid = new LinearLayout(activity);
        grid.setOrientation(LinearLayout.VERTICAL);
        grid.setPadding(dp(10), dp(10), dp(10), dp(10));
        grid.setBackground(PokeZTheme.glassPanel(activity, 0xff10223e, 0xff081224, 0x8838bdf8, 1, 14));

        for (int r = 0; r < 2; r++) {
            LinearLayout row = new LinearLayout(activity);
            row.setOrientation(LinearLayout.HORIZONTAL);
            if (r > 0) row.setPadding(0, dp(8), 0, 0);
            for (int c = 0; c < 3; c++) {
                final int idx = r * 3 + c;
                if (party != null && idx < pLen) {
                    JSONObject mon = party.optJSONObject(idx);
                    boolean isEgg = mon != null && mon.optBoolean("is_egg");
                    boolean isSel = (idx == battlePartySelectedIdx);
                    int sp = mon != null ? mon.optInt("species") : 0;
                    int form = mon != null ? mon.optInt("form", 0) : 0;
                    boolean shiny = mon != null && mon.optBoolean("is_shiny");
                    int hp = mon != null ? mon.optInt("hp") : 0;
                    int hpMax = mon != null ? Math.max(1, mon.optInt("hp_max", 1)) : 1;
                    int gender = mon != null ? mon.optInt("gender", 2) : 2;
                    int heldId = mon != null ? mon.optInt("held_item", 0) : 0;
                    JSONObject spObj = speciesById.get(sp);
                    int t1 = spObj != null ? spObj.optInt("t1", 0) : 0;
                    int t2 = spObj != null ? spObj.optInt("t2", 255) : 255;
                    int typeC = (t1 >= 0 && t1 < TYPE_COLORS.length) ? TYPE_COLORS[t1] : KALOS_BLUE;
                    String monName = isEgg ? "Egg" : ((shiny ? "★ " : "") + (spObj != null ? spObj.optString("name", "#" + sp) : ("#" + sp)));
                    String gSym = isEgg ? "" : (gender == 0 ? " ♂" : (gender == 1 ? " ♀" : ""));

                    LinearLayout card = new LinearLayout(activity);
                    card.setOrientation(LinearLayout.VERTICAL);
                    card.setPadding(dp(11), dp(9), dp(11), dp(9));
                    int rim = isSel ? 0xff38bdf8 : (hp == 0 && !isEgg ? 0xffef4444 : typeC);
                    card.setBackground(PokeZTheme.glassPanel(activity,
                            isSel ? 0xff1e3a5f : (hp == 0 && !isEgg ? 0xff2b141a : 0xff152642),
                            isSel ? 0xff122744 : (hp == 0 && !isEgg ? 0xff160a0e : 0xff0c182f),
                            rim, isSel ? 2 : 1, 11));
                    card.setOnClickListener(v -> {
                        PokeZSfx.playSelect();
                        battlePartySelectedIdx = idx;
                        battlePartySummaryOpen = false;
                        lastBattlePartyKey = "";
                        showBattlePartyOverlay();
                    });

                    // Header row: Full Pokémon Name + gender across full card width
                    TextView nTv = txt(monName + gSym, 15f, 0xffffffff, true);
                    nTv.setSingleLine(true);
                    nTv.setEllipsize(TextUtils.TruncateAt.END);
                    card.addView(nTv, new LinearLayout.LayoutParams(-1, -2));

                    // Sub row: Level left, type badges + status pill right
                    LinearLayout subR = new LinearLayout(activity);
                    subR.setOrientation(LinearLayout.HORIZONTAL);
                    subR.setGravity(Gravity.CENTER_VERTICAL);
                    subR.setPadding(0, dp(3), 0, 0);
                    subR.addView(txt(isEgg ? "EGG" : ("Lv." + mon.optInt("level")), 12.5f, 0xff7dd3fc, true));
                    subR.addView(new View(activity), new LinearLayout.LayoutParams(dp(4), 1, 1f));
                    if (!isEgg && t1 >= 0 && t1 < TYPE_SHORT.length) {
                        subR.addView(badge(TYPE_SHORT[t1], TYPE_COLORS[t1]));
                    }
                    if (!isEgg && t2 >= 0 && t2 < TYPE_SHORT.length && t2 != t1) {
                        TextView b2 = badge(TYPE_SHORT[t2], TYPE_COLORS[t2]);
                        LinearLayout.LayoutParams b2lp = new LinearLayout.LayoutParams(-2, -2);
                        b2lp.setMarginStart(dp(4));
                        subR.addView(b2, b2lp);
                    }
                    boolean isActiveInBattle = ((activeMask & (1 << idx)) != 0) && !isEgg && hp > 0;
                    if (isActiveInBattle) {
                        TextView stB = badge("IN BATTLE", 0xff15803d);
                        LinearLayout.LayoutParams stLp = new LinearLayout.LayoutParams(-2, -2);
                        stLp.setMarginStart(dp(4));
                        subR.addView(stB, stLp);
                    } else if (!isEgg && hp == 0) {
                        TextView stB = badge("FNT", 0xffdc2626);
                        LinearLayout.LayoutParams stLp = new LinearLayout.LayoutParams(-2, -2);
                        stLp.setMarginStart(dp(4));
                        subR.addView(stB, stLp);
                    } else if (isSel) {
                        TextView stB = badge("SELECTED", 0xff0284c7);
                        LinearLayout.LayoutParams stLp = new LinearLayout.LayoutParams(-2, -2);
                        stLp.setMarginStart(dp(4));
                        subR.addView(stB, stLp);
                    }
                    card.addView(subR);

                    // Center 3D model / egg visual showcase
                    LinearLayout heroStage = new LinearLayout(activity);
                    heroStage.setGravity(Gravity.CENTER);
                    ImageView heroIv = isEgg
                            ? PokeZSprites.pokemonIconView(activity, 0, 68, typeC)
                            : PokeZSprites.pokemonModelView(activity, sp, form, gender == 1, shiny, 96, -18, typeC);
                    heroStage.addView(heroIv, new LinearLayout.LayoutParams(dp(96), dp(96)));
                    card.addView(heroStage, new LinearLayout.LayoutParams(-1, 0, 1f));

                    // Footer: full-width 7dp HP bar + exact HP / Held Item telemetry
                    if (!isEgg) {
                        LinearLayout hlp = new LinearLayout(activity);
                        hlp.setPadding(0, dp(4), 0, dp(4));
                        hlp.addView(makeHpBar(hp, hpMax, 7));
                        card.addView(hlp);
                    }
                    LinearLayout footRow = new LinearLayout(activity);
                    footRow.setOrientation(LinearLayout.HORIZONTAL);
                    footRow.setGravity(Gravity.CENTER_VERTICAL);
                    footRow.addView(txt(isEgg ? "Mystery Egg" : ("HP " + hp + "/" + hpMax), 12f, 0xffe2e8f0, true));
                    footRow.addView(new View(activity), new LinearLayout.LayoutParams(dp(6), 1, 1f));
                    String heldNm = heldId > 0 ? itemNames.get(heldId) : null;
                    if (!isEgg && heldNm != null && !heldNm.isEmpty()) {
                        TextView hTv = txt(heldNm, 11f, 0xfffef08a, true);
                        hTv.setSingleLine(true);
                        hTv.setEllipsize(TextUtils.TruncateAt.END);
                        footRow.addView(hTv);
                    } else if (!isEgg) {
                        footRow.addView(txt(hp > 0 ? "Ready" : "Fainted", 11f,
                                hp > 0 ? 0xff94a3b8 : 0xfffca5a5, false));
                    }
                    card.addView(footRow);

                    LinearLayout.LayoutParams clp = new LinearLayout.LayoutParams(0, -1, 1f);
                    if (c > 0) clp.setMarginStart(dp(8));
                    row.addView(card, clp);
                } else {
                    LinearLayout empty = new LinearLayout(activity);
                    empty.setOrientation(LinearLayout.VERTICAL);
                    empty.setGravity(Gravity.CENTER);
                    empty.setBackground(PokeZTheme.recessedSlot(activity, 11));
                    ImageView emptyBall = PokeZTheme.emptyPartyPokeballView(activity, 88);
                    LinearLayout.LayoutParams blp = (LinearLayout.LayoutParams) emptyBall.getLayoutParams();
                    blp.gravity = Gravity.CENTER_HORIZONTAL;
                    blp.bottomMargin = dp(8);
                    empty.addView(emptyBall, blp);
                    TextView emptyLbl = txt("Empty Slot", 12.5f, 0xff64748b, true);
                    emptyLbl.setGravity(Gravity.CENTER);
                    empty.addView(emptyLbl, new LinearLayout.LayoutParams(-1, -2));
                    LinearLayout.LayoutParams elp = new LinearLayout.LayoutParams(0, -1, 1f);
                    if (c > 0) elp.setMarginStart(dp(8));
                    row.addView(empty, elp);
                }
            }
            grid.addView(row, new LinearLayout.LayoutParams(-1, 0, 1f));
        }
        split.addView(grid, new LinearLayout.LayoutParams(0, -1, 1.55f));

        // Right (38%): Live Move & Held-Item Inspector (or Summary Pane) + SWITCH IN / SUMMARY
        LinearLayout rightCol = new LinearLayout(activity);
        rightCol.setOrientation(LinearLayout.VERTICAL);
        rightCol.setPadding(dp(12), dp(10), dp(12), dp(10));
        rightCol.setBackground(PokeZTheme.glassPanel(activity, 0xff132744, 0xff0a1528, 0xaa38bdf8, 1, 14));

        JSONObject selMon = (party != null && battlePartySelectedIdx < pLen) ? party.optJSONObject(battlePartySelectedIdx) : null;
        boolean selEgg = selMon != null && selMon.optBoolean("is_egg");
        int selHp = selMon != null ? selMon.optInt("hp") : 0;
        int selHpMax = selMon != null ? Math.max(1, selMon.optInt("hp_max", 1)) : 1;
        int selSp = selMon != null ? selMon.optInt("species") : 0;
        JSONObject selSpObj = speciesById.get(selSp);
        int st1 = selSpObj != null ? selSpObj.optInt("t1", 0) : 0;
        int st2 = selSpObj != null ? selSpObj.optInt("t2", 255) : 255;
        String selName = selEgg ? "Mystery Egg" : (selSpObj != null ? selSpObj.optString("name", "#" + selSp) : ("#" + selSp));

        LinearLayout iHdr = new LinearLayout(activity);
        iHdr.setOrientation(LinearLayout.HORIZONTAL);
        iHdr.setGravity(Gravity.CENTER_VERTICAL);
        iHdr.addView(PokeZSprites.pokemonIconView(activity, selEgg ? 0 : selSp, 52, KALOS_BLUE));
        LinearLayout iTitle = new LinearLayout(activity);
        iTitle.setOrientation(LinearLayout.VERTICAL);
        iTitle.setPadding(dp(10), 0, 0, 0);
        LinearLayout iNameRow = new LinearLayout(activity);
        iNameRow.setOrientation(LinearLayout.HORIZONTAL);
        iNameRow.setGravity(Gravity.CENTER_VERTICAL);
        iNameRow.addView(txt(selName, 17.5f, 0xffffffff, true), new LinearLayout.LayoutParams(0, -2, 1f));
        if (!selEgg && st1 >= 0 && st1 < TYPE_SHORT.length) {
            iNameRow.addView(badge(TYPE_SHORT[st1], TYPE_COLORS[st1]));
        }
        if (!selEgg && st2 >= 0 && st2 < TYPE_SHORT.length && st2 != st1) {
            TextView b2 = badge(TYPE_SHORT[st2], TYPE_COLORS[st2]);
            LinearLayout.LayoutParams b2lp = new LinearLayout.LayoutParams(-2, -2);
            b2lp.setMarginStart(dp(4));
            iNameRow.addView(b2, b2lp);
        }
        iTitle.addView(iNameRow);
        iTitle.addView(txt(selEgg ? "Egg" : ("Lv." + (selMon != null ? selMon.optInt("level") : 1) + "  ·  " + selHp + "/" + selHpMax + " HP"),
                12.5f, 0xff7dd3fc, true));
        if (!selEgg && selMon != null) {
            LinearLayout ihp = new LinearLayout(activity);
            ihp.setPadding(0, dp(4), 0, 0);
            ihp.addView(makeHpBar(selHp, selHpMax, 6));
            iTitle.addView(ihp);
        }
        iHdr.addView(iTitle, new LinearLayout.LayoutParams(0, -2, 1f));
        rightCol.addView(iHdr);

        if (selMon != null && !selEgg) {
            if (battlePartySummaryOpen) {
                int nat = Math.max(0, Math.min(NATURES.length - 1, selMon.optInt("nature", 0)));
                int abId = selMon.optInt("ability", 0);
                String abName = abilityNames.get(abId);
                if (abName == null || abName.isEmpty()) abName = "Ability #" + abId;
                int heldId = selMon.optInt("held_item", 0);
                String heldName = heldId > 0 ? itemNames.get(heldId) : "None";
                if (heldName == null || heldName.isEmpty()) heldName = heldId > 0 ? ("Item #" + heldId) : "None";

                LinearLayout sumBox = new LinearLayout(activity);
                sumBox.setOrientation(LinearLayout.VERTICAL);
                sumBox.setPadding(dp(12), dp(11), dp(12), dp(11));
                sumBox.setBackground(PokeZTheme.recessedSlot(activity, 11));
                sumBox.addView(txt("Nature: " + NATURES[nat], 13.5f, 0xfffef08a, true));
                sumBox.addView(txt("Ability: " + abName, 13f, 0xffbae6fd, true));
                sumBox.addView(txt("Held Item: " + heldName, 13f, 0xffcbd5e1, true));
                sumBox.addView(txt("OT: " + selMon.optString("ot_name", "Calem")
                        + "  ·  Affection: " + selMon.optInt("affection", 0)
                        + "  ·  Friendship: " + selMon.optInt("friendship", 0),
                        12f, 0xff94a3b8, false));

                JSONArray ivs = selMon.optJSONArray("ivs");
                JSONArray evs = selMon.optJSONArray("evs");
                if (ivs != null && ivs.length() >= 6 && evs != null && evs.length() >= 6) {
                    TextView stTv = txt(String.format(Locale.US,
                            "IVs: %d / %d / %d / %d / %d / %d\nEVs: %d / %d / %d / %d / %d / %d",
                            ivs.optInt(0), ivs.optInt(1), ivs.optInt(2), ivs.optInt(4), ivs.optInt(5), ivs.optInt(3),
                            evs.optInt(0), evs.optInt(1), evs.optInt(2), evs.optInt(4), evs.optInt(5), evs.optInt(3)),
                            12f, 0xff7dd3fc, false);
                    stTv.setPadding(0, dp(6), 0, 0);
                    sumBox.addView(stTv);
                }
                LinearLayout.LayoutParams sblp = new LinearLayout.LayoutParams(-1, -2);
                sblp.topMargin = dp(10);
                rightCol.addView(sumBox, sblp);
            } else {
                JSONArray mvs = selMon.optJSONArray("moves");
                LinearLayout mvList = new LinearLayout(activity);
                mvList.setOrientation(LinearLayout.VERTICAL);
                LinearLayout.LayoutParams mvlp = new LinearLayout.LayoutParams(-1, -2);
                mvlp.topMargin = dp(10);
                for (int m = 0; m < 4; m++) {
                    int mvId = (mvs != null && m < mvs.length()) ? mvs.optInt(m, 0) : 0;
                    LinearLayout.LayoutParams rlp = new LinearLayout.LayoutParams(-1, -2);
                    if (m > 0) rlp.topMargin = dp(6);
                    if (mvId <= 0) {
                        LinearLayout emptyMv = new LinearLayout(activity);
                        emptyMv.setGravity(Gravity.CENTER);
                        emptyMv.setPadding(dp(10), dp(10), dp(10), dp(10));
                        emptyMv.setBackground(PokeZTheme.recessedSlot(activity, 9));
                        emptyMv.addView(txt("—", 12.5f, 0xff475569, true));
                        mvList.addView(emptyMv, rlp);
                        continue;
                    }
                    JSONObject mvMeta = moveById.get(mvId);
                    int mvType = mvMeta != null ? mvMeta.optInt("t", 0) : 0;
                    int mvCat = mvMeta != null ? mvMeta.optInt("cat", 1) : 1;
                    int pp = mvMeta != null ? mvMeta.optInt("pp", 0) : 0;
                    String mName = mvMeta != null ? mvMeta.optString("name", "Move #" + mvId) : ("Move #" + mvId);
                    int tCol = (mvType >= 0 && mvType < TYPE_COLORS.length) ? TYPE_COLORS[mvType] : KALOS_BLUE;

                    LinearLayout mr = new LinearLayout(activity);
                    mr.setOrientation(LinearLayout.HORIZONTAL);
                    mr.setGravity(Gravity.CENTER_VERTICAL);
                    mr.setPadding(dp(10), dp(10), dp(10), dp(10));
                    mr.setBackground(PokeZTheme.glassPanel(activity, 0xff16294b, 0xff0d182d, tCol, 1, 9));
                    mr.addView(PokeZTheme.typeEmblemView(activity, mvType, 20));
                    ImageView ci = PokeZTheme.moveCategoryIconView(activity, mvCat, 14);
                    LinearLayout.LayoutParams cilp = (LinearLayout.LayoutParams) ci.getLayoutParams();
                    cilp.setMarginStart(dp(6));
                    cilp.setMarginEnd(dp(6));
                    mr.addView(ci, cilp);
                    TextView mnTv = txt(mName, 13.5f, 0xffffffff, true);
                    mnTv.setSingleLine(true);
                    mnTv.setEllipsize(TextUtils.TruncateAt.END);
                    mr.addView(mnTv, new LinearLayout.LayoutParams(0, -2, 1f));
                    if (pp > 0) mr.addView(txt("PP " + pp, 12f, 0xffcbd5e1, true));
                    mvList.addView(mr, rlp);
                }
                rightCol.addView(mvList, mvlp);

                int nat = Math.max(0, Math.min(NATURES.length - 1, selMon.optInt("nature", 0)));
                int abId = selMon.optInt("ability", 0);
                String abName = abilityNames.get(abId);
                if (abName == null || abName.isEmpty()) abName = "Ability #" + abId;
                int heldId = selMon.optInt("held_item", 0);
                String heldName = heldId > 0 ? itemNames.get(heldId) : "None";
                if (heldName == null || heldName.isEmpty()) heldName = heldId > 0 ? ("Item #" + heldId) : "None";

                LinearLayout infoLine = new LinearLayout(activity);
                infoLine.setOrientation(LinearLayout.VERTICAL);
                infoLine.setPadding(dp(12), dp(9), dp(12), dp(9));
                infoLine.setBackground(PokeZTheme.recessedSlot(activity, 10));
                infoLine.addView(txt("Ability: " + abName, 12.5f, 0xffbae6fd, true));
                TextView hLine = txt("Held Item: " + heldName, 12.5f, 0xfffef08a, true);
                hLine.setPadding(0, dp(3), 0, 0);
                infoLine.addView(hLine);
                TextView natLine = txt("Nature: " + NATURES[nat]
                        + "  ·  Affection: " + selMon.optInt("affection", 0)
                        + "  ·  Friendship: " + selMon.optInt("friendship", 0),
                        11.5f, 0xff94a3b8, false);
                natLine.setPadding(0, dp(4), 0, 0);
                infoLine.addView(natLine);
                LinearLayout.LayoutParams ilp = new LinearLayout.LayoutParams(-1, -2);
                ilp.topMargin = dp(8);
                rightCol.addView(infoLine, ilp);

                // Live Stats Grid Card filling middle-lower inspector pane
                int[] stVals = PokeZMenuHub.computeStats6(selMon, selSpObj);
                // Display order: [HP(0), Atk(1), Def(2), SpA(4), SpD(5), Spe(3)]
                int[] dispIdx = {0, 1, 2, 4, 5, 3};
                String[] dispNames = {"HP", "Atk", "Def", "SpA", "SpD", "Spe"};
                int nUp = nat / 5 + 1;
                int nDn = nat % 5 + 1;

                LinearLayout statsCard = new LinearLayout(activity);
                statsCard.setOrientation(LinearLayout.VERTICAL);
                statsCard.setGravity(Gravity.CENTER_VERTICAL);
                statsCard.setPadding(dp(12), dp(9), dp(12), dp(9));
                statsCard.setBackground(PokeZTheme.recessedSlot(activity, 10));
                statsCard.addView(txt("LIVE STATS", 10.5f, 0xff7dd3fc, true));

                for (int rowIdx = 0; rowIdx < 2; rowIdx++) {
                    LinearLayout sRow = new LinearLayout(activity);
                    sRow.setOrientation(LinearLayout.HORIZONTAL);
                    LinearLayout.LayoutParams srlp = new LinearLayout.LayoutParams(-1, 0, 1f);
                    srlp.topMargin = dp(5);
                    for (int colIdx = 0; colIdx < 3; colIdx++) {
                        int k = rowIdx * 3 + colIdx;
                        int pkIdx = dispIdx[k];
                        String stLbl = dispNames[k];
                        int lblCol = 0xff94a3b8;
                        if (nUp != nDn) {
                            if (pkIdx == nUp) { stLbl += " ↑"; lblCol = 0xff4ade80; }
                            else if (pkIdx == nDn) { stLbl += " ↓"; lblCol = 0xfff87171; }
                        }
                        LinearLayout cell = new LinearLayout(activity);
                        cell.setOrientation(LinearLayout.VERTICAL);
                        cell.setGravity(Gravity.CENTER);
                        cell.setPadding(dp(6), dp(5), dp(6), dp(5));
                        cell.setBackground(boxBg(0xff0b172a, 0x4438bdf8, 1, 7));
                        cell.addView(txt(stLbl, 10.5f, lblCol, true));
                        cell.addView(txt(String.valueOf(stVals[pkIdx]), 13.5f, 0xffffffff, true));
                        LinearLayout.LayoutParams clp = new LinearLayout.LayoutParams(0, -1, 1f);
                        if (colIdx > 0) clp.setMarginStart(dp(6));
                        sRow.addView(cell, clp);
                    }
                    statsCard.addView(sRow, srlp);
                }
                LinearLayout.LayoutParams stlp = new LinearLayout.LayoutParams(-1, 0, 1f);
                stlp.topMargin = dp(8);
                stlp.bottomMargin = dp(8);
                rightCol.addView(statsCard, stlp);
            }
        }

        if (selEgg || selMon == null || battlePartySummaryOpen) {
            rightCol.addView(new View(activity), new LinearLayout.LayoutParams(dp(1), 0, 1f));
        }

        boolean selInBattle = (battlePartySelectedIdx >= 0 && battlePartySelectedIdx < 6)
                && ((activeMask & (1 << battlePartySelectedIdx)) != 0);
        boolean canSwitch = selMon != null && !selEgg && selHp > 0 && !selInBattle;
        TextView swBtn = txt("SWITCH IN  (A)", 14.5f, 0xffffffff, true);
        swBtn.setGravity(Gravity.CENTER);
        swBtn.setPadding(dp(14), dp(13), dp(14), dp(13));
        PokeZTheme.setLeftIcon(activity, swBtn, PokeZTheme.ICON_SWAP, 18, 8);
        if (canSwitch) {
            final int targetSlot = Math.max(0, Math.min(5, selMon.optInt("slot", battlePartySelectedIdx + 1) - 1));
            swBtn.setBackground(PokeZTheme.battleGlossCmd(activity, 0xff22c55e, 0xff15803d, 0xff14532d, 0xff86efac, 10));
            swBtn.setOnClickListener(v -> {
                PokeZSfx.playDecide();
                battlePartyOpen = false;
                dismissBattlePartyOverlay();
                PokeZCompanion.nativeUiAction(71 + targetSlot);
            });
        } else {
            swBtn.setAlpha(0.45f);
            swBtn.setBackground(PokeZTheme.glassPanel(activity, 0xff1e293b, 0xff0f172a, 0xff475569, 1, 10));
        }
        rightCol.addView(swBtn, new LinearLayout.LayoutParams(-1, -2));

        TextView sumBtn = txt(battlePartySummaryOpen ? "◀ BACK TO MOVES" : "SUMMARY", 13.5f, 0xffffffff, true);
        sumBtn.setGravity(Gravity.CENTER);
        sumBtn.setPadding(dp(12), dp(11), dp(12), dp(11));
        sumBtn.setBackground(PokeZTheme.battleGlossCmd(activity, 0xff3b82f6, 0xff1d4ed8, 0xff1e3a8a, 0xff93c5fd, 10));
        sumBtn.setOnClickListener(v -> {
            battlePartySummaryOpen = !battlePartySummaryOpen;
            lastBattlePartyKey = "";
            showBattlePartyOverlay();
        });
        LinearLayout.LayoutParams sumLp = new LinearLayout.LayoutParams(-1, -2);
        sumLp.topMargin = dp(7);
        rightCol.addView(sumBtn, sumLp);

        LinearLayout.LayoutParams rclp = new LinearLayout.LayoutParams(0, -1, 1.0f);
        rclp.setMarginStart(dp(12));
        split.addView(rightCol, rclp);

        root.addView(split, slp);

        replacingOverlayDialog = true;
        Dialog prev = battlePartyDialog;
        battlePartyDialog = null;
        if (prev != null) {
            try {
                if (prev.isShowing()) prev.dismiss();
            } catch (Exception ignored) {
            }
        }
        setHudSoftPause(true);
        Dialog d = PokeZTheme.createFullscreenDialog(activity, root, 0xee070f1d);
        d.setCancelable(uiBattlePromptState != 3);
        d.setOnDismissListener(dlg -> syncOverlaySoftPause());
        d.setOnKeyListener((dlg, code, ev) -> {
            if (ev.getAction() == KeyEvent.ACTION_UP
                    && (code == KeyEvent.KEYCODE_BUTTON_B || code == KeyEvent.KEYCODE_BACK)) {
                if (uiBattlePromptState == 3) return true;
                if (uiBattlePromptState == 4) PokeZCompanion.nativeUiAction(79);
                battlePartyOpen = false;
                dismissBattlePartyOverlay();
                return true;
            }
            return false;
        });
        d.show();
        battlePartyDialog = d;
        replacingOverlayDialog = false;
        syncOverlaySoftPause();
    }

    private int getActiveBattlePartyMask(JSONObject liveObj) {
        JSONArray party = liveObj != null ? liveObj.optJSONArray("party") : null;
        int pLen = party != null ? party.length() : 0;
        if (pLen <= 0) return 0;
        int count = Math.min(6, pLen);
        if (liveObj.has("active_party_mask")) {
            int rawMask = liveObj.optInt("active_party_mask", 0) & 0x3F;
            int cleanMask = 0;
            for (int i = 0; i < count; i++) {
                JSONObject mon = party.optJSONObject(i);
                if (mon == null || mon.optBoolean("is_egg") || mon.optInt("hp") <= 0) continue;
                int origSlot = Math.max(0, Math.min(5, mon.optInt("slot", i + 1) - 1));
                if ((rawMask & (1 << origSlot)) != 0) {
                    cleanMask |= (1 << i);
                }
            }
            return cleanMask;
        }
        int slot = liveObj.optInt("active_party_slot", -1);
        if (slot >= 0 && slot < count) {
            JSONObject mon = party.optJSONObject(slot);
            if (mon != null && !mon.optBoolean("is_egg") && mon.optInt("hp") > 0) {
                return 1 << slot;
            }
            return 0;
        }
        if (uiBattlePromptState == 3) {
            return 0;
        }
        for (int i = 0; i < count; i++) {
            JSONObject mon = party.optJSONObject(i);
            if (mon != null && !mon.optBoolean("is_egg") && mon.optInt("hp") > 0) {
                return 1 << i;
            }
        }
        return 0;
    }

    private int getActiveBattlePartyIdx(JSONObject liveObj) {
        JSONArray party = liveObj != null ? liveObj.optJSONArray("party") : null;
        int pLen = party != null ? party.length() : 0;
        if (pLen <= 0) return -1;
        int slot = liveObj.optInt("active_party_slot", -1);
        if (slot >= 0 && slot < pLen) {
            JSONObject slotMon = party.optJSONObject(slot);
            if (slotMon != null && !slotMon.optBoolean("is_egg") && slotMon.optInt("hp") > 0) {
                return slot;
            }
        }
        int mask = getActiveBattlePartyMask(liveObj);
        for (int i = 0; i < Math.min(6, pLen); i++) {
            if ((mask & (1 << i)) != 0) {
                return i;
            }
        }
        JSONObject pBtl = liveObj.optJSONObject("player_battler");
        int pSp = pBtl != null ? pBtl.optInt("species", 0) : 0;
        if (pSp > 0) {
            int btlHp = pBtl.optInt("hp", -1);
            int fallbackMatch = -1;
            for (int i = 0; i < pLen; i++) {
                JSONObject mon = party.optJSONObject(i);
                if (mon == null || mon.optBoolean("is_egg") || mon.optInt("hp") <= 0) continue;
                if (mon.optInt("species") == pSp) {
                    if (btlHp >= 0 && mon.optInt("hp") == btlHp) {
                        return i;
                    }
                    if (fallbackMatch < 0) fallbackMatch = i;
                }
            }
            if (fallbackMatch >= 0) return fallbackMatch;
        }
        if (slot >= 0 && slot < pLen) {
            return slot;
        }
        for (int i = 0; i < pLen; i++) {
            JSONObject mon = party.optJSONObject(i);
            if (mon != null && !mon.optBoolean("is_egg") && mon.optInt("hp") > 0) {
                return i;
            }
        }
        return 0;
    }

    private int pickFirstConsciousBenchIdx(JSONObject liveObj) {
        JSONArray party = liveObj != null ? liveObj.optJSONArray("party") : null;
        if (party != null) {
            int activeMask = getActiveBattlePartyMask(liveObj);
            int pLen = Math.min(6, party.length());
            for (int i = 0; i < pLen; i++) {
                if ((activeMask & (1 << i)) != 0) continue;
                JSONObject mon = party.optJSONObject(i);
                if (mon != null && !mon.optBoolean("is_egg") && mon.optInt("hp") > 0) {
                    return i;
                }
            }
            for (int i = 0; i < pLen; i++) {
                JSONObject mon = party.optJSONObject(i);
                if (mon != null && !mon.optBoolean("is_egg") && mon.optInt("hp") > 0) {
                    return i;
                }
            }
        }
        return 0;
    }

    private static boolean isPokeballId(int id) {
        return (id >= 1 && id <= 16) || (id >= 492 && id <= 500) || id == 576;
    }

    private static boolean isBattleHpPpRestoreId(int id) {
        switch (id) {
            case 17: case 23: case 24: case 25: case 26:
            case 28: case 29: case 30: case 31: case 32:
            case 33: case 34: case 35: case 37: case 38:
            case 39: case 40: case 41: case 43: case 44:
            case 134: case 154: case 155: case 158: case 159:
            case 160: case 161: case 162: case 163:
                return true;
            default:
                return false;
        }
    }

    private static boolean isBattleStatusRestoreId(int id) {
        switch (id) {
            case 18: case 19: case 20: case 21: case 22:
            case 23: case 27: case 36: case 42: case 54:
            case 149: case 150: case 151: case 152: case 153:
            case 156: case 157: case 504: case 591: case 708:
            case 709:
                return true;
            default:
                return false;
        }
    }

    private static boolean isReviveItemId(int id) {
        return id == 28 || id == 29 || id == 37;
    }

    private static boolean isSingleMovePpRestoreId(int id) {
        return id == 38 || id == 39 || id == 154;
    }

    void dismissBattleBagOverlay() {
        lastBattleBagKey = "";
        battleBagTargetMode = 0;
        Dialog d = battleBagDialog;
        battleBagDialog = null;
        if (d != null) {
            try {
                if (d.isShowing()) d.dismiss();
            } catch (Exception ignored) {
            }
        }
        syncOverlaySoftPause();
    }

    /** Screen 35: Full-Screen 3-Column Adapted In-Battle Bag + Target Party & Move PP Pickers. */
    private void showBattleBagOverlay(int retryCount) {
        if (activity.isFinishing() || activity.isDestroyed()) return;
        if (retryCount > 0 && (battleBagDialog == null || !battleBagDialog.isShowing())) return;

        String rawBag = PokeZCompanion.nativeLiveBagJson();
        if (rawBag != null && !rawBag.isEmpty()) {
            try {
                lastBattleBagObj = new JSONObject(rawBag);
            } catch (Exception ignored) {
            }
        }
        boolean bagReady = lastBattleBagObj != null && lastBattleBagObj.optBoolean("valid");
        if (!bagReady && retryCount < 6) {
            handler.postDelayed(() -> showBattleBagOverlay(retryCount + 1), 140L);
        }

        if (battleBagTargetMode == 1) {
            renderBattleBagPartyTargetModal();
            return;
        }
        if (battleBagTargetMode == 2) {
            renderBattleBagMovePpModal();
            return;
        }

        String[] pocketLabels = {"HP / PP Restore", "Status Restore", "Poké Balls", "Battle Items"};
        List<JSONObject> shownItems = new ArrayList<>();
        if (bagReady) {
            if (battleBagPocket == 0 || battleBagPocket == 1) {
                for (String arrKey : new String[]{"medicine", "berries"}) {
                    JSONArray arr = lastBattleBagObj.optJSONArray(arrKey);
                    if (arr == null) continue;
                    for (int i = 0; i < arr.length(); i++) {
                        JSONObject it = arr.optJSONObject(i);
                        if (it == null) continue;
                        int id = it.optInt("id");
                        if (it.optInt("qty") <= 0) continue;
                        if (battleBagPocket == 0 && isBattleHpPpRestoreId(id)) shownItems.add(it);
                        else if (battleBagPocket == 1 && isBattleStatusRestoreId(id)) shownItems.add(it);
                    }
                }
            } else {
                JSONArray arr = lastBattleBagObj.optJSONArray("items");
                if (arr != null) {
                    for (int i = 0; i < arr.length(); i++) {
                        JSONObject it = arr.optJSONObject(i);
                        if (it == null) continue;
                        int id = it.optInt("id");
                        if (it.optInt("qty") <= 0) continue;
                        if (battleBagPocket == 2 && isPokeballId(id)) shownItems.add(it);
                        else if (battleBagPocket == 3 && id >= 55 && id <= 65) shownItems.add(it);
                    }
                }
            }
        }

        int selQty = 0;
        boolean found = false;
        for (JSONObject it : shownItems) {
            if (it.optInt("id") == battleBagSelectedItemId) {
                found = true;
                selQty = it.optInt("qty");
                break;
            }
        }
        if (!found && !shownItems.isEmpty()) {
            battleBagSelectedItemId = shownItems.get(0).optInt("id");
            selQty = shownItems.get(0).optInt("qty");
        } else if (!found) {
            battleBagSelectedItemId = -1;
        }

        String key = "bag:" + (bagReady ? 1 : 0) + ":" + battleBagPocket + ":"
                + battleBagSelectedItemId + ":" + shownItems.size() + ":" + selQty
                + ":" + (lastBattleBagObj != null ? lastBattleBagObj.toString().hashCode() : 0)
                + ":" + (lastLiveObj != null ? lastLiveObj.hashCode() : 0);
        if (key.equals(lastBattleBagKey) && battleBagDialog != null && battleBagDialog.isShowing()) {
            return;
        }
        lastBattleBagKey = key;

        LinearLayout root = new LinearLayout(activity);
        root.setOrientation(LinearLayout.VERTICAL);
        root.setBackground(PokeZTheme.glassPanel(activity, 0xff0d1b33, 0xff060d1b, 0xff38bdf8, 1, 0));
        root.setPadding(dp(16), dp(12), dp(16), dp(14));

        // Top Header
        LinearLayout hdr = new LinearLayout(activity);
        hdr.setOrientation(LinearLayout.HORIZONTAL);
        hdr.setGravity(Gravity.CENTER_VERTICAL);
        LinearLayout hdrTitleCol = new LinearLayout(activity);
        hdrTitleCol.setOrientation(LinearLayout.VERTICAL);
        hdrTitleCol.addView(txt("BATTLE BAG", 16f, 0xffffffff, true));
        hdrTitleCol.addView(txt("Select an item to use this turn", 11f, 0xff93c5fd, false));
        hdr.addView(hdrTitleCol, new LinearLayout.LayoutParams(0, -2, 1f));
        TextView backTop = txt("← Back to Battle  (B)", 12f, 0xffffffff, true);
        backTop.setPadding(dp(12), dp(7), dp(12), dp(7));
        backTop.setBackground(PokeZTheme.battleGlossCmd(activity, 0xff3b82f6, 0xff1d4ed8, 0xff1e3a8a, 0xff93c5fd, 9));
        backTop.setOnClickListener(v -> {
            PokeZSfx.playCancel();
            dismissBattleBagOverlay();
        });
        hdr.addView(backTop);
        root.addView(hdr);

        LinearLayout outer = new LinearLayout(activity);
        outer.setOrientation(LinearLayout.HORIZONTAL);
        outer.setBackground(PokeZTheme.glassPanel(activity, 0xff132744, 0xff0a1528, 0x7738bdf8, 1, 14));
        LinearLayout.LayoutParams olp = new LinearLayout.LayoutParams(-1, 0, 1f);
        olp.topMargin = dp(10);

        // 1. Left Rail: Kalos Satchel + 4 Equal-Height Combat Pocket Chevron Tabs
        int[] pIcons = {PokeZTheme.ICON_AMIE, PokeZTheme.ICON_RUN, PokeZTheme.ICON_POKEBALL, PokeZTheme.ICON_MEGA};
        LinearLayout leftRail = new LinearLayout(activity);
        leftRail.setOrientation(LinearLayout.VERTICAL);
        leftRail.setPadding(0, dp(10), 0, dp(10));
        leftRail.setBackground(new GradientDrawable(GradientDrawable.Orientation.TOP_BOTTOM, new int[]{0xff1c355c, 0xff112442}));

        LinearLayout satchelWrap = new LinearLayout(activity);
        satchelWrap.setGravity(Gravity.CENTER);
        satchelWrap.setPadding(dp(10), dp(6), dp(10), dp(10));
        satchelWrap.addView(PokeZTheme.bagSatchelView(activity, 110));
        leftRail.addView(satchelWrap);

        for (int i = 0; i < pocketLabels.length; i++) {
            final int pi = i;
            boolean psel = (battleBagPocket == i);
            LinearLayout tab = new LinearLayout(activity);
            tab.setOrientation(LinearLayout.HORIZONTAL);
            tab.setGravity(Gravity.CENTER_VERTICAL);
            tab.setMinimumHeight(dp(52));
            tab.setPadding(dp(12), dp(10), dp(psel ? 18 : 10), dp(10));
            tab.setBackground(PokeZTheme.bagPocketTab(activity, psel));
            View ic = PokeZTheme.iconView(activity, pIcons[i], 20, psel ? 0xffffffff : 0xff93c5fd);
            LinearLayout.LayoutParams ilp = (LinearLayout.LayoutParams) ic.getLayoutParams();
            ilp.setMarginEnd(dp(9));
            tab.addView(ic, ilp);
            TextView tv = txt(pocketLabels[i], psel ? 14f : 13.5f, psel ? 0xffffffff : 0xffcbd5e1, true);
            tv.setSingleLine(true);
            tv.setEllipsize(TextUtils.TruncateAt.END);
            tab.addView(tv, new LinearLayout.LayoutParams(0, -2, 1f));
            tab.setOnClickListener(v -> {
                PokeZSfx.playSelect();
                battleBagPocket = pi;
                battleBagSelectedItemId = -1;
                lastBattleBagKey = "";
                showBattleBagOverlay(0);
            });
            LinearLayout.LayoutParams tlp = new LinearLayout.LayoutParams(-1, 0, 1f);
            tlp.setMarginStart(dp(psel ? 8 : 10));
            tlp.setMarginEnd(dp(psel ? 0 : 12));
            if (i > 0) tlp.topMargin = dp(8);
            leftRail.addView(tab, tlp);
        }
        outer.addView(leftRail, new LinearLayout.LayoutParams(dp(194), -1));

        // 2. Middle Dark Glass Combat Item Grid (Full 4x4 Fill on Fold)
        LinearLayout gridPane = new LinearLayout(activity);
        gridPane.setOrientation(LinearLayout.VERTICAL);
        gridPane.setPadding(dp(12), dp(12), dp(12), dp(12));
        gridPane.setBackgroundColor(0xff0c1a30);

        ScrollView gScroll = new ScrollView(activity);
        gScroll.setFillViewport(true);
        LinearLayout gCol = new LinearLayout(activity);
        gCol.setOrientation(LinearLayout.VERTICAL);
        if (!bagReady) {
            TextView msgTv = txt("Reading live Battle Bag…", 13f, 0xff93c5fd, true);
            msgTv.setPadding(dp(4), 0, dp(4), dp(8));
            gCol.addView(msgTv);
        } else if (shownItems.isEmpty()) {
            TextView msgTv = txt("No items available in " + pocketLabels[battleBagPocket] + ".", 13f, 0xff94a3b8, true);
            msgTv.setPadding(dp(4), 0, dp(4), dp(8));
            gCol.addView(msgTv);
        }
        boolean wideBag = activity.getResources().getDisplayMetrics().widthPixels >= dp(760);
        int cols = wideBag ? 4 : 3;
        int minRows = wideBag ? 4 : 3;
        int rows = Math.max(minRows, (shownItems.size() + cols - 1) / cols);
        boolean stretchBagRows = (rows == minRows);
        for (int r = 0; r < rows; r++) {
            LinearLayout row = new LinearLayout(activity);
            row.setOrientation(LinearLayout.HORIZONTAL);
            if (r > 0) row.setPadding(0, dp(8), 0, 0);
            for (int c = 0; c < cols; c++) {
                int idx = r * cols + c;
                if (idx < shownItems.size()) {
                    JSONObject it = shownItems.get(idx);
                    final int iid = it.optInt("id");
                    final int iqty = it.optInt("qty");
                    boolean isSel = (iid == battleBagSelectedItemId);
                    String nm = itemNames.get(iid);
                    if (nm == null || nm.isEmpty()) nm = "Item #" + iid;

                    FrameLayout tile = new FrameLayout(activity);
                    tile.setMinimumHeight(dp(100));
                    tile.setBackground(PokeZTheme.glassPanel(activity,
                            isSel ? 0xff1e3a5f : 0xff142642,
                            isSel ? 0xff112340 : 0xff0b172b,
                            isSel ? 0xff38bdf8 : 0x55475569,
                            isSel ? 2 : 1, 10));
                    tile.setPadding(dp(6), dp(6), dp(6), dp(6));

                    LinearLayout tileInner = new LinearLayout(activity);
                    tileInner.setOrientation(LinearLayout.VERTICAL);
                    tileInner.setGravity(Gravity.CENTER);
                    ImageView iv = isPokeballId(iid)
                            ? PokeZSprites.pokeballIconView(activity, iid, 54)
                            : PokeZSprites.itemIconView(activity, iid, 54);
                    tileInner.addView(iv, new LinearLayout.LayoutParams(dp(54), dp(54)));
                    TextView nmTv = txt(nm, 12f, 0xfff8fafc, isSel);
                    nmTv.setGravity(Gravity.CENTER);
                    nmTv.setSingleLine(true);
                    nmTv.setEllipsize(TextUtils.TruncateAt.END);
                    LinearLayout.LayoutParams nlp = new LinearLayout.LayoutParams(-1, -2);
                    nlp.topMargin = dp(5);
                    tileInner.addView(nmTv, nlp);
                    tile.addView(tileInner, new FrameLayout.LayoutParams(-1, -1));

                    TextView qBadge = txt("×" + iqty, 11f, 0xffffffff, true);
                    qBadge.setPadding(dp(5), dp(1), dp(5), dp(1));
                    qBadge.setBackground(boxBg(0xcc0f172a, 0x6638bdf8, 1, 5));
                    FrameLayout.LayoutParams qLp = new FrameLayout.LayoutParams(-2, -2, Gravity.TOP | Gravity.END);
                    tile.addView(qBadge, qLp);

                    tile.setOnClickListener(v -> {
                        PokeZSfx.playSelect();
                        battleBagSelectedItemId = iid;
                        lastBattleBagKey = "";
                        showBattleBagOverlay(0);
                    });
                    LinearLayout.LayoutParams clp = new LinearLayout.LayoutParams(0, stretchBagRows ? -1 : dp(104), 1f);
                    if (c > 0) clp.setMarginStart(dp(8));
                    row.addView(tile, clp);
                } else {
                    View empty = new View(activity);
                    empty.setMinimumHeight(dp(100));
                    empty.setBackground(PokeZTheme.recessedSlot(activity, 10));
                    LinearLayout.LayoutParams elp = new LinearLayout.LayoutParams(0, stretchBagRows ? -1 : dp(104), 1f);
                    if (c > 0) elp.setMarginStart(dp(8));
                    row.addView(empty, elp);
                }
            }
            LinearLayout.LayoutParams rlp = stretchBagRows
                    ? new LinearLayout.LayoutParams(-1, 0, 1f)
                    : new LinearLayout.LayoutParams(-1, -2);
            gCol.addView(row, rlp);
        }
        gScroll.addView(gCol);
        gridPane.addView(gScroll, new LinearLayout.LayoutParams(-1, -1));
        outer.addView(gridPane, new LinearLayout.LayoutParams(0, -1, 1.48f));

        View div = new View(activity);
        div.setBackgroundColor(0x4438bdf8);
        outer.addView(div, new LinearLayout.LayoutParams(Math.max(1, dp(1)), -1));

        // 3. Right Inspector: Large Hero Showcase + Effect Card + Active Pokémon + USE / CANCEL
        LinearLayout right = new LinearLayout(activity);
        right.setOrientation(LinearLayout.VERTICAL);
        right.setPadding(dp(14), dp(12), dp(14), dp(12));
        right.setBackgroundColor(0xff10223e);

        if (battleBagSelectedItemId > 0) {
            final int chosenId = battleBagSelectedItemId;
            String selNm = itemNames.get(chosenId);
            if (selNm == null || selNm.isEmpty()) selNm = "Item #" + chosenId;
            String selDesc = itemDescs.get(chosenId);
            if (selDesc == null || selDesc.isEmpty()) {
                selDesc = battleBagPocket == 2
                        ? "Throw this Poké Ball to catch a wild Pokémon."
                        : "Use this item during the current battle turn.";
            }

            LinearLayout heroBox = new LinearLayout(activity);
            heroBox.setOrientation(LinearLayout.VERTICAL);
            heroBox.setGravity(Gravity.CENTER);
            heroBox.setPadding(dp(14), dp(14), dp(14), dp(14));
            heroBox.setBackground(PokeZTheme.recessedSlot(activity, 12));
            heroBox.addView(isPokeballId(chosenId)
                    ? PokeZSprites.pokeballIconView(activity, chosenId, 92)
                    : PokeZSprites.itemIconView(activity, chosenId, 92));
            TextView hName = txt(selNm, 19f, 0xffffffff, true);
            hName.setPadding(0, dp(8), 0, 0);
            heroBox.addView(hName);
            heroBox.addView(txt("In Bag: ×" + selQty, 13.5f, 0xff7dd3fc, true));
            right.addView(heroBox);

            LinearLayout descCard = new LinearLayout(activity);
            descCard.setOrientation(LinearLayout.VERTICAL);
            descCard.setPadding(dp(14), dp(12), dp(14), dp(12));
            descCard.setBackground(PokeZTheme.recessedSlot(activity, 12));
            descCard.addView(txt("EFFECT", 11f, 0xff7dd3fc, true));
            TextView descTv = txt(selDesc, 14f, 0xffe2e8f0, false);
            descTv.setLineSpacing(dp(3), 1f);
            descTv.setPadding(0, dp(5), 0, 0);
            descCard.addView(descTv);
            LinearLayout.LayoutParams dlp = new LinearLayout.LayoutParams(-1, 0, 1f);
            dlp.topMargin = dp(10);
            dlp.bottomMargin = dp(10);
            right.addView(descCard, dlp);
        } else {
            LinearLayout emptyInspect = new LinearLayout(activity);
            emptyInspect.setGravity(Gravity.CENTER);
            emptyInspect.setBackground(PokeZTheme.recessedSlot(activity, 12));
            emptyInspect.addView(txt("Select an item", 15f, 0xff94a3b8, true));
            LinearLayout.LayoutParams eilp = new LinearLayout.LayoutParams(-1, 0, 1f);
            eilp.bottomMargin = dp(10);
            right.addView(emptyInspect, eilp);
        }

        // Active Pokémon Banner
        JSONArray party = lastLiveObj != null ? lastLiveObj.optJSONArray("party") : null;
        int activeIdx = getActiveBattlePartyIdx(lastLiveObj);
        JSONObject activeMon = (party != null && activeIdx >= 0 && activeIdx < party.length())
                ? party.optJSONObject(activeIdx)
                : ((party != null && party.length() > 0) ? party.optJSONObject(0) : null);
        if (activeMon != null) {
            int sp = activeMon.optInt("species");
            JSONObject spObj = speciesById.get(sp);
            String mNm = spObj != null ? spObj.optString("name", "#" + sp) : ("#" + sp);
            int hp = activeMon.optInt("hp");
            int hpMax = Math.max(1, activeMon.optInt("hp_max", 1));
            JSONObject pBtl = lastLiveObj != null ? lastLiveObj.optJSONObject("player_battler") : null;
            if (pBtl != null && pBtl.optInt("species") == sp && pBtl.optInt("hp_max") > 0) {
                hp = Math.max(0, pBtl.optInt("hp"));
                hpMax = Math.max(1, pBtl.optInt("hp_max", 1));
            }
            int lv = activeMon.optInt("level", 1);
            int at1 = spObj != null ? spObj.optInt("t1", 0) : 0;
            int at2 = spObj != null ? spObj.optInt("t2", 255) : 255;

            LinearLayout actBox = new LinearLayout(activity);
            actBox.setOrientation(LinearLayout.HORIZONTAL);
            actBox.setGravity(Gravity.CENTER_VERTICAL);
            actBox.setPadding(dp(12), dp(10), dp(12), dp(10));
            actBox.setBackground(PokeZTheme.glassPanel(activity, 0xff16294a, 0xff0d182d, 0x7738bdf8, 1, 10));
            ImageView actIc = PokeZSprites.pokemonIconView(activity, sp, 46, KALOS_BLUE);
            LinearLayout.LayoutParams ailp = (LinearLayout.LayoutParams) actIc.getLayoutParams();
            ailp.setMarginEnd(dp(10));
            actBox.addView(actIc, ailp);

            LinearLayout actMeta = new LinearLayout(activity);
            actMeta.setOrientation(LinearLayout.VERTICAL);
            LinearLayout aTop = new LinearLayout(activity);
            aTop.setOrientation(LinearLayout.HORIZONTAL);
            aTop.setGravity(Gravity.CENTER_VERTICAL);
            aTop.addView(txt("Active: " + mNm, 13.5f, 0xffffffff, true),
                    new LinearLayout.LayoutParams(0, -2, 1f));
            if (at1 >= 0 && at1 < TYPE_SHORT.length) {
                aTop.addView(badge(TYPE_SHORT[at1], TYPE_COLORS[at1]));
            }
            if (at2 >= 0 && at2 < TYPE_SHORT.length && at2 != at1) {
                TextView tb2 = badge(TYPE_SHORT[at2], TYPE_COLORS[at2]);
                LinearLayout.LayoutParams tb2p = new LinearLayout.LayoutParams(-2, -2);
                tb2p.setMarginStart(dp(4));
                aTop.addView(tb2, tb2p);
            }
            actMeta.addView(aTop);
            actMeta.addView(txt("Lv." + lv + "  ·  " + hp + "/" + hpMax + " HP", 12f, 0xffbae6fd, true));
            LinearLayout hpW = new LinearLayout(activity);
            hpW.setPadding(0, dp(5), 0, 0);
            hpW.addView(makeHpBar(hp, hpMax, 7));
            actMeta.addView(hpW);
            actBox.addView(actMeta, new LinearLayout.LayoutParams(0, -2, 1f));

            LinearLayout.LayoutParams alp = new LinearLayout.LayoutParams(-1, -2);
            alp.bottomMargin = dp(10);
            right.addView(actBox, alp);
        }

        boolean canUse = (battleBagSelectedItemId > 0 && selQty > 0);
        TextView useBtn = txt("USE  (A)", 15f, 0xffffffff, true);
        useBtn.setGravity(Gravity.CENTER);
        useBtn.setPadding(dp(14), dp(13), dp(14), dp(13));
        if (canUse) {
            final int chosenId = battleBagSelectedItemId;
            final int actOrigSlot = activeMon != null ? Math.max(0, Math.min(5, activeMon.optInt("slot", 1) - 1)) : 0;
            useBtn.setBackground(PokeZTheme.battleGlossCmd(activity, 0xfffbbf24, 0xffe67e22, 0xff92400e, 0xfffef08a, 10));
            useBtn.setOnClickListener(v -> {
                PokeZSfx.playDecide();
                if (isPokeballId(chosenId)) {
                    dismissBattleBagOverlay();
                    PokeZCompanion.nativeQuickThrowBall(chosenId);
                } else if (chosenId >= 55 && chosenId <= 65) {
                    dismissBattleBagOverlay();
                    PokeZCompanion.nativeRequestBattleItem(chosenId, actOrigSlot, 0);
                } else {
                    battleBagTargetMode = 1;
                    lastBattleBagKey = "";
                    showBattleBagOverlay(0);
                }
            });
        } else {
            useBtn.setAlpha(0.45f);
            useBtn.setBackground(PokeZTheme.glassPanel(activity, 0xff1e293b, 0xff0f172a, 0xff475569, 1, 10));
        }
        right.addView(useBtn, new LinearLayout.LayoutParams(-1, -2));

        TextView cancelBtn = txt("CANCEL  (B)", 14f, 0xffffffff, true);
        cancelBtn.setGravity(Gravity.CENTER);
        cancelBtn.setPadding(dp(14), dp(11), dp(14), dp(11));
        cancelBtn.setBackground(PokeZTheme.battleGlossCmd(activity, 0xff3b82f6, 0xff1d4ed8, 0xff1e3a8a, 0xff93c5fd, 10));
        cancelBtn.setOnClickListener(v -> dismissBattleBagOverlay());
        LinearLayout.LayoutParams cblp = new LinearLayout.LayoutParams(-1, -2);
        cblp.topMargin = dp(7);
        right.addView(cancelBtn, cblp);

        outer.addView(right, new LinearLayout.LayoutParams(0, -1, 0.98f));
        root.addView(outer, olp);
        showBattleBagFullscreenDialog(root);
    }

    private void renderBattleBagPartyTargetModal() {
        final int itemId = battleBagSelectedItemId;
        String itemNm = itemNames.get(itemId);
        if (itemNm == null || itemNm.isEmpty()) itemNm = "Item #" + itemId;
        boolean needRevive = isReviveItemId(itemId);

        LinearLayout root = new LinearLayout(activity);
        root.setOrientation(LinearLayout.VERTICAL);
        root.setBackground(PokeZTheme.glassPanel(activity, 0xff0d1b33, 0xff060d1b, 0xff38bdf8, 1, 0));
        root.setPadding(dp(16), dp(12), dp(16), dp(14));

        LinearLayout hdr = new LinearLayout(activity);
        hdr.setOrientation(LinearLayout.HORIZONTAL);
        hdr.setGravity(Gravity.CENTER_VERTICAL);
        TextView backBtn = txt("← Back to Bag", 12f, 0xffffffff, true);
        backBtn.setPadding(dp(12), dp(7), dp(12), dp(7));
        backBtn.setBackground(PokeZTheme.battleGlossCmd(activity, 0xff3b82f6, 0xff1d4ed8, 0xff1e3a8a, 0xff93c5fd, 9));
        backBtn.setOnClickListener(v -> {
            battleBagTargetMode = 0;
            lastBattleBagKey = "";
            showBattleBagOverlay(0);
        });
        hdr.addView(backBtn);
        ImageView itIv = PokeZSprites.itemIconView(activity, itemId, 30);
        LinearLayout.LayoutParams iilp = new LinearLayout.LayoutParams(dp(30), dp(30));
        iilp.setMarginStart(dp(10));
        iilp.setMarginEnd(dp(8));
        hdr.addView(itIv, iilp);
        hdr.addView(txt("Use " + itemNm + " — Tap a Pokémon", 15f, 0xffffffff, true),
                new LinearLayout.LayoutParams(0, -2, 1f));
        TextView cBtn = txt("CANCEL  (B)", 12f, 0xffffffff, true);
        cBtn.setPadding(dp(12), dp(7), dp(12), dp(7));
        cBtn.setBackground(PokeZTheme.glassPanel(activity, 0xff1e293b, 0xff0f172a, 0xff64748b, 1, 9));
        cBtn.setOnClickListener(v -> {
            battleBagTargetMode = 0;
            lastBattleBagKey = "";
            showBattleBagOverlay(0);
        });
        hdr.addView(cBtn);
        root.addView(hdr);

        JSONArray party = lastLiveObj != null ? lastLiveObj.optJSONArray("party") : null;
        int pLen = party != null ? party.length() : 0;

        LinearLayout grid = new LinearLayout(activity);
        grid.setOrientation(LinearLayout.VERTICAL);
        grid.setPadding(dp(10), dp(10), dp(10), dp(10));
        grid.setBackground(PokeZTheme.glassPanel(activity, 0xff10223e, 0xff081224, 0x8838bdf8, 1, 14));
        LinearLayout.LayoutParams glp = new LinearLayout.LayoutParams(-1, 0, 1f);
        glp.topMargin = dp(10);

        int activeMask = getActiveBattlePartyMask(lastLiveObj);
        for (int r = 0; r < 2; r++) {
            LinearLayout row = new LinearLayout(activity);
            row.setOrientation(LinearLayout.HORIZONTAL);
            if (r > 0) row.setPadding(0, dp(10), 0, 0);
            for (int c = 0; c < 3; c++) {
                int idx = r * 3 + c;
                if (party != null && idx < pLen) {
                    JSONObject mon = party.optJSONObject(idx);
                    boolean isEgg = mon != null && mon.optBoolean("is_egg");
                    int sp = mon != null ? mon.optInt("species") : 0;
                    int hp = mon != null ? mon.optInt("hp") : 0;
                    int hpMax = mon != null ? Math.max(1, mon.optInt("hp_max", 1)) : 1;
                    int origSlot = mon != null ? Math.max(0, Math.min(5, mon.optInt("slot", idx + 1) - 1)) : idx;
                    boolean validTarget = !isEgg && (needRevive ? hp == 0 : hp > 0);
                    JSONObject spObj = speciesById.get(sp);
                    int t1 = spObj != null ? spObj.optInt("t1", 0) : 0;
                    int typeC = (t1 >= 0 && t1 < TYPE_COLORS.length) ? TYPE_COLORS[t1] : KALOS_BLUE;
                    String mName = isEgg ? "Egg" : (spObj != null ? spObj.optString("name", "#" + sp) : ("#" + sp));

                    LinearLayout card = new LinearLayout(activity);
                    card.setOrientation(LinearLayout.VERTICAL);
                    card.setPadding(dp(12), dp(10), dp(12), dp(10));
                    card.setBackground(PokeZTheme.glassPanel(activity,
                            validTarget ? 0xff162d50 : 0xff141c2c,
                            validTarget ? 0xff0d1a31 : 0xff0b101b,
                            validTarget ? 0xff38bdf8 : 0xff334155,
                            validTarget ? 1 : 1, 12));
                    if (!validTarget) card.setAlpha(0.45f);

                    LinearLayout topR = new LinearLayout(activity);
                    topR.setOrientation(LinearLayout.HORIZONTAL);
                    topR.setGravity(Gravity.CENTER_VERTICAL);
                    topR.addView(PokeZSprites.pokemonIconView(activity, isEgg ? 0 : sp, 48, typeC));
                    LinearLayout meta = new LinearLayout(activity);
                    meta.setOrientation(LinearLayout.VERTICAL);
                    meta.setPadding(dp(8), 0, 0, 0);
                    meta.addView(txt(mName, 14f, 0xffffffff, true));
                    meta.addView(txt(isEgg ? "EGG" : ("Lv." + mon.optInt("level") + "  ·  " + hp + "/" + hpMax + " HP"),
                            11.5f, 0xffcbd5e1, false));
                    topR.addView(meta, new LinearLayout.LayoutParams(0, -2, 1f));
                    card.addView(topR);

                    if (!isEgg) {
                        LinearLayout hlp = new LinearLayout(activity);
                        hlp.setPadding(0, dp(8), 0, dp(4));
                        hlp.addView(makeHpBar(hp, hpMax, 6));
                        card.addView(hlp);
                    }
                    card.addView(new View(activity), new LinearLayout.LayoutParams(dp(1), 0, 1f));

                    LinearLayout bRow = new LinearLayout(activity);
                    bRow.setGravity(Gravity.END);
                    if (((activeMask & (1 << idx)) != 0) && !isEgg && hp > 0) bRow.addView(badge("IN BATTLE", 0xff15803d));
                    else if (!isEgg && hp == 0) bRow.addView(badge(needRevive ? "REVIVABLE" : "FNT", needRevive ? 0xfff59e0b : 0xffdc2626));
                    else if (validTarget) bRow.addView(badge("TAP TO USE", 0xff0284c7));
                    card.addView(bRow);

                    if (validTarget) {
                        card.setOnClickListener(v -> {
                            if (isSingleMovePpRestoreId(itemId)) {
                                battleBagTargetSlot = idx;
                                battleBagTargetMode = 2;
                                lastBattleBagKey = "";
                                showBattleBagOverlay(0);
                            } else {
                                dismissBattleBagOverlay();
                                PokeZCompanion.nativeRequestBattleItem(itemId, origSlot, 0);
                            }
                        });
                    }
                    LinearLayout.LayoutParams clp = new LinearLayout.LayoutParams(0, -1, 1f);
                    if (c > 0) clp.setMarginStart(dp(10));
                    row.addView(card, clp);
                } else {
                    LinearLayout empty = new LinearLayout(activity);
                    empty.setGravity(Gravity.CENTER);
                    empty.setBackground(PokeZTheme.recessedSlot(activity, 12));
                    empty.addView(txt("Empty", 12f, 0xff475569, true));
                    LinearLayout.LayoutParams elp = new LinearLayout.LayoutParams(0, -1, 1f);
                    if (c > 0) elp.setMarginStart(dp(10));
                    row.addView(empty, elp);
                }
            }
            grid.addView(row, new LinearLayout.LayoutParams(-1, 0, 1f));
        }
        root.addView(grid, glp);
        showBattleBagFullscreenDialog(root);
    }

    private void renderBattleBagMovePpModal() {
        final int itemId = battleBagSelectedItemId;
        String itemNm = itemNames.get(itemId);
        if (itemNm == null || itemNm.isEmpty()) itemNm = "Item #" + itemId;
        JSONArray party = lastLiveObj != null ? lastLiveObj.optJSONArray("party") : null;
        JSONObject mon = (party != null && battleBagTargetSlot >= 0 && battleBagTargetSlot < party.length())
                ? party.optJSONObject(battleBagTargetSlot) : null;
        int origSlot = mon != null ? Math.max(0, Math.min(5, mon.optInt("slot", battleBagTargetSlot + 1) - 1)) : 0;

        LinearLayout root = new LinearLayout(activity);
        root.setOrientation(LinearLayout.VERTICAL);
        root.setBackground(PokeZTheme.glassPanel(activity, 0xff0d1b33, 0xff060d1b, 0xff38bdf8, 1, 0));
        root.setPadding(dp(16), dp(12), dp(16), dp(14));

        LinearLayout hdr = new LinearLayout(activity);
        hdr.setOrientation(LinearLayout.HORIZONTAL);
        hdr.setGravity(Gravity.CENTER_VERTICAL);
        TextView backBtn = txt("← Back to Pokémon", 12f, 0xffffffff, true);
        backBtn.setPadding(dp(12), dp(7), dp(12), dp(7));
        backBtn.setBackground(PokeZTheme.battleGlossCmd(activity, 0xff3b82f6, 0xff1d4ed8, 0xff1e3a8a, 0xff93c5fd, 9));
        backBtn.setOnClickListener(v -> {
            battleBagTargetMode = 1;
            lastBattleBagKey = "";
            showBattleBagOverlay(0);
        });
        hdr.addView(backBtn);
        hdr.addView(txt("   Restore PP with " + itemNm + " — Choose a move", 15f, 0xffffffff, true),
                new LinearLayout.LayoutParams(0, -2, 1f));
        root.addView(hdr);

        LinearLayout list = new LinearLayout(activity);
        list.setOrientation(LinearLayout.VERTICAL);
        list.setPadding(dp(14), dp(14), dp(14), dp(14));
        list.setBackground(PokeZTheme.glassPanel(activity, 0xff10223e, 0xff081224, 0x8838bdf8, 1, 14));
        LinearLayout.LayoutParams llp = new LinearLayout.LayoutParams(-1, 0, 1f);
        llp.topMargin = dp(10);

        JSONArray mvs = mon != null ? mon.optJSONArray("moves") : null;
        for (int m = 0; m < 4; m++) {
            final int mvSlot = m;
            int mvId = (mvs != null && m < mvs.length()) ? mvs.optInt(m, 0) : 0;
            if (mvId <= 0) continue;
            LinearLayout row = buildFacilityMoveRow(mvId, false, "RESTORE PP", () -> {
                dismissBattleBagOverlay();
                PokeZCompanion.nativeRequestBattleItem(itemId, origSlot, mvSlot);
            });
            LinearLayout.LayoutParams rlp = new LinearLayout.LayoutParams(-1, -2);
            if (m > 0) rlp.topMargin = dp(8);
            list.addView(row, rlp);
        }
        root.addView(list, llp);
        showBattleBagFullscreenDialog(root);
    }

    private void showBattleBagFullscreenDialog(View root) {
        if (activity.isFinishing() || activity.isDestroyed()) return;
        replacingOverlayDialog = true;
        Dialog prev = battleBagDialog;
        battleBagDialog = null;
        if (prev != null) {
            try {
                if (prev.isShowing()) prev.dismiss();
            } catch (Exception ignored) {
            }
        }
        setHudSoftPause(true);
        Dialog d = PokeZTheme.createFullscreenDialog(activity, root, 0xee070f1d);
        d.setCancelable(true);
        d.setOnDismissListener(dlg -> syncOverlaySoftPause());
        d.setOnKeyListener((dlg, code, ev) -> {
            if (ev.getAction() == KeyEvent.ACTION_UP
                    && (code == KeyEvent.KEYCODE_BUTTON_B || code == KeyEvent.KEYCODE_BACK)) {
                if (battleBagTargetMode == 2) {
                    battleBagTargetMode = 1;
                    lastBattleBagKey = "";
                    showBattleBagOverlay(0);
                } else if (battleBagTargetMode == 1) {
                    battleBagTargetMode = 0;
                    lastBattleBagKey = "";
                    showBattleBagOverlay(0);
                } else {
                    dismissBattleBagOverlay();
                }
                return true;
            }
            return false;
        });
        d.show();
        battleBagDialog = d;
        replacingOverlayDialog = false;
        syncOverlaySoftPause();
    }
}
