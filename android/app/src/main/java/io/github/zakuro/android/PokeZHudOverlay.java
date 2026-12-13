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
    private boolean battlePartyOpen = false;
    private boolean battleDeckCollapsed = false;
    private int battleTickCount = 0;
    private boolean xMenuHmOpen = false;
    private float pipSwipeStartX = 0f;
    private Dialog strInputDialog = null;
    private int lastStrInputSessionId = 0;
    private Dialog introOverlayDialog = null;
    private String lastIntroOverlayKey = "";
    private int introSelectedStarterIdx = -1;
    private Dialog facilityOverlayDialog = null;
    private int uiFacilityKind = 0;
    private String lastFacilityOverlayKey = "";
    private int facilitySelectedIdx = 0;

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
            int sceneCode = (bits >> 4) & 0xF;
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
            if (nextPrompt != prevPrompt) {
                uiBattlePromptState = nextPrompt;
                if (nextPrompt == 3 || nextPrompt == 4) {
                    battlePartyOpen = true;
                    battleDeckCollapsed = false;
                } else if (nextPrompt == 0 && (prevPrompt == 3 || prevPrompt == 4)) {
                    battlePartyOpen = false;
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
            if (!nextInBattle || uiRawBottomVisible) {
                megaArmed = false;
                battlePartyOpen = false;
            }
            if (!nextInBattle) {
                battleDeckCollapsed = false;
                battleTickCount = 0;
                uiBattlePromptState = 0;
            }
            if (!nextXMenu) {
                xMenuHmOpen = false;
            }
            String raw = PokeZCompanion.nativeLiveHudJson();
            if (raw != null && !raw.equals(lastLiveJson)) {
                lastLiveJson = raw;
                try {
                    lastLiveObj = new JSONObject(raw);
                } catch (Exception ignored) {
                }
            }
            renderLocationPill();
            renderPip();
            renderBattleTopBar();
            renderBattleDock();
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
        } else if (uiSceneCode >= 5) {
            boolean liveChanged = false;
            if ((uiSceneCode == 7 || uiSceneCode == 8 || uiSceneCode == 10 || uiSceneCode == 11)
                    && (++battleTickCount % 2 == 0)) {
                String raw = PokeZCompanion.nativeLiveHudJson();
                if (raw != null && !raw.equals(lastLiveJson)) {
                    lastLiveJson = raw;
                    try {
                        lastLiveObj = new JSONObject(raw);
                        liveChanged = true;
                    } catch (Exception ignored) {
                    }
                }
            }
            pollTownMapAndSync(liveChanged);
        } else if (uiInBattle && !uiRawBottomVisible && (++battleTickCount % 2 == 0)) {
            String raw = PokeZCompanion.nativeLiveHudJson();
            if (raw != null && !raw.equals(lastLiveJson)) {
                lastLiveJson = raw;
                try {
                    lastLiveObj = new JSONObject(raw);
                } catch (Exception ignored) {
                }
                renderBattleTopBar();
                renderBattleDock();
            }
        }
    }

    boolean isLiveMapActive() {
        boolean inBattle = uiInBattle || (lastLiveObj != null && lastLiveObj.optBoolean("in_battle"));
        int zoneId = lastLiveObj != null ? lastLiveObj.optInt("zone_id", -1) : -1;
        return cfg.pipEnabled && !cfg.pipCollapsed && pipScreen == 0 && dexReady
                && uiSceneCode == 1 && uiOverworldReady && zoneId >= 0 && !inBattle && !uiXMenuOpen;
    }

    /** High-frequency minimap update (~160 ms) while MAP PiP tab is open so dot & chunks follow smoothly. */
    void tickMapFast() {
        if (!isLiveMapActive()) return;
        String raw = PokeZCompanion.nativeLiveHudJson();
        boolean liveChanged = raw != null && !raw.equals(lastLiveJson);
        if (liveChanged) {
            lastLiveJson = raw;
            try {
                lastLiveObj = new JSONObject(raw);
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
        if (liveChanged && lastLiveObj != null) {
            pipMapView.updatePlayer(
                    (float) lastLiveObj.optDouble("player_tx"),
                    (float) lastLiveObj.optDouble("player_ty"),
                    lastLiveObj.optInt("player_rot"),
                    zoneId >= 0,
                    lastLiveObj.optString("pos_src", ""));
        }
        if (liveChanged || mapChanged) {
            updatePipMapHeader();
        }
    }

    void tick() {
        if (!dexReady && System.currentTimeMillis() - lastDexCheckMs > 3000L) {
            lastDexCheckMs = System.currentTimeMillis();
            loadStaticDataAsync();
        }
        String raw = PokeZCompanion.nativeLiveHudJson();
        boolean liveChanged = raw != null && !raw.equals(lastLiveJson);
        if (liveChanged) {
            lastLiveJson = raw;
            try {
                lastLiveObj = new JSONObject(raw);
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
            if (lastLiveObj != null) {
                pipMapView.updatePlayer(
                        (float) lastLiveObj.optDouble("player_tx"),
                        (float) lastLiveObj.optDouble("player_ty"),
                        lastLiveObj.optInt("player_rot"),
                        zoneId >= 0,
                        lastLiveObj.optString("pos_src", ""));
            }
        }

        if (liveChanged) {
            int repelSteps = lastLiveObj != null ? lastLiveObj.optInt("repel_steps", 0) : 0;
            renderLocationPill();
            if (!cfg.pipCollapsed && pipScreen == 0 && lastPipShellState == 0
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
                    caughtSet.clear();
                    caughtSet.addAll(cSet);
                    seenSet.clear();
                    seenSet.addAll(sSet);
                    dexReady = true;
                    renderLocationPill();
                    renderPip();
                    renderBattleTopBar();
                    renderBattleDock();
                    renderXMenu();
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
        tv.setTextSize(sp);
        tv.setTextColor(color);
        if (bold) tv.setTypeface(Typeface.DEFAULT_BOLD);
        return tv;
    }

    private TextView badge(String s, int color) {
        TextView tv = txt(s, 9, 0xffffffff, true);
        tv.setPadding(dp(5), dp(1), dp(5), dp(1));
        tv.setBackground(boxBg(color, 0, 0, 4));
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
        if (!(battleRoot.getLayoutParams() instanceof WindowManager.LayoutParams) || !battleRoot.isAttachedToWindow()) {
            return;
        }
        WindowManager.LayoutParams lp = (WindowManager.LayoutParams) battleRoot.getLayoutParams();
        int wantWidth = fullWidth ? -1 : -2;
        int wantGravity = Gravity.BOTTOM | (fullWidth ? Gravity.FILL_HORIZONTAL : Gravity.CENTER_HORIZONTAL);
        if (lp.width != wantWidth || lp.gravity != wantGravity) {
            lp.width = wantWidth;
            lp.gravity = wantGravity;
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
                cfg.pipCollapsed = false;
                try { cfg.save(activity); } catch (Exception ignored) {}
                renderPip();
            });
            utilRow.addView(eyeBtn, new LinearLayout.LayoutParams(dp(34), dp(34)));
            LinearLayout.LayoutParams glp = new LinearLayout.LayoutParams(dp(34), dp(34));
            glp.setMarginStart(dp(6));
            utilRow.addView(gearBtn, glp);
            pipRoot.addView(utilRow);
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
        if (lastLiveObj != null) {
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
        minusBtn.setOnClickListener(v -> pipMapView.zoomBy(0.77f));
        LinearLayout.LayoutParams mlp = new LinearLayout.LayoutParams(-2, -2);
        mlp.setMarginStart(dp(4));
        hdr.addView(minusBtn, mlp);

        TextView plusBtn = txt("+", 10, 0xffe2e8f0, true);
        plusBtn.setPadding(dp(7), dp(1), dp(7), dp(1));
        plusBtn.setBackground(boxBg(KALOS_NAVY, 0xff334155, 1, 5));
        plusBtn.setOnClickListener(v -> pipMapView.zoomBy(1.3f));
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
        if (onTap != null) btn.setOnClickListener(v -> onTap.run());
        return btn;
    }

    private void renderBattleTopBar() {
        battleTopRoot.removeAllViews();
        battleTopRoot.setVisibility(View.GONE);
        syncTouchable(battleTopRoot, false);
    }

    private TextView actionPill(String label, int bg, int border, Runnable onTap) {
        TextView tv = txt(label, 10, 0xffffffff, true);
        tv.setGravity(Gravity.CENTER);
        tv.setPadding(dp(9), dp(5), dp(9), dp(5));
        tv.setBackground(boxBg(bg, border, border != 0 ? 1 : 0, 7));
        if (onTap != null) {
            tv.setOnClickListener(v -> onTap.run());
        }
        return tv;
    }

    private void renderBattleDock() {
        battleRoot.removeAllViews();
        boolean inBattle = uiInBattle || (lastLiveObj != null && lastLiveObj.optBoolean("in_battle"));
        if (!inBattle || uiSceneCode == 12) {
            battleRoot.setBackground(null);
            battleRoot.setBackground(null);
            syncBattleDockWindow(false);
            battleRoot.setVisibility(View.GONE);
            syncTouchable(battleRoot, false);
            return;
        }

        boolean eidosMode = cfg.oneScreenMode && cfg.nativeGen6Ui;
        if (!eidosMode) {
            battleRoot.setBackground(null);
            syncBattleDockWindow(false);
            renderLegacyBattleDock();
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
                    int eT1 = eObj.optInt("t1", 0);
                    int eT2 = eObj.optInt("t2", 255);
                    String eName = (eBtl.optBoolean("is_shiny") ? "★ " : "")
                            + eObj.optString("name", "#" + eSp) + " Lv" + eBtl.optInt("level");
                    strip.addView(txt("vs " + eName + " ", 10, 0xfff8fafc, true));
                    if (eT1 >= 0 && eT1 < TYPE_SHORT.length) strip.addView(badge(TYPE_SHORT[eT1], TYPE_COLORS[eT1]));
                    if (eT2 >= 0 && eT2 < TYPE_SHORT.length && eT2 != eT1) strip.addView(badge(TYPE_SHORT[eT2], TYPE_COLORS[eT2]));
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
            return;
        }

        battleRoot.setBackground(PokeZTheme.battleLowerDeckBg(activity));
        syncBattleDockWindow(true);

        JSONObject pBtl = lastLiveObj != null ? lastLiveObj.optJSONObject("player_battler") : null;
        JSONObject eBtl = lastLiveObj != null ? lastLiveObj.optJSONObject("enemy_battler") : null;
        JSONArray moves = pBtl != null ? pBtl.optJSONArray("moves") : null;
        JSONArray party = lastLiveObj != null ? lastLiveObj.optJSONArray("party") : null;
        JSONArray balls = lastLiveObj != null ? lastLiveObj.optJSONArray("pokeballs") : null;
        int eSp = eBtl != null ? eBtl.optInt("species") : 0;
        JSONObject eObj = (dexReady && eSp > 0) ? speciesById.get(eSp) : null;
        int eT1 = eObj != null ? eObj.optInt("t1", 0) : -1;
        int eT2 = eObj != null ? eObj.optInt("t2", 255) : 255;
        int eAbl = eBtl != null ? eBtl.optInt("ability", 0) : 0;

        // Persistent edge-to-edge lower combat command deck sitting cleanly inside the consolidated bottom band
        LinearLayout dock = new LinearLayout(activity);
        dock.setOrientation(LinearLayout.VERTICAL);
        dock.setBackground(null);
        dock.setPadding(dp(10), dp(4), dp(10), dp(4));

        boolean hasBalls = balls != null && balls.length() > 0;

        // 0. Contextual Shift-Mode Prompt banner ("Will you switch your Pokémon?") when WaitYesNo is live
        if (uiBattlePromptState == 1) {
            LinearLayout shiftRow = new LinearLayout(activity);
            shiftRow.setOrientation(LinearLayout.HORIZONTAL);
            shiftRow.setGravity(Gravity.CENTER_VERTICAL);
            shiftRow.setBackground(PokeZTheme.glassPanel(activity, 0xf0132544, 0xf00a1426, 0xaa38bdf8, 1, 10));
            shiftRow.setPadding(dp(10), dp(6), dp(10), dp(6));

            TextView promptTv = txt("Switch Pokémon before next foe?", 11f, 0xfff8fafc, true);
            promptTv.setSingleLine(true);
            promptTv.setEllipsize(TextUtils.TruncateAt.END);
            shiftRow.addView(promptTv, new LinearLayout.LayoutParams(0, -2, 1f));

            TextView yesBtn = actionPill("SWITCH POKÉMON (A)", 0xff16a34a, 0xff86efac,
                    () -> PokeZCompanion.nativeUiAction(77));
            yesBtn.setBackground(PokeZTheme.battleGlossCmd(activity, 0xff22c55e, 0xff16a34a, 0xff14532d, 0xff86efac, 8));
            LinearLayout.LayoutParams ylp = new LinearLayout.LayoutParams(-2, -2);
            ylp.setMarginStart(dp(8));
            shiftRow.addView(yesBtn, ylp);

            TextView noBtn = actionPill("KEEP FIGHTING (B)", 0xff1d4ed8, 0xff93c5fd,
                    () -> PokeZCompanion.nativeUiAction(78));
            noBtn.setBackground(PokeZTheme.battleGlossCmd(activity, 0xff3b82f6, 0xff2563eb, 0xff1e3a8a, 0xff93c5fd, 8));
            LinearLayout.LayoutParams nlp = new LinearLayout.LayoutParams(-2, -2);
            nlp.setMarginStart(dp(6));
            shiftRow.addView(noBtn, nlp);

            LinearLayout.LayoutParams srlp = new LinearLayout.LayoutParams(-1, -2);
            srlp.bottomMargin = dp(5);
            dock.addView(shiftRow, srlp);
        }

        // 1. Expanded Combat Command Deck OR Inline 6-Slot Party Switch Grid
        if (battlePartyOpen) {
            LinearLayout partyPod = new LinearLayout(activity);
            partyPod.setOrientation(LinearLayout.VERTICAL);
            partyPod.setBackground(PokeZTheme.battleCarouselPod(activity));
            partyPod.setPadding(dp(7), dp(7), dp(7), dp(7));

            if (uiBattlePromptState == 3 || uiBattlePromptState == 4) {
                LinearLayout phRow = new LinearLayout(activity);
                phRow.setOrientation(LinearLayout.HORIZONTAL);
                phRow.setGravity(Gravity.CENTER_VERTICAL);
                phRow.setPadding(dp(2), 0, dp(2), dp(5));
                String hdrTxt = uiBattlePromptState == 3
                        ? "FORCED SWITCH — Pick next Pokémon to send in"
                        : "SHIFT SWITCH — Pick Pokémon to send in";
                phRow.addView(txt(hdrTxt, 10.5f, 0xfffef08a, true), new LinearLayout.LayoutParams(0, -2, 1f));
                if (uiBattlePromptState == 4) {
                    TextView cancelShiftBtn = actionPill("KEEP FIGHTING (B)", 0xff1d4ed8, 0xff93c5fd,
                            () -> PokeZCompanion.nativeUiAction(79));
                    cancelShiftBtn.setBackground(PokeZTheme.battleGlossCmd(activity, 0xff3b82f6, 0xff2563eb, 0xff1e3a8a, 0xff93c5fd, 7));
                    phRow.addView(cancelShiftBtn);
                }
                partyPod.addView(phRow);
            }

            LinearLayout pGrid = new LinearLayout(activity);
            pGrid.setOrientation(LinearLayout.VERTICAL);
            for (int r = 0; r < 2; r++) {
                LinearLayout row = new LinearLayout(activity);
                row.setOrientation(LinearLayout.HORIZONTAL);
                if (r > 0) row.setPadding(0, dp(4), 0, 0);
                for (int c = 0; c < 3; c++) {
                    int idx = r * 3 + c;
                    if (party != null && idx < party.length()) {
                        JSONObject mon = party.optJSONObject(idx);
                        boolean isEgg = mon != null && mon.optBoolean("is_egg");
                        int sp = mon != null ? mon.optInt("species") : 0;
                        int hp = mon != null ? mon.optInt("hp") : 0;
                        int hpMax = mon != null ? Math.max(1, mon.optInt("hp_max", 1)) : 1;
                        JSONObject spObj = speciesById.get(sp);
                        int t1 = spObj != null ? spObj.optInt("t1", 0) : 0;
                        int typeC = (t1 >= 0 && t1 < TYPE_COLORS.length) ? TYPE_COLORS[t1] : KALOS_BLUE;
                        String monName = isEgg ? "Egg" : (spObj != null ? spObj.optString("name", "#" + sp) : ("#" + sp));

                        LinearLayout card = new LinearLayout(activity);
                        card.setOrientation(LinearLayout.HORIZONTAL);
                        card.setGravity(Gravity.CENTER_VERTICAL);
                        card.setPadding(dp(5), dp(4), dp(6), dp(4));
                        card.setBackground(PokeZTheme.glassPanel(activity,
                                hp == 0 && !isEgg ? 0xff261218 : 0xff16294b,
                                hp == 0 && !isEgg ? 0xff140a0e : 0xff0c182f,
                                hp == 0 && !isEgg ? 0xffef4444 : typeC, 1, 8));
                        if (!isEgg && hp > 0 && mon != null) {
                            final int targetSlot = Math.max(0, Math.min(5, mon.optInt("slot", idx + 1) - 1));
                            card.setOnClickListener(v -> {
                                battlePartyOpen = false;
                                PokeZCompanion.nativeUiAction(71 + targetSlot);
                                renderBattleDock();
                            });
                        }

                        View stripe = new View(activity);
                        stripe.setBackground(boxBg(hp == 0 && !isEgg ? 0xffdc2626 : typeC, 0, 0, 2));
                        LinearLayout.LayoutParams slp = new LinearLayout.LayoutParams(dp(3), -1);
                        slp.setMarginEnd(dp(5));
                        card.addView(stripe, slp);

                        View spIcon = PokeZSprites.pokemonIconView(activity, isEgg ? 0 : sp, 28, typeC);
                        LinearLayout.LayoutParams silp = (LinearLayout.LayoutParams) spIcon.getLayoutParams();
                        silp.setMarginEnd(dp(4));
                        card.addView(spIcon, silp);

                        LinearLayout pCol = new LinearLayout(activity);
                        pCol.setOrientation(LinearLayout.VERTICAL);
                        LinearLayout nmRow = new LinearLayout(activity);
                        nmRow.setGravity(Gravity.CENTER_VERTICAL);
                        TextView nTv = txt(monName, 9.5f, hp == 0 && !isEgg ? 0xfffca5a5 : 0xffffffff, true);
                        nTv.setSingleLine(true);
                        nTv.setEllipsize(TextUtils.TruncateAt.END);
                        nmRow.addView(nTv, new LinearLayout.LayoutParams(0, -2, 1f));
                        if (!isEgg && hp == 0) {
                            nmRow.addView(badge("FNT", 0xffdc2626));
                        }
                        pCol.addView(nmRow);
                        pCol.addView(txt(isEgg ? "EGG" : ("Lv." + mon.optInt("level") + " · " + hp + "/" + hpMax),
                                8.5f, 0xffcbd5e1, false));
                        if (!isEgg) {
                            LinearLayout hpBar = makeHpBar(hp, hpMax, 4);
                            LinearLayout.LayoutParams hlp = new LinearLayout.LayoutParams(-1, dp(4));
                            hlp.topMargin = dp(2);
                            pCol.addView(hpBar, hlp);
                        }
                        card.addView(pCol, new LinearLayout.LayoutParams(0, -2, 1f));
                        LinearLayout.LayoutParams clp = new LinearLayout.LayoutParams(0, -2, 1f);
                        if (c > 0) clp.setMarginStart(dp(4));
                        row.addView(card, clp);
                    } else {
                        LinearLayout empty = new LinearLayout(activity);
                        empty.setGravity(Gravity.CENTER);
                        empty.setPadding(dp(4), dp(12), dp(4), dp(12));
                        empty.setBackground(PokeZTheme.recessedSlot(activity, 8));
                        empty.addView(txt("Empty", 9, 0xff475569, true));
                        LinearLayout.LayoutParams elp = new LinearLayout.LayoutParams(0, -1, 1f);
                        if (c > 0) elp.setMarginStart(dp(4));
                        row.addView(empty, elp);
                    }
                }
                pGrid.addView(row);
            }
            partyPod.addView(pGrid);

            LinearLayout pAct = new LinearLayout(activity);
            pAct.setOrientation(LinearLayout.HORIZONTAL);
            pAct.setPadding(0, dp(5), 0, 0);
            TextView swBtn = actionPill("Open 3DS Switch Screen", 0xff15803d, 0xff4ade80, () -> {
                battlePartyOpen = false;
                PokeZCompanion.nativeUiAction(21);
                renderBattleDock();
            });
            swBtn.setBackground(PokeZTheme.battleGlossCmd(activity, 0xff22c55e, 0xff16a34a, 0xff14532d, 0xff86efac, 8));
            pAct.addView(swBtn, new LinearLayout.LayoutParams(0, -2, 1f));
            TextView collapseBtn = actionPill("▾", 0xff1e293b, 0xff475569, () -> {
                battleDeckCollapsed = true;
                renderBattleDock();
            });
            LinearLayout.LayoutParams colLp = new LinearLayout.LayoutParams(dp(34), -2);
            colLp.setMarginStart(dp(5));
            pAct.addView(collapseBtn, colLp);
            partyPod.addView(pAct);
            dock.addView(partyPod);
        } else {
            // Compact Battle Command Deck:
            // Upper: [Mega Orb Capsule + compact foe intel above 2x2 Move Grid] (left) | [Frosted-Glass 3-Ball Carousel Pod] (right)
            // Lower: Stadium-Pill [BAG] | [POKÉMON] | [RUN]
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
                    9f, megaArmed ? 0xfffef08a : 0xffffffff, true);
            megaTv.setShadowLayer(2f, 0f, dp(1), 0xaa000000);
            megaPill.addView(megaTv);
            megaPill.setOnClickListener(v -> {
                megaArmed = !megaArmed;
                renderBattleDock();
            });
            megaBar.addView(megaPill);
            megaBar.addView(new View(activity), new LinearLayout.LayoutParams(dp(4), 1, 1f));
            if (uiMacroBusy) {
                megaBar.addView(badge("SENDING…", 0xffd97706));
            }
            if (lastLiveObj != null && lastLiveObj.optBoolean("hard_level_cap")) {
                megaBar.addView(badge("CAP Lv." + lastLiveObj.optInt("level_cap", 12), 0xffd97706));
            }
            if (eBtl != null && eObj != null) {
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

            LinearLayout movesGrid = buildBattleMovesGrid(moves, eObj, eT1, eT2, eAbl);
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

        // Bottom Stadium-Pill 3-Button Command Bar: BAG | POKÉMON (or ◀ MOVES) | RUN
        LinearLayout cmdRow = new LinearLayout(activity);
        cmdRow.setOrientation(LinearLayout.HORIZONTAL);
        cmdRow.setPadding(0, dp(4), 0, 0);
        LinearLayout bagBtn = glossCmdBtn("BAG", PokeZTheme.ICON_BAG,
                0xfffbbf24, 0xffe67e22, 0xffb45309, 0xfffef08a,
                () -> PokeZCompanion.nativeUiAction(20));
        LinearLayout partyBtn = glossCmdBtn(battlePartyOpen ? "◀ MOVES" : "POKÉMON", PokeZTheme.ICON_POKEBALL,
                0xff4ade80, 0xff16a34a, 0xff15803d, battlePartyOpen ? 0xffffffff : 0xffbbf7d0, () -> {
                    battlePartyOpen = !battlePartyOpen;
                    renderBattleDock();
                });
        LinearLayout runBtn = glossCmdBtn("RUN", PokeZTheme.ICON_RUN,
                0xff60a5fa, 0xff2563eb, 0xff1d4ed8, 0xffbfdbfe,
                () -> PokeZCompanion.nativeUiAction(22));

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
        syncTouchable(battleRoot, true);
    }

    private LinearLayout buildBattleMovesGrid(JSONArray moves, JSONObject eObj, int eT1, int eT2, int eAbl) {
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
                int code = (megaArmed ? 11 : 1) + slotIdx;
                megaArmed = false;
                battlePartyOpen = false;
                PokeZCompanion.nativeUiAction(code);
                renderBattleDock();
            });

            View emblem = PokeZTheme.typeEmblemView(activity, mvType, 17);
            LinearLayout.LayoutParams elp = (LinearLayout.LayoutParams) emblem.getLayoutParams();
            elp.setMarginEnd(dp(6));
            chip.addView(emblem, elp);

            LinearLayout contentCol = new LinearLayout(activity);
            contentCol.setOrientation(LinearLayout.VERTICAL);

            TextView nm = txt(mvName, 11f, 0xffffffff, true);
            nm.setSingleLine(true);
            nm.setEllipsize(TextUtils.TruncateAt.END);
            nm.setShadowLayer(2f, 0f, dp(1), 0xbb000000);
            contentCol.addView(nm);

            LinearLayout meta = new LinearLayout(activity);
            meta.setGravity(Gravity.CENTER_VERTICAL);
            meta.setPadding(0, dp(1), 0, 0);
            if (mvMeta != null && mvType >= 0 && mvType < TYPE_SHORT.length) {
                meta.addView(badge(TYPE_SHORT[mvType], 0x88081224));
                String catTag = (mvCat == 0) ? "STA" : (mvCat == 2 ? "SPC" : "PHY");
                meta.addView(badge(catTag, 0x88081224));
                if (mvCat == 0) {
                    meta.addView(badge("STAT", 0x881e293b));
                } else if (eObj != null) {
                    float mult = PokeZCompanion.nativeMoveEffectiveness(mvType, eT1, eT2 == 255 ? -1 : eT2, eAbl, false);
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
        int eT1 = eObj.optInt("t1", 0);
        int eT2 = eObj.optInt("t2", 255);
        int eAbl = eBtl.optInt("ability", 0);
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
                float mult = PokeZCompanion.nativeMoveEffectiveness(mvType, eT1, eT2 == 255 ? -1 : eT2, eAbl, false);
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
            throwBtn.setOnClickListener(v -> PokeZCompanion.nativeQuickThrowBall(chosenId));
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

        // Sheet 1 #02 & Sheet 4: Full-height docked right Classic Side Menu over 40% dimmed overworld scrim
        int screenW = activity.getResources().getDisplayMetrics().widthPixels;
        int drawerW = Math.max(dp(236), Math.min(dp(304), Math.round(screenW * 0.34f)));

        LinearLayout container = new LinearLayout(activity);
        container.setOrientation(LinearLayout.HORIZONTAL);

        View scrim = new View(activity);
        scrim.setBackgroundColor(0x66060d1a);
        scrim.setOnClickListener(v -> PokeZCompanion.nativeUiAction(46));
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

        // 8 offline-first Classic Side Menu items
        String[] labels = {
            "Pokédex", "Pokémon", "Bag", "Trainer Card",
            "Save", "Pokémon-Amie", "Super Training", "Options"
        };
        int[] iconIds = {
            PokeZTheme.ICON_POKEDEX, PokeZTheme.ICON_POKEBALL, PokeZTheme.ICON_BAG, PokeZTheme.ICON_TRAINER_CARD,
            PokeZTheme.ICON_SAVE, PokeZTheme.ICON_AMIE, PokeZTheme.ICON_SUPER_TRAINING, PokeZTheme.ICON_SETTINGS
        };
        Runnable[] actions = {
            () -> { if (hostActions != null) hostActions.openMenuHub(1, true); },
            () -> { if (hostActions != null) hostActions.openMenuHub(0, true); },
            () -> { if (hostActions != null) hostActions.openMenuHub(2, true); },
            () -> { if (hostActions != null) hostActions.openMenuHub(4, true); },
            () -> { if (hostActions != null) hostActions.openMenuHub(4, true); },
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
            rowBtn.setPadding(dp(14), dp(8), dp(14), dp(8));
            rowBtn.setMinimumHeight(dp(48));
            rowBtn.setOnClickListener(v -> act.run());

            View ic = PokeZTheme.iconView(activity, iconIds[i], 24, 0xffffffff);
            LinearLayout.LayoutParams ilp = (LinearLayout.LayoutParams) ic.getLayoutParams();
            ilp.setMarginEnd(dp(12));
            rowBtn.addView(ic, ilp);

            TextView lbl = txt(labels[i], 15.5f, 0xffffffff, true);
            lbl.setShadowLayer(2f, 0f, dp(1), 0x88000000);
            rowBtn.addView(lbl, new LinearLayout.LayoutParams(0, -2, 1f));

            LinearLayout.LayoutParams rlp = xMenuHmOpen
                    ? new LinearLayout.LayoutParams(-1, dp(48))
                    : new LinearLayout.LayoutParams(-1, 0, 1f);
            if (i > 0) rlp.topMargin = dp(xMenuHmOpen ? 6 : 8);
            stack.addView(rowBtn, rlp);
        }

        // Compact Kalos Z Utility Row: PC Box | Wardrobe | PSS | HM
        LinearLayout utilRow = new LinearLayout(activity);
        utilRow.setOrientation(LinearLayout.HORIZONTAL);
        utilRow.setPadding(0, dp(10), 0, 0);
        TextView pcBtn = actionPill("PC Box", KALOS_NAVY, 0xff3b82f6, () -> {
            if (hostActions != null) hostActions.openMenuHub(3, true);
        });
        pcBtn.setBackground(PokeZTheme.glossButton(activity, 0xff1e3a8a, 0xff162954, 0xff60a5fa, 8));
        pcBtn.setTextSize(11f);
        pcBtn.setPadding(dp(4), dp(10), dp(4), dp(10));
        TextView wardBtn = actionPill("Wardrobe", KALOS_NAVY, 0xff3b82f6, () -> {
            PokeZCompanion.nativeUiAction(46);
            if (hostActions != null) hostActions.openWardrobe();
        });
        wardBtn.setBackground(PokeZTheme.glossButton(activity, 0xff1e3a8a, 0xff162954, 0xff60a5fa, 8));
        wardBtn.setTextSize(11f);
        wardBtn.setPadding(dp(4), dp(10), dp(4), dp(10));
        TextView pssBtn = actionPill("PSS", KALOS_NAVY, 0xfff59e0b, () -> {
            PokeZCompanion.nativeUiAction(48);
        });
        pssBtn.setBackground(PokeZTheme.glossButton(activity, 0xffb45309, 0xff78350f, 0xfffbbf24, 8));
        pssBtn.setTextSize(11f);
        pssBtn.setPadding(dp(4), dp(10), dp(4), dp(10));
        TextView hmBtn = actionPill(xMenuHmOpen ? "HM ▲" : "HM ▾",
                xMenuHmOpen ? KALOS_BLUE : 0xff1e293b, 0xff38bdf8, () -> {
                    xMenuHmOpen = !xMenuHmOpen;
                    renderXMenu();
                });
        hmBtn.setBackground(PokeZTheme.glossButton(activity,
                xMenuHmOpen ? 0xff2563eb : 0xff1e3a8a, 0xff162954, 0xff38bdf8, 8));
        hmBtn.setTextSize(11f);
        hmBtn.setPadding(dp(4), dp(10), dp(4), dp(10));
        utilRow.addView(pcBtn, new LinearLayout.LayoutParams(0, -2, 1f));
        LinearLayout.LayoutParams wlp = new LinearLayout.LayoutParams(0, -2, 1f);
        wlp.setMarginStart(dp(4));
        utilRow.addView(wardBtn, wlp);
        LinearLayout.LayoutParams plp = new LinearLayout.LayoutParams(0, -2, 1f);
        plp.setMarginStart(dp(4));
        utilRow.addView(pssBtn, plp);
        LinearLayout.LayoutParams hlp = new LinearLayout.LayoutParams(0, -2, 0.8f);
        hlp.setMarginStart(dp(4));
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
                        if (hmIds[idx] == 19) PokeZCompanion.nativeUiAction(41);
                    });
                    b.setTextSize(9);
                    b.setPadding(dp(3), dp(4), dp(3), dp(4));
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
        closeBtn.setTextSize(13.5f);
        closeBtn.setPadding(dp(12), dp(11), dp(12), dp(11));
        LinearLayout.LayoutParams clp = new LinearLayout.LayoutParams(-1, -2);
        clp.topMargin = dp(10);
        drawer.addView(closeBtn, clp);

        container.addView(drawer, new LinearLayout.LayoutParams(drawerW, -1));
        xMenuRoot.addView(container, new LinearLayout.LayoutParams(-1, -1));
        xMenuRoot.setVisibility(View.VISIBLE);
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
                || uiSceneCode == 9 || uiSceneCode == 10 || uiSceneCode == 11) {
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
            if ((uiSceneCode == 10 || uiSceneCode == 11) && st.length >= 13) {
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
                touchChanged = (touchSeq != lastTownTouchSeq);
                if (touchChanged) {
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
        }
    }

    /** Returns {caughtCount, totalCount, displayZoneName} for Nearby Radar on the selected node. */
    private int[] findRadarStats(KalosTownMapData.KalosNode node) {
        if (node == null || node.radarZone == null || node.radarZone.isEmpty()) {
            return new int[]{0, 0};
        }
        String needle = node.radarZone.toLowerCase(Locale.ROOT);
        Set<Integer> zoneSpecies = new HashSet<>();
        for (int i = 0; i < zoneById.size(); i++) {
            int zid = zoneById.keyAt(i);
            JSONObject zo = zoneById.valueAt(i);
            String loc = zoneNames.get(zid);
            if ((loc == null || loc.isEmpty()) && zo != null) {
                loc = zo.optString("loc", "");
            }
            if (loc != null && loc.toLowerCase(Locale.ROOT).contains(needle)) {
                if (zo != null) {
                    JSONArray enc = zo.optJSONArray("sp");
                    if (enc != null) {
                        for (int k = 0; k < enc.length(); k++) {
                            int sid = enc.optInt(k);
                            if (sid > 0) zoneSpecies.add(sid);
                        }
                    }
                }
            }
        }
        if (zoneSpecies.isEmpty()) {
            for (int i = 0; i < speciesById.size(); i++) {
                int sid = speciesById.keyAt(i);
                JSONObject sp = speciesById.valueAt(i);
                JSONArray zones = sp != null ? sp.optJSONArray("zones") : null;
                if (zones == null) continue;
                for (int k = 0; k < zones.length(); k++) {
                    int zid = zones.optInt(k);
                    String loc = zoneNames.get(zid);
                    if (loc == null && zoneById.get(zid) != null) {
                        loc = zoneById.get(zid).optString("loc", "");
                    }
                    if (loc != null && loc.toLowerCase(Locale.ROOT).contains(needle)) {
                        zoneSpecies.add(sid);
                        break;
                    }
                }
            }
        }
        int caught = 0;
        for (int sid : zoneSpecies) {
            if (caughtSet.contains(sid)) caught++;
        }
        return new int[]{caught, zoneSpecies.size()};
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
        int mapX = Math.max(0, lastTownMapRect[0]);
        int mapY = Math.max(0, lastTownMapRect[1]);
        int mapW = lastTownMapRect[2];
        int mapH = lastTownMapRect[3];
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
        topBar.addView(titleTv, new LinearLayout.LayoutParams(0, -2, 1f));

        TextView pssJumpTop = txt("PSS", 11, 0xfffde68a, true);
        pssJumpTop.setPadding(dp(11), dp(6), dp(11), dp(6));
        pssJumpTop.setBackground(boxBg(0xff451a03, 0xaaf59e0b, 1, 9));
        pssJumpTop.setOnClickListener(v -> PokeZCompanion.nativeUiAction(48));
        topBar.addView(pssJumpTop);

        TextView amieJumpTop = txt("♥ Amie", 11, 0xfffbcfe8, true);
        amieJumpTop.setPadding(dp(11), dp(6), dp(11), dp(6));
        amieJumpTop.setBackground(boxBg(0xff500724, 0xaaf472b6, 1, 9));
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
        hexTop.addView(txt("Effort-o-Meter  ·  " + monHeader, 12, 0xfff8fafc, true), new LinearLayout.LayoutParams(0, -2, 1f));
        TextView evPill = txt(totalEv >= 510 ? "510 / 510 MAX!" : (totalEv + " / 510 EV"), 10.5f,
                totalEv >= 510 ? 0xff4ade80 : 0xff7dd3fc, true);
        hexTop.addView(evPill);
        hexCard.addView(hexTop);

        LinearLayout.LayoutParams evBarLp = new LinearLayout.LayoutParams(-1, -2);
        evBarLp.topMargin = dp(5);
        evBarLp.bottomMargin = dp(4);
        LinearLayout evBar = PokeZTheme.statBarView(activity, totalEv, 510, 0xff38bdf8, 0xff0284c7, 6);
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
            TextView c = txt(evLabels[i] + " " + evs[i], 9.5f, evs[i] >= 252 ? 0xff4ade80 : 0xffe2e8f0, evs[i] > 0);
            c.setGravity(Gravity.CENTER);
            c.setPadding(dp(2), dp(3), dp(2), dp(3));
            c.setBackground(boxBg(0xff0f1e36, 0x6638bdf8, 1, 6));
            LinearLayout.LayoutParams clp = new LinearLayout.LayoutParams(0, -2, 1f);
            if (i > 0) clp.setMarginStart(dp(3));
            evChips.addView(c, clp);
        }
        hexCard.addView(evChips);
        rightCol.addView(hexCard, new LinearLayout.LayoutParams(-1, 0, 1f));

        LinearLayout actionRow = new LinearLayout(activity);
        actionRow.setOrientation(LinearLayout.HORIZONTAL);
        actionRow.setGravity(Gravity.CENTER_VERTICAL);

        TextView switchBtn = txt("⇄ Switch Pokémon", 12, 0xffe0f2fe, true);
        switchBtn.setGravity(Gravity.CENTER);
        switchBtn.setPadding(dp(10), dp(11), dp(10), dp(11));
        switchBtn.setBackground(PokeZTheme.glossButton(activity, 0xff0f766e, 0xff115e59, 0xff5eead4, 12));
        switchBtn.setOnClickListener(v -> showSwitchPokemonDialog());
        actionRow.addView(switchBtn, new LinearLayout.LayoutParams(0, -2, 1f));

        TextView startBtn = txt("⚽ START REGIMEN", 13, 0xffffffff, true);
        startBtn.setGravity(Gravity.CENTER);
        startBtn.setPadding(dp(10), dp(11), dp(10), dp(11));
        startBtn.setBackground(PokeZTheme.glossButton(activity, 0xff3b82f6, 0xff1d4ed8, 0xff93c5fd, 12));
        startBtn.setOnClickListener(v -> PokeZCompanion.nativeUiAction(58));
        LinearLayout.LayoutParams srlp = new LinearLayout.LayoutParams(0, -2, 1.35f);
        srlp.setMarginStart(dp(8));
        actionRow.addView(startBtn, srlp);

        LinearLayout.LayoutParams sblp = new LinearLayout.LayoutParams(-1, -2);
        sblp.topMargin = dp(8);
        rightCol.addView(actionRow, sblp);
        townMapRightRoot.addView(rightCol, new LinearLayout.LayoutParams(-1, -1));

        // Bottom Bar (100% opaque below the custom 4:3 frame)
        LinearLayout bottomRow = new LinearLayout(activity);
        bottomRow.setClickable(true);
        bottomRow.setOrientation(LinearLayout.HORIZONTAL);
        bottomRow.setGravity(Gravity.CENTER_VERTICAL);
        bottomRow.setPadding(dp(12), dp(8), dp(12), dp(8));
        bottomRow.setBackground(PokeZTheme.glassPanel(activity, 0xff0b1528, 0xff070f1d, 0x8838bdf8, 1, 0));

        LinearLayout infoCard = new LinearLayout(activity);
        infoCard.setOrientation(LinearLayout.VERTICAL);
        infoCard.setPadding(dp(10), dp(7), dp(10), dp(7));
        infoCard.setBackground(PokeZTheme.glassPanel(activity, PokeZTheme.BG_CARD_TOP, PokeZTheme.BG_CARD_BOT, PokeZTheme.STROKE_SUBTLE, 1, 10));
        infoCard.addView(txt("CORE TRAINING & SANDBAGS", 10, 0xff93c5fd, true));
        infoCard.addView(txt("Tap the punching bag directly to earn EVs and discover new bags. Switch party members or jump tabs below.", 10.5f, 0xffe2e8f0, false));
        bottomRow.addView(infoCard, new LinearLayout.LayoutParams(0, -1, 1f));

        TextView pssJump = txt("PSS / O-Powers", 11, 0xffffffff, true);
        pssJump.setGravity(Gravity.CENTER);
        pssJump.setPadding(dp(10), dp(10), dp(10), dp(10));
        pssJump.setBackground(PokeZTheme.glossButton(activity, 0xffd97706, 0xff92400e, 0xfffde68a, 10));
        pssJump.setOnClickListener(v -> PokeZCompanion.nativeUiAction(48));
        LinearLayout.LayoutParams pjlp = new LinearLayout.LayoutParams(-2, -2);
        pjlp.setMarginStart(dp(8));
        bottomRow.addView(pssJump, pjlp);

        TextView amieJump = txt("♥ Pokémon-Amie", 11, 0xffffffff, true);
        amieJump.setGravity(Gravity.CENTER);
        amieJump.setPadding(dp(10), dp(10), dp(10), dp(10));
        amieJump.setBackground(PokeZTheme.glossButton(activity, 0xffec4899, 0xffbe185d, 0xfff9a8d4, 10));
        amieJump.setOnClickListener(v -> PokeZCompanion.nativeUiAction(49));
        LinearLayout.LayoutParams ajlp = new LinearLayout.LayoutParams(-2, -2);
        ajlp.setMarginStart(dp(6));
        bottomRow.addView(amieJump, ajlp);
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
                        1.028f,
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

            TextView stPill = txt("⚽ Super Training", 11, 0xffffffff, true);
            stPill.setPadding(dp(11), dp(5), dp(11), dp(5));
            stPill.setBackground(PokeZTheme.glossButton(activity, 0xff2563eb, 0xff1d4ed8, 0xff93c5fd, 9));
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

        TextView amieJumpTop = txt("♥ Amie", 11, 0xfffbcfe8, true);
        amieJumpTop.setPadding(dp(11), dp(6), dp(11), dp(6));
        amieJumpTop.setBackground(boxBg(0xff500724, 0xfff472b6, 1, 9));
        amieJumpTop.setOnClickListener(v -> PokeZCompanion.nativeUiAction(49));
        topBar.addView(amieJumpTop);

        TextView stJumpTop = txt("⚽ ST", 11, 0xffbae6fd, true);
        stJumpTop.setPadding(dp(11), dp(6), dp(11), dp(6));
        stJumpTop.setBackground(boxBg(0xff162642, 0xff38bdf8, 1, 9));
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
        bottomRow.setPadding(dp(12), dp(8), dp(12), dp(8));
        bottomRow.setBackground(PokeZTheme.glassPanel(activity, 0xff1b160a, 0xff100d06, 0x88f59e0b, 1, 0));

        TextView amieBtn = txt("♥ Pokémon-Amie", 12, 0xffffffff, true);
        amieBtn.setGravity(Gravity.CENTER);
        amieBtn.setPadding(dp(12), dp(10), dp(12), dp(10));
        amieBtn.setBackground(PokeZTheme.glossButton(activity, 0xffec4899, 0xffbe185d, 0xfff9a8d4, 10));
        amieBtn.setOnClickListener(v -> PokeZCompanion.nativeUiAction(49));
        bottomRow.addView(amieBtn, new LinearLayout.LayoutParams(0, -2, 1f));

        TextView stBtn = txt("⚽ Super Training", 12, 0xffffffff, true);
        stBtn.setGravity(Gravity.CENTER);
        stBtn.setPadding(dp(12), dp(10), dp(12), dp(10));
        stBtn.setBackground(PokeZTheme.glossButton(activity, 0xff2563eb, 0xff1d4ed8, 0xff93c5fd, 10));
        stBtn.setOnClickListener(v -> PokeZCompanion.nativeUiAction(50));
        LinearLayout.LayoutParams stlp = new LinearLayout.LayoutParams(0, -2, 1f);
        stlp.setMarginStart(dp(8));
        bottomRow.addView(stBtn, stlp);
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

    /** Enlarged Interactive Bottom + Nested Top Preview for Poké Mart Sell Item & Boutique Wardrobe. */
    private void renderDualBottomPrimaryOverlay(
            boolean isWardrobe, int mapX, int mapY, int mapW, int mapH, int screenW, int screenH) {
        int bgColor = isWardrobe ? 0xff1f1320 : 0xff0b1528;
        int panelTop = isWardrobe ? 0xff2b192b : 0xff162642;
        int panelBot = isWardrobe ? 0xff1a0f1c : 0xff0c1629;
        int accentColor = isWardrobe ? 0xfff472b6 : 0xff38bdf8;
        String screenTitle = isWardrobe ? "BOUTIQUE  ·  WARDROBE & FITTING" : "POKÉ MART  ·  SELL ITEM";
        String topFrameTitle = isWardrobe ? "FITTING PREVIEW (TOP SCREEN)" : "TOP SCREEN INFO";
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

            TextView titleTv = txt(screenTitle, 13.5f, 0xfff8fafc, true);
            titleTv.setGravity(Gravity.CENTER);
            topBar.addView(titleTv, new LinearLayout.LayoutParams(0, -2, 1f));

            TextView moneyPill = txt(moneyText, 11.5f, 0xfffef08a, true);
            moneyPill.setPadding(dp(10), dp(5), dp(10), dp(5));
            moneyPill.setBackground(boxBg(0xff451a03, 0xfff59e0b, 1, 9));
            topBar.addView(moneyPill);

            TextView okBtn = txt("Confirm (A)", 11, 0xffffffff, true);
            okBtn.setPadding(dp(10), dp(6), dp(10), dp(6));
            okBtn.setBackground(PokeZTheme.glossButton(activity, 0xff0284c7, 0xff0369a1, 0xff7dd3fc, 9));
            okBtn.setOnClickListener(v -> PokeZCompanion.nativeUiAction(30));
            LinearLayout.LayoutParams olp = new LinearLayout.LayoutParams(-2, -2);
            olp.setMarginStart(dp(8));
            topBar.addView(okBtn, olp);

            TextView cancelBtn = txt("Back (B)", 11, 0xffe2e8f0, true);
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

        TextView backBtn = txt("← Back (B)", 11, 0xffe2e8f0, true);
        backBtn.setPadding(dp(11), dp(6), dp(11), dp(6));
        backBtn.setBackground(boxBg(0xff1e293b, 0xff64748b, 1, 9));
        backBtn.setOnClickListener(v -> PokeZCompanion.nativeUiAction(31));
        topBar.addView(backBtn);

        TextView titleTv = txt(screenTitle, 14, 0xfff8fafc, true);
        titleTv.setGravity(Gravity.CENTER);
        topBar.addView(titleTv, new LinearLayout.LayoutParams(0, -2, 1f));

        TextView moneyPill = txt(moneyText, 11.5f, 0xfffef08a, true);
        moneyPill.setPadding(dp(10), dp(5), dp(10), dp(5));
        moneyPill.setBackground(boxBg(0xff451a03, 0xfff59e0b, 1, 9));
        topBar.addView(moneyPill);

        TextView expandBtn = txt(isWardrobe ? "⤢ Zoom Mirror" : "⤢ Expand Top", 11, 0xffffffff, true);
        expandBtn.setPadding(dp(11), dp(6), dp(11), dp(6));
        expandBtn.setBackground(PokeZTheme.glossButton(activity, 0xff0284c7, 0xff0369a1, 0xff7dd3fc, 9));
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
        rightDock.setGravity(Gravity.CENTER_VERTICAL);
        rightDock.setPadding(dp(12), dp(10), dp(12), dp(10));
        rightDock.setBackground(PokeZTheme.glassPanel(activity, panelTop, panelBot, accentColor, 1, 14));

        if (!isWardrobe) {
            TextView qHdr = txt("How many to sell?", 12.5f, 0xfff8fafc, true);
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
                TextView sb = txt(sLabels[i], 12.5f, 0xffffffff, true);
                sb.setGravity(Gravity.CENTER);
                sb.setPadding(dp(4), dp(9), dp(4), dp(9));
                sb.setBackground(PokeZTheme.glossButton(activity, 0xff1e3a5f, 0xff132743, 0xff38bdf8, 9));
                sb.setOnClickListener(v -> PokeZCompanion.nativeUiAction(act));
                LinearLayout.LayoutParams slp = new LinearLayout.LayoutParams(0, -2, 1f);
                if (i > 0) slp.setMarginStart(dp(6));
                stepRow.addView(sb, slp);
            }
            LinearLayout.LayoutParams srLp = new LinearLayout.LayoutParams(-1, -2);
            srLp.bottomMargin = dp(10);
            rightDock.addView(stepRow, srLp);
        } else {
            LinearLayout navRow = new LinearLayout(activity);
            navRow.setOrientation(LinearLayout.HORIZONTAL);
            navRow.setGravity(Gravity.CENTER_VERTICAL);
            String[] wLabels = {"▲ Prev", "▼ Next", "⤢ Zoom"};
            int[] wActs = {66, 67, 70};
            for (int i = 0; i < 3; i++) {
                final int act = wActs[i];
                TextView wb = txt(wLabels[i], 11.5f, 0xffffffff, true);
                wb.setGravity(Gravity.CENTER);
                wb.setPadding(dp(4), dp(8), dp(4), dp(8));
                wb.setBackground(PokeZTheme.glossButton(activity, 0xff4a2545, 0xff2f162c, 0xfff472b6, 9));
                wb.setOnClickListener(v -> PokeZCompanion.nativeUiAction(act));
                LinearLayout.LayoutParams wlp = new LinearLayout.LayoutParams(0, -2, 1f);
                if (i > 0) wlp.setMarginStart(dp(6));
                navRow.addView(wb, wlp);
            }
            LinearLayout.LayoutParams nrLp = new LinearLayout.LayoutParams(-1, -2);
            nrLp.bottomMargin = dp(10);
            rightDock.addView(navRow, nrLp);
        }

        TextView primaryBtn = txt(isWardrobe ? "TRY ON / EQUIP  (A)" : "SELL / CONFIRM  (A)", 13, 0xffffffff, true);
        primaryBtn.setGravity(Gravity.CENTER);
        primaryBtn.setPadding(dp(10), dp(11), dp(10), dp(11));
        primaryBtn.setBackground(PokeZTheme.glossButton(activity, 0xff0284c7, 0xff0369a1, 0xff7dd3fc, 10));
        primaryBtn.setOnClickListener(v -> PokeZCompanion.nativeUiAction(30));
        LinearLayout.LayoutParams pLp = new LinearLayout.LayoutParams(-1, -2);
        pLp.bottomMargin = dp(8);
        rightDock.addView(primaryBtn, pLp);

        TextView cancelBtn = txt(isWardrobe ? "BACK  (B)" : "CANCEL  (B)", 12, 0xffe2e8f0, true);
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
                isWardrobe
                        ? "Tap categories & outfits above · Live 3D fitting preview at top-right"
                        : "Tap pockets & items above · Adjust sell quantity at right",
                11, 0xffcbd5e1, false);
        hintTv.setGravity(Gravity.CENTER);
        hintTv.setPadding(dp(10), dp(6), dp(10), dp(6));
        hintTv.setBackground(PokeZTheme.glassPanel(activity, panelTop, panelBot, accentColor, 1, 10));
        bottomRow.addView(hintTv, new LinearLayout.LayoutParams(-1, -2));
        townMapBottomRoot.addView(bottomRow, new LinearLayout.LayoutParams(-1, -1));

        townMapRingView.setDualWindowFrame(botRect, topRect, bgColor, accentColor, panelTop, topFrameTitle);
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
        card.setBackground(PokeZTheme.glassPanel(activity, 0xf210203a, 0xf808111f, 0xaa38bdf8, 1, 14));
        card.setPadding(dp(14), dp(10), dp(14), dp(10));

        // Header row: Title + Subtitle on left | Counter pill on right
        LinearLayout hdrRow = new LinearLayout(activity);
        hdrRow.setOrientation(LinearLayout.HORIZONTAL);
        hdrRow.setGravity(Gravity.CENTER_VERTICAL);

        LinearLayout titleWrap = new LinearLayout(activity);
        titleWrap.setOrientation(LinearLayout.HORIZONTAL);
        titleWrap.setGravity(Gravity.CENTER_VERTICAL);
        TextView titleTv = txt(promptTitle, 13, 0xffffffff, true);
        TextView subTv = txt("  ·  " + promptSubtitle, 11.5f, 0xff93c5fd, false);
        titleWrap.addView(titleTv);
        titleWrap.addView(subTv);
        hdrRow.addView(titleWrap, new LinearLayout.LayoutParams(0, -2, 1f));

        String seed = initialText == null ? "" : initialText;
        TextView countTv = txt(seed.length() + " / " + maxLen, 11, 0xff7dd3fc, true);
        countTv.setPadding(dp(8), dp(2), dp(8), dp(2));
        countTv.setBackground(PokeZTheme.recessedSlot(activity, 8));
        hdrRow.addView(countTv);
        card.addView(hdrRow);

        // Styled EditText input field
        EditText edit = new EditText(activity);
        edit.setSingleLine(true);
        edit.setText(seed);
        edit.setSelection(edit.getText().length());
        edit.setTextColor(0xffffffff);
        edit.setHintTextColor(0xff64748b);
        edit.setHint(promptSubtitle);
        edit.setTextSize(17f);
        edit.setTypeface(Typeface.DEFAULT_BOLD);
        edit.setBackground(boxBg(0xff0b172a, 0xff38bdf8, 1, 10));
        edit.setPadding(dp(12), dp(8), dp(12), dp(8));
        edit.setFilters(new InputFilter[]{new InputFilter.LengthFilter(maxLen)});
        edit.setImeOptions(EditorInfo.IME_ACTION_DONE | EditorInfo.IME_FLAG_NO_EXTRACT_UI);

        LinearLayout.LayoutParams editLp = new LinearLayout.LayoutParams(-1, -2);
        editLp.topMargin = dp(8);
        editLp.bottomMargin = dp(8);
        card.addView(edit, editLp);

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
            boolean langActive = obj.optBoolean("lang_active", false);
            int langSess = obj.optInt("lang_session_id", 0);
            boolean introActive = obj.optBoolean("intro_active", false);
            int introSess = obj.optInt("intro_session_id", 0);
            int introState = obj.optInt("intro_state", 0);
            int gender = obj.optInt("gender", 0);
            int skin = obj.optInt("skin", 0);
            boolean starterActive = obj.optBoolean("starter_active", false);
            int starterSess = obj.optInt("starter_session_id", 0);
            int starterTrio = obj.optInt("starter_trio", 0);

            if (langActive) {
                String key = "lang:" + langSess;
                if (!key.equals(lastIntroOverlayKey) || introOverlayDialog == null) {
                    lastIntroOverlayKey = key;
                    showLanguageSelectOverlay();
                }
            } else if (introActive && (introState == 13 || introState == 16)) {
                String key = "intro:" + introSess + ":" + introState + ":" + gender + ":" + skin;
                if (!key.equals(lastIntroOverlayKey) || introOverlayDialog == null) {
                    lastIntroOverlayKey = key;
                    showIntroAppearanceOverlay(introState, gender, skin);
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

    private void showLanguageSelectOverlay() {
        LinearLayout card = new LinearLayout(activity);
        card.setOrientation(LinearLayout.VERTICAL);
        card.setBackground(PokeZTheme.glassPanel(activity, 0xf210203a, 0xf808111f, 0xaa38bdf8, 1, 14));
        card.setPadding(dp(14), dp(10), dp(14), dp(10));

        LinearLayout hdr = new LinearLayout(activity);
        hdr.setOrientation(LinearLayout.HORIZONTAL);
        hdr.setGravity(Gravity.CENTER_VERTICAL);
        hdr.addView(txt("SELECT LANGUAGE", 13.5f, 0xffffffff, true), new LinearLayout.LayoutParams(0, -2, 1f));
        hdr.addView(txt("Permanent for this save", 11f, 0xff93c5fd, false));
        card.addView(hdr);

        final int[] ids = {1, 2, 3, 4, 5, 7, 8};
        final String[] names = {"日本語", "English", "Français", "Italiano", "Deutsch", "Español", "한국어"};

        LinearLayout row1 = new LinearLayout(activity);
        row1.setOrientation(LinearLayout.HORIZONTAL);
        LinearLayout.LayoutParams r1lp = new LinearLayout.LayoutParams(-1, -2);
        r1lp.topMargin = dp(8);
        LinearLayout row2 = new LinearLayout(activity);
        row2.setOrientation(LinearLayout.HORIZONTAL);
        LinearLayout.LayoutParams r2lp = new LinearLayout.LayoutParams(-1, -2);
        r2lp.topMargin = dp(6);

        for (int i = 0; i < ids.length; i++) {
            final int langId = ids[i];
            boolean isEn = (langId == 2);
            TextView btn = txt(names[i], 13f, 0xffffffff, true);
            btn.setGravity(Gravity.CENTER);
            btn.setPadding(dp(8), dp(10), dp(8), dp(10));
            btn.setBackground(isEn
                    ? PokeZTheme.battleGlossCmd(activity, 0xff3b82f6, 0xff2563eb, 0xff1e3a8a, 0xff93c5fd, 9)
                    : PokeZTheme.battleGlossCmd(activity, 0xff1e3554, 0xff14253d, 0xff0c1829, 0x8838bdf8, 9));
            btn.setOnClickListener(v -> {
                PokeZCompanion.nativeLangSelectConfirm(langId);
                dismissIntroOverlay();
            });
            LinearLayout.LayoutParams blp = new LinearLayout.LayoutParams(0, -2, 1f);
            if ((i < 4 && i > 0) || (i >= 4 && i > 4)) blp.setMarginStart(dp(6));
            if (i < 4) row1.addView(btn, blp);
            else row2.addView(btn, blp);
        }
        card.addView(row1, r1lp);
        card.addView(row2, r2lp);
        showIntroDialogCard(card, false);
    }

    private void showIntroAppearanceOverlay(int introState, int gender, int skin) {
        LinearLayout card = new LinearLayout(activity);
        card.setOrientation(LinearLayout.VERTICAL);
        card.setBackground(PokeZTheme.glassPanel(activity, 0xf210203a, 0xf808111f, 0xaa38bdf8, 1, 14));
        card.setPadding(dp(14), dp(10), dp(14), dp(10));

        if (introState == 13) {
            LinearLayout hdr = new LinearLayout(activity);
            hdr.setOrientation(LinearLayout.HORIZONTAL);
            hdr.setGravity(Gravity.CENTER_VERTICAL);
            hdr.addView(txt("APPEARANCE · SELECT TRAINER", 13f, 0xffffffff, true), new LinearLayout.LayoutParams(0, -2, 1f));
            hdr.addView(txt("Tap to preview", 11f, 0xff93c5fd, false));
            card.addView(hdr);

            LinearLayout optRow = new LinearLayout(activity);
            optRow.setOrientation(LinearLayout.HORIZONTAL);
            LinearLayout.LayoutParams olp = new LinearLayout.LayoutParams(-1, -2);
            olp.topMargin = dp(8);
            olp.bottomMargin = dp(8);

            for (int g = 0; g < 2; g++) {
                final int fg = g;
                boolean sel = (gender == g);
                TextView pill = txt(g == 0 ? "♂  BOY  (Calem)" : "♀  GIRL  (Serena)", 13.5f, 0xffffffff, true);
                pill.setGravity(Gravity.CENTER);
                pill.setPadding(dp(10), dp(10), dp(10), dp(10));
                int topC = sel ? (g == 0 ? 0xff3b82f6 : 0xffec4899) : 0xff1e3554;
                int botC = sel ? (g == 0 ? 0xff1d4ed8 : 0xffbe185d) : 0xff14253d;
                int rimC = sel ? (g == 0 ? 0xff93c5fd : 0xfff9a8d4) : 0x88475569;
                pill.setBackground(PokeZTheme.battleGlossCmd(activity, topC, botC, 0xff0f172a, rimC, 9));
                pill.setOnClickListener(v -> PokeZCompanion.nativeIntroGender(fg, false));
                LinearLayout.LayoutParams plp = new LinearLayout.LayoutParams(0, -2, 1f);
                if (g > 0) plp.setMarginStart(dp(8));
                optRow.addView(pill, plp);
            }
            card.addView(optRow, olp);

            LinearLayout bar = new LinearLayout(activity);
            bar.setOrientation(LinearLayout.HORIZONTAL);
            bar.addView(new View(activity), new LinearLayout.LayoutParams(0, dp(1), 1f));
            TextView confirmBtn = txt("✓ CONFIRM GENDER (A)", 12f, 0xffffffff, true);
            confirmBtn.setGravity(Gravity.CENTER);
            confirmBtn.setPadding(dp(16), dp(8), dp(16), dp(8));
            confirmBtn.setBackground(PokeZTheme.battleGlossCmd(activity, 0xff22c55e, 0xff15803d, 0xff14532d, 0xff86efac, 8));
            confirmBtn.setOnClickListener(v -> PokeZCompanion.nativeIntroGender(gender, true));
            bar.addView(confirmBtn);
            card.addView(bar);
        } else {
            LinearLayout hdr = new LinearLayout(activity);
            hdr.setOrientation(LinearLayout.HORIZONTAL);
            hdr.setGravity(Gravity.CENTER_VERTICAL);
            hdr.addView(txt("APPEARANCE · HAIR & SKIN TONE", 13f, 0xffffffff, true), new LinearLayout.LayoutParams(0, -2, 1f));
            hdr.addView(txt("Tap to preview in mirror", 11f, 0xff93c5fd, false));
            card.addView(hdr);

            LinearLayout optRow = new LinearLayout(activity);
            optRow.setOrientation(LinearLayout.HORIZONTAL);
            LinearLayout.LayoutParams olp = new LinearLayout.LayoutParams(-1, -2);
            olp.topMargin = dp(8);
            olp.bottomMargin = dp(8);
            final String[] toneNames = {"FAIR", "MEDIUM", "TAN"};
            final int[] swatchColors = {0xfffde6cc, 0xffe2ae83, 0xff9b6643};

            for (int s = 0; s < 3; s++) {
                final int fs = s;
                boolean sel = (skin == s);
                LinearLayout pill = new LinearLayout(activity);
                pill.setOrientation(LinearLayout.HORIZONTAL);
                pill.setGravity(Gravity.CENTER);
                pill.setPadding(dp(8), dp(9), dp(8), dp(9));
                pill.setBackground(sel
                        ? PokeZTheme.battleGlossCmd(activity, 0xff3b82f6, 0xff1d4ed8, 0xff1e3a8a, 0xff93c5fd, 9)
                        : PokeZTheme.battleGlossCmd(activity, 0xff1e3554, 0xff14253d, 0xff0c1829, 0x88475569, 9));
                View swatch = new View(activity);
                GradientDrawable sd = new GradientDrawable();
                sd.setShape(GradientDrawable.OVAL);
                sd.setColor(swatchColors[s]);
                sd.setStroke(dp(1), 0xffffffff);
                swatch.setBackground(sd);
                LinearLayout.LayoutParams swlp = new LinearLayout.LayoutParams(dp(14), dp(14));
                swlp.setMarginEnd(dp(6));
                pill.addView(swatch, swlp);
                pill.addView(txt(toneNames[s], 12.5f, 0xffffffff, true));
                pill.setOnClickListener(v -> PokeZCompanion.nativeIntroSkin(fs, false));
                LinearLayout.LayoutParams plp = new LinearLayout.LayoutParams(0, -2, 1f);
                if (s > 0) plp.setMarginStart(dp(6));
                optRow.addView(pill, plp);
            }
            card.addView(optRow, olp);

            LinearLayout bar = new LinearLayout(activity);
            bar.setOrientation(LinearLayout.HORIZONTAL);
            bar.setGravity(Gravity.CENTER_VERTICAL);
            TextView backBtn = txt("◀ BACK (B)", 11.5f, 0xffffffff, true);
            backBtn.setPadding(dp(14), dp(8), dp(14), dp(8));
            backBtn.setBackground(PokeZTheme.battleGlossCmd(activity, 0xff3b82f6, 0xff1d4ed8, 0xff1e3a8a, 0xff93c5fd, 8));
            backBtn.setOnClickListener(v -> PokeZCompanion.nativeIntroBack());
            bar.addView(backBtn);

            bar.addView(new View(activity), new LinearLayout.LayoutParams(0, dp(1), 1f));

            TextView confirmBtn = txt("✓ CONFIRM LOOK (A)", 12f, 0xffffffff, true);
            confirmBtn.setPadding(dp(16), dp(8), dp(16), dp(8));
            confirmBtn.setBackground(PokeZTheme.battleGlossCmd(activity, 0xff22c55e, 0xff15803d, 0xff14532d, 0xff86efac, 8));
            confirmBtn.setOnClickListener(v -> PokeZCompanion.nativeIntroSkin(skin, true));
            bar.addView(confirmBtn);
            card.addView(bar);
        }
        showIntroDialogCard(card, false);
    }

    private void showStarterSelectOverlay(int session, int trio, int selectedIdx) {
        final int[] speciesIds = (trio == 0) ? new int[]{650, 653, 656} : new int[]{1, 4, 7};
        final String[] names = (trio == 0)
                ? new String[]{"Chespin", "Fennekin", "Froakie"}
                : new String[]{"Bulbasaur", "Charmander", "Squirtle"};
        final String[] types = (trio == 0)
                ? new String[]{"GRASS", "FIRE", "WATER"}
                : new String[]{"GRASS / PSN", "FIRE", "WATER"};
        final int[] topColors = {0xff22c55e, 0xffef4444, 0xff3b82f6};
        final int[] botColors = {0xff15803d, 0xffb91c1c, 0xff1d4ed8};
        final int[] rimColors = {0xff86efac, 0xfffca5a5, 0xff93c5fd};

        LinearLayout card = new LinearLayout(activity);
        card.setOrientation(LinearLayout.VERTICAL);
        card.setBackground(PokeZTheme.glassPanel(activity, 0xf210203a, 0xf808111f, 0xaa38bdf8, 1, 14));
        card.setPadding(dp(14), dp(10), dp(14), dp(10));

        LinearLayout hdr = new LinearLayout(activity);
        hdr.setOrientation(LinearLayout.HORIZONTAL);
        hdr.setGravity(Gravity.CENTER_VERTICAL);
        hdr.addView(txt(trio == 0 ? "CHOOSE YOUR KALOS PARTNER" : "CHOOSE YOUR KANTO PARTNER",
                13f, 0xffffffff, true), new LinearLayout.LayoutParams(0, -2, 1f));
        hdr.addView(txt("Tap Pokémon, then Confirm", 11f, 0xff93c5fd, false));
        card.addView(hdr);

        LinearLayout trioRow = new LinearLayout(activity);
        trioRow.setOrientation(LinearLayout.HORIZONTAL);
        LinearLayout.LayoutParams trlp = new LinearLayout.LayoutParams(-1, -2);
        trlp.topMargin = dp(8);
        trlp.bottomMargin = dp(8);

        for (int i = 0; i < 3; i++) {
            final int fi = i;
            boolean sel = (selectedIdx == i);
            LinearLayout slot = new LinearLayout(activity);
            slot.setOrientation(LinearLayout.VERTICAL);
            slot.setGravity(Gravity.CENTER);
            slot.setPadding(dp(8), dp(8), dp(8), dp(8));
            slot.setBackground(sel
                    ? PokeZTheme.battleGlossCmd(activity, topColors[i], botColors[i], 0xff0f172a, rimColors[i], 10)
                    : PokeZTheme.battleGlossCmd(activity, 0xff1b314f, 0xff112136, 0xff0b1626, 0x6664748b, 10));

            ImageView sprite = PokeZSprites.pokemonIconView(activity, speciesIds[i], 42, topColors[i]);
            slot.addView(sprite, new LinearLayout.LayoutParams(dp(42), dp(42)));
            slot.addView(txt(names[i], 13f, 0xffffffff, true));
            slot.addView(txt(types[i], 9.5f, sel ? 0xfffef08a : rimColors[i], true));

            slot.setOnClickListener(v -> {
                introSelectedStarterIdx = fi;
                lastIntroOverlayKey = "starter:" + session + ":" + trio + ":" + fi;
                showStarterSelectOverlay(session, trio, fi);
            });
            LinearLayout.LayoutParams slp = new LinearLayout.LayoutParams(0, -2, 1f);
            if (i > 0) slp.setMarginStart(dp(8));
            trioRow.addView(slot, slp);
        }
        card.addView(trioRow, trlp);

        LinearLayout bar = new LinearLayout(activity);
        bar.setOrientation(LinearLayout.HORIZONTAL);
        bar.addView(new View(activity), new LinearLayout.LayoutParams(0, dp(1), 1f));
        String chosenName = names[Math.max(0, Math.min(2, selectedIdx))];
        TextView chooseBtn = txt("✓ CHOOSE " + chosenName.toUpperCase(Locale.ROOT) + " (A)", 12f, 0xffffffff, true);
        chooseBtn.setGravity(Gravity.CENTER);
        chooseBtn.setPadding(dp(18), dp(8), dp(18), dp(8));
        chooseBtn.setBackground(PokeZTheme.battleGlossCmd(activity, 0xff22c55e, 0xff15803d, 0xff14532d, 0xff86efac, 8));
        chooseBtn.setOnClickListener(v -> {
            int idx = Math.max(0, Math.min(2, introSelectedStarterIdx));
            PokeZCompanion.nativeStarterSelectConfirm(idx);
            dismissIntroOverlay();
        });
        bar.addView(chooseBtn);
        card.addView(bar);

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
                if (mvArr == null || mvArr.length() < 4 || newMv <= 0) {
                    dismissFacilityOverlay();
                    return;
                }
                int[] curMoves = new int[4];
                for (int i = 0; i < 4; i++) curMoves[i] = mvArr.optInt(i, 0);
                int sel = Math.max(0, Math.min(3, facilitySelectedIdx));
                String key = "oboe:" + sessionId + ":" + newMv + ":" + sel;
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
    }

    private void showFacilityDialogCard(View card) {
        Dialog prev = facilityOverlayDialog;
        facilityOverlayDialog = null;
        if (prev != null) {
            try {
                if (prev.isShowing()) prev.dismiss();
            } catch (Exception ignored) {
            }
        }
        facilityOverlayDialog = buildBottomGlassDialog(card, true);
    }

    private LinearLayout buildFacilityMoveRow(int mvId, boolean selected, String tag, Runnable onClick) {
        JSONObject mvMeta = (dexReady && mvId > 0) ? moveById.get(mvId) : null;
        String mvName = mvMeta != null ? mvMeta.optString("name", "Move #" + mvId) : ("Move #" + mvId);
        int mvType = mvMeta != null ? mvMeta.optInt("t", 0) : 0;
        int mvCat = mvMeta != null ? mvMeta.optInt("cat", 1) : 1;
        int power = mvMeta != null ? mvMeta.optInt("pow", 0) : 0;
        int acc = mvMeta != null ? mvMeta.optInt("acc", 0) : 0;
        int typeColor = (mvType >= 0 && mvType < TYPE_COLORS.length) ? TYPE_COLORS[mvType] : 0xff64748b;

        LinearLayout chip = new LinearLayout(activity);
        chip.setOrientation(LinearLayout.HORIZONTAL);
        chip.setGravity(Gravity.CENTER_VERTICAL);
        chip.setBackground(selected
                ? PokeZTheme.battleMoveCard(activity, typeColor)
                : PokeZTheme.glassPanel(activity, 0xd4132238, 0xd40b1526, typeColor, 1, 9));
        chip.setPadding(dp(8), dp(6), dp(8), dp(6));
        if (onClick != null) chip.setOnClickListener(v -> onClick.run());

        View emblem = PokeZTheme.typeEmblemView(activity, mvType, 18);
        LinearLayout.LayoutParams elp = (LinearLayout.LayoutParams) emblem.getLayoutParams();
        elp.setMarginEnd(dp(6));
        chip.addView(emblem, elp);

        LinearLayout col = new LinearLayout(activity);
        col.setOrientation(LinearLayout.VERTICAL);
        TextView nm = txt(mvName, 11.5f, 0xffffffff, true);
        nm.setSingleLine(true);
        nm.setEllipsize(TextUtils.TruncateAt.END);
        col.addView(nm);

        String catTag = mvCat == 0 ? "STA" : (mvCat == 2 ? "SPC" : "PHY");
        String statTxt = (mvType >= 0 && mvType < TYPE_SHORT.length ? TYPE_SHORT[mvType] + " · " : "")
                + catTag
                + (power > 0 ? " · PWR " + power : "")
                + (acc > 0 ? " · ACC " + acc : "");
        TextView sub = txt(statTxt, 9.5f, 0xffcbd5e1, false);
        sub.setSingleLine(true);
        col.addView(sub);
        chip.addView(col, new LinearLayout.LayoutParams(0, -2, 1f));

        if (tag != null && !tag.isEmpty()) {
            chip.addView(badge(tag, selected ? 0xffdc2626 : 0xff1d4ed8));
        }
        return chip;
    }

    private void showWazaOboeOverlay(int sessionId, int[] curMoves, int newMoveId, boolean allowHm, int selSlot) {
        LinearLayout card = new LinearLayout(activity);
        card.setOrientation(LinearLayout.VERTICAL);
        card.setBackground(PokeZTheme.glassPanel(activity, 0xf210203a, 0xf808111f, 0xaa38bdf8, 1, 14));
        card.setPadding(dp(14), dp(10), dp(14), dp(10));

        LinearLayout hdr = new LinearLayout(activity);
        hdr.setOrientation(LinearLayout.HORIZONTAL);
        hdr.setGravity(Gravity.CENTER_VERTICAL);
        hdr.addView(txt("5-MOVE REPLACEMENT", 13f, 0xffffffff, true), new LinearLayout.LayoutParams(0, -2, 1f));
        hdr.addView(txt(allowHm ? "Choose a move to forget" : "HMs protected", 11f, 0xff93c5fd, false));
        card.addView(hdr);

        LinearLayout newCard = buildFacilityMoveRow(newMoveId, true, "NEW MOVE", null);
        LinearLayout.LayoutParams nlp = new LinearLayout.LayoutParams(-1, -2);
        nlp.topMargin = dp(6);
        nlp.bottomMargin = dp(6);
        card.addView(newCard, nlp);

        LinearLayout grid = new LinearLayout(activity);
        grid.setOrientation(LinearLayout.VERTICAL);
        for (int row = 0; row < 2; row++) {
            LinearLayout r = new LinearLayout(activity);
            r.setOrientation(LinearLayout.HORIZONTAL);
            for (int c = 0; c < 2; c++) {
                final int slot = row * 2 + c;
                int mvId = curMoves[slot];
                boolean isSel = (slot == selSlot);
                LinearLayout mvView = buildFacilityMoveRow(mvId, isSel, isSel ? "FORGET" : null, () -> {
                    facilitySelectedIdx = slot;
                    lastFacilityOverlayKey = "oboe:" + sessionId + ":" + newMoveId + ":" + slot;
                    showWazaOboeOverlay(sessionId, curMoves, newMoveId, allowHm, slot);
                });
                LinearLayout.LayoutParams clp = new LinearLayout.LayoutParams(0, -2, 1f);
                if (c > 0) clp.setMarginStart(dp(6));
                r.addView(mvView, clp);
            }
            LinearLayout.LayoutParams rlp = new LinearLayout.LayoutParams(-1, -2);
            if (row > 0) rlp.topMargin = dp(5);
            grid.addView(r, rlp);
        }
        card.addView(grid);

        int selMvId = curMoves[selSlot];
        JSONObject selMeta = (dexReady && selMvId > 0) ? moveById.get(selMvId) : null;
        String selName = selMeta != null ? selMeta.optString("name", "Slot " + (selSlot + 1)) : ("Slot " + (selSlot + 1));

        LinearLayout bar = new LinearLayout(activity);
        bar.setOrientation(LinearLayout.HORIZONTAL);
        LinearLayout.LayoutParams blp = new LinearLayout.LayoutParams(-1, -2);
        blp.topMargin = dp(8);

        TextView cancelBtn = txt("KEEP OLD MOVES (B)", 11.5f, 0xffffffff, true);
        cancelBtn.setPadding(dp(12), dp(8), dp(12), dp(8));
        cancelBtn.setBackground(PokeZTheme.battleGlossCmd(activity, 0xff3b82f6, 0xff1d4ed8, 0xff1e3a8a, 0xff93c5fd, 8));
        cancelBtn.setOnClickListener(v -> {
            PokeZCompanion.nativeWazaOboeCancel();
            dismissFacilityOverlay();
        });
        bar.addView(cancelBtn);

        bar.addView(new View(activity), new LinearLayout.LayoutParams(0, dp(1), 1f));

        TextView forgetBtn = txt("✕ FORGET " + selName.toUpperCase(Locale.ROOT) + " (A)", 11.5f, 0xffffffff, true);
        forgetBtn.setPadding(dp(14), dp(8), dp(14), dp(8));
        forgetBtn.setBackground(PokeZTheme.battleGlossCmd(activity, 0xffef4444, 0xffb91c1c, 0xff7f1d1d, 0xfffca5a5, 8));
        forgetBtn.setOnClickListener(v -> {
            PokeZCompanion.nativeWazaOboeForget(selSlot);
            dismissFacilityOverlay();
        });
        bar.addView(forgetBtn);
        card.addView(bar, blp);

        showFacilityDialogCard(card);
    }

    private void showWazaOmoidashiOverlay(int sessionId, int[] moves, int selIdx) {
        LinearLayout card = new LinearLayout(activity);
        card.setOrientation(LinearLayout.VERTICAL);
        card.setBackground(PokeZTheme.glassPanel(activity, 0xf210203a, 0xf808111f, 0xaa38bdf8, 1, 14));
        card.setPadding(dp(14), dp(10), dp(14), dp(10));

        LinearLayout hdr = new LinearLayout(activity);
        hdr.setOrientation(LinearLayout.HORIZONTAL);
        hdr.setGravity(Gravity.CENTER_VERTICAL);
        hdr.addView(txt("MOVE RELEARNER · DENDEMILLE", 13f, 0xffffffff, true), new LinearLayout.LayoutParams(0, -2, 1f));
        hdr.addView(txt(moves.length + " available", 11f, 0xff93c5fd, false));
        card.addView(hdr);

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
            if (i > 0) rlp.topMargin = dp(4);
            list.addView(row, rlp);
        }
        scroller.addView(list);
        LinearLayout.LayoutParams slp = new LinearLayout.LayoutParams(-1, dp(164));
        slp.topMargin = dp(6);
        slp.bottomMargin = dp(8);
        card.addView(scroller, slp);

        int selMv = moves[selIdx];
        JSONObject selMeta = (dexReady && selMv > 0) ? moveById.get(selMv) : null;
        String selName = selMeta != null ? selMeta.optString("name", "Move #" + selMv) : ("Move #" + selMv);

        LinearLayout bar = new LinearLayout(activity);
        bar.setOrientation(LinearLayout.HORIZONTAL);

        TextView cancelBtn = txt("CANCEL (B)", 11.5f, 0xffffffff, true);
        cancelBtn.setPadding(dp(12), dp(8), dp(12), dp(8));
        cancelBtn.setBackground(PokeZTheme.battleGlossCmd(activity, 0xff3b82f6, 0xff1d4ed8, 0xff1e3a8a, 0xff93c5fd, 8));
        cancelBtn.setOnClickListener(v -> {
            PokeZCompanion.nativeWazaOmoidashiCancel();
            dismissFacilityOverlay();
        });
        bar.addView(cancelBtn);

        bar.addView(new View(activity), new LinearLayout.LayoutParams(0, dp(1), 1f));

        TextView teachBtn = txt("✓ TEACH " + selName.toUpperCase(Locale.ROOT) + " (A)", 11.5f, 0xffffffff, true);
        teachBtn.setPadding(dp(14), dp(8), dp(14), dp(8));
        teachBtn.setBackground(PokeZTheme.battleGlossCmd(activity, 0xff22c55e, 0xff15803d, 0xff14532d, 0xff86efac, 8));
        teachBtn.setOnClickListener(v -> {
            PokeZCompanion.nativeWazaOmoidashiSelect(selMv);
            dismissFacilityOverlay();
        });
        bar.addView(teachBtn);
        card.addView(bar);

        showFacilityDialogCard(card);
    }

    private void showBattlePartySelectOverlay() {
        LinearLayout card = new LinearLayout(activity);
        card.setOrientation(LinearLayout.VERTICAL);
        card.setBackground(PokeZTheme.glassPanel(activity, 0xf210203a, 0xf808111f, 0xaa38bdf8, 1, 14));
        card.setPadding(dp(14), dp(10), dp(14), dp(10));

        LinearLayout hdr = new LinearLayout(activity);
        hdr.setOrientation(LinearLayout.HORIZONTAL);
        hdr.setGravity(Gravity.CENTER_VERTICAL);
        hdr.addView(txt("BATTLE FACILITY · TEAM SOURCE", 13f, 0xffffffff, true), new LinearLayout.LayoutParams(0, -2, 1f));
        hdr.addView(txt("Maison / Institute", 11f, 0xff93c5fd, false));
        card.addView(hdr);

        LinearLayout row = new LinearLayout(activity);
        row.setOrientation(LinearLayout.HORIZONTAL);
        LinearLayout.LayoutParams rlp = new LinearLayout.LayoutParams(-1, -2);
        rlp.topMargin = dp(8);

        final String[] labels = {"CURRENT PARTY", "BATTLE BOX", "VIEW RULES", "CANCEL (B)"};
        final int[] tops = {0xff22c55e, 0xff3b82f6, 0xff1e3554, 0xffdc2626};
        final int[] bots = {0xff15803d, 0xff1d4ed8, 0xff14253d, 0xff991b1b};
        final int[] rims = {0xff86efac, 0xff93c5fd, 0x8838bdf8, 0xfffca5a5};

        for (int i = 0; i < labels.length; i++) {
            final int choice = i;
            TextView pill = txt(labels[i], 11.5f, 0xffffffff, true);
            pill.setGravity(Gravity.CENTER);
            pill.setPadding(dp(6), dp(10), dp(6), dp(10));
            pill.setBackground(PokeZTheme.battleGlossCmd(activity, tops[i], bots[i], 0xff0f172a, rims[i], 9));
            pill.setOnClickListener(v -> {
                PokeZCompanion.nativeBattlePartySelect(choice);
                dismissFacilityOverlay();
            });
            LinearLayout.LayoutParams plp = new LinearLayout.LayoutParams(0, -2, 1f);
            if (i > 0) plp.setMarginStart(dp(6));
            row.addView(pill, plp);
        }
        card.addView(row, rlp);
        showFacilityDialogCard(card);
    }
}
