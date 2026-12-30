package io.github.zakuro.android;

import android.app.Activity;
import android.app.AlertDialog;
import android.content.Intent;
import android.content.res.ColorStateList;
import android.graphics.Canvas;
import android.graphics.Paint;
import android.graphics.RectF;
import android.graphics.Typeface;
import android.graphics.drawable.Drawable;
import android.graphics.drawable.GradientDrawable;
import android.text.Editable;
import android.text.TextUtils;
import android.text.TextWatcher;
import android.util.SparseArray;
import android.view.Gravity;
import android.view.KeyEvent;
import android.view.View;
import android.widget.Button;
import android.widget.EditText;
import android.widget.FrameLayout;
import android.widget.ImageView;
import android.widget.LinearLayout;
import android.widget.ScrollView;
import android.widget.SeekBar;
import android.widget.Switch;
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
import java.util.function.IntConsumer;
import org.json.JSONArray;
import org.json.JSONObject;

/**
 * Gen 1 Kanto Pokédex Chassis + Modernized Gen 6 Dark-Glass Kalos Companion:
 * - Tab 0 (Map): Live overhead Cartography Map + POI Waypoint tracking
 * - Tab 1 (Radar): Expanded 2-column Route Radar with Caught progress & method filters
 * - Tab 2 (Pokédex): Full 721 National Pokédex (3-column browser + 40/60 Deep-Dive Summary)
 * - Tab 3 (Gameplay / QoL): 2-column Fold-adaptive Gameplay & Quality-of-Life Toggles
 */
final class PokeZCompanion {
    static final int TAB_MAP = 0;
    static final int TAB_RADAR = 1;
    static final int TAB_POKEDEX = 2;
    static final int TAB_GAMEPLAY = 3;

    static {
        System.loadLibrary("zakuro_android");
    }

    static native int nativeLiveZoneId();
    static native String nativeLiveHudJson();
    static native boolean nativeLivePlayerPose(float[] out5);
    static native int nativeLiveNpcPoses(int expectedZoneId, float[] out);
    static native int nativeLiveWildPoses(int expectedZoneId, float[] out);
    static native boolean nativeLiveEventFlags(byte[] out);
    static native float nativeMoveEffectiveness(int moveType, int defType1, int defType2, int defAbility, boolean inverse);
    static native float nativeMoveEffectivenessEx(int moveType, int moveId, int atkAbility, int defType1, int defType2, int defType3, int defAbility, boolean inverse);
    static native String nativeTypeMatchupJson(int type1, int type2, int abilityId, boolean inverse);
    static native String nativeInspectSaveJson(String mainPath);
    static native String nativeSortBoxes(String mainPath, int mode);
    static native String nativeSortBag(String mainPath, int mode);
    static native void nativeApplyRepel(int itemId);
    static native void nativeDismissRepelPrompt();
    static native String nativeZoneMapJson();
    static native void nativeRequestZoneMap(int zoneId);
    static native int[] nativeZoneMapImageArgb(int zoneId, int originX, int originY);
    static native int[] nativeNpcHeadIconArgb(int modelId);
    static native String nativeLivePcBoxJson();
    static native void nativeRequestPcBox(int boxIndex);
    static native void nativePcSwapParty(int partySlot, int boxIndex, int boxSlot);
    static native void nativePcMoveSlot(int srcBox, int srcSlot, int dstBox, int dstSlot);
    static native void nativePcReleaseBoxSlot(int boxIndex, int boxSlot);
    static native void nativePcReleasePartySlot(int partySlot, int activeBox);
    static native void nativePcSort(int scopeBox, int activeBox, int mode);
    static native void nativeUseFieldMove(int moveId);
    static native void nativeRestoreFieldMove();
    static native void nativeQuickThrowBall(int itemId);
    static native void nativeRequestBattleItem(int itemId, int targetSlot, int moveSlot);
    static native void nativeRequestBattleMoveTarget(int slot, boolean wantMega, int targetPos);
    static native int nativeUiStateBits();
    static native void nativeSetRawBottomScreen(boolean show);
    static native String nativeStrInputStateJson();
    static native void nativeStrInputConfirm(String text);
    static native void nativeStrInputCancel();
    static native String nativeIntroStateJson();
    static native void nativeLangSelectConfirm(int langId);
    static native void nativeIntroGender(int gender, boolean confirm);
    static native void nativeIntroSkin(int skin, boolean confirm);
    static native void nativeIntroBack();
    static native void nativeStarterSelectConfirm(int idx);
    static native String nativeFacilityStateJson();
    static native void nativeWazaOboeForget(int slot);
    static native void nativeWazaOboeCancel();
    static native void nativeWazaOmoidashiSelect(int moveId);
    static native void nativeWazaOmoidashiCancel();
    static native void nativeBattlePartySelect(int choice);
    static native void nativeUiAction(int actionCode);
    static native int[] nativeTownMapState();
    static native void nativeBottomTouchTap(int x, int y);
    static native int[] nativePokemonSpriteArgb(int speciesId);
    static native int[] nativePokemonModelArgb(int speciesId, int form, boolean female, boolean shiny, int sizePx, int yawDeg, int animTick);
    static native int[] nativeTrainerPortraitArgb(String fashionJson, int widthPx, int heightPx, int yawDeg);
    static native byte[] nativePokemonCryWav(int speciesId, int form);
    static native int[] nativeItemSpriteArgb(int itemId);
    static native String nativeLiveBagJson();
    static native void nativeRequestLiveBag();
    static native void nativeSwapPartySlots(int slotA, int slotB);
    static native void nativeQuickHealParty(int partySlot);
    static native void nativeUseBagItem(int pouchIdx, int itemId, int partySlot);
    static native void nativeSetPartyHeldItem(int partySlot, int itemId);
    static native void nativePinBagItem(int pouchIdx, int itemId);
    static native void nativeSetKeyItemRegistered(int itemId, boolean register);
    static native void nativeUseKeyItem(int itemId);
    static native void nativeSortBagPouch(int pouchIdx);
    static native void nativeTeachTmHm(int partySlot, int itemId, int replaceSlot);
    static native void nativeSetLiveGameConfig(int rawBits);
    static native void nativeSetLiveAudioMute(boolean muted);
    static native void nativeGrantMegaStonesLive(int mode);
    static native String nativeGrantMegaStonesSave(String savePath, boolean includeAll);
    static native String nativeUnlockFriendSafariSave(String savePath);
    static native void nativeSyncPcToPokedexLive();
    static native String nativeSyncPcToPokedexSave(String savePath);
    static native String nativeHookTrackerJson(String filesDir);
    static native String nativeHookTrackerMarkdown(String filesDir);
    static native String nativeResetHookTracker(String filesDir);

    private static final int KALOS_BLUE = 0xff2563eb;
    private static final int KALOS_CYAN = 0xff38bdf8;
    private static final int KALOS_GOLD = 0xffeab308;
    private static final int CAUGHT_GREEN = 0xff22c55e;

    private static final String[] TYPE_SHORT = {
        "NORMAL", "FIGHTING", "FLYING", "POISON", "GROUND", "ROCK", "BUG", "GHOST", "STEEL",
        "FIRE", "WATER", "GRASS", "ELECTRIC", "PSYCHIC", "ICE", "DRAGON", "DARK", "FAIRY"
    };

    private static final int[] TYPE_COLORS = {
        0xffa8a77a, 0xffc22e28, 0xffa98ff3, 0xffa33ea1, 0xffe2bf65, 0xffb6a136,
        0xffa6b91a, 0xff735797, 0xffb7b7ce, 0xffee8130, 0xff6390f0, 0xff7ac74c,
        0xfff7d02c, 0xfff95587, 0xff96d9d6, 0xff6f35fc, 0xff705746, 0xffd685ad
    };

    private static final class RadarCardData {
        final int speciesId;
        final String method;
        int minLv;
        int maxLv;
        int chancePct;

        RadarCardData(int speciesId, String method, int minLv, int maxLv, int chancePct) {
            this.speciesId = speciesId;
            this.method = method;
            this.minLv = minLv;
            this.maxLv = maxLv;
            this.chancePct = chancePct;
        }
    }

    private final Activity activity;
    private final Palette p;
    private final String titleId;
    private final boolean gameRunning;
    private final Runnable onConfigChanged;

    private JSONObject dexRoot;
    private boolean dexLoading;
    private String dexError;
    private final SparseArray<JSONObject> speciesById = new SparseArray<>();
    private final SparseArray<JSONObject> zoneById = new SparseArray<>();
    private final SparseArray<List<PokeZDexPanel.PreEvoEdge>> preEvosById = new SparseArray<>();
    private final List<String> abilityNames = new ArrayList<>();
    private final List<String> itemNames = new ArrayList<>();
    private final List<String> allZoneNames = new ArrayList<>();
    private final List<JSONObject> allSpecies = new ArrayList<>();
    private final List<JSONObject> allZones = new ArrayList<>();

    private JSONObject saveSummary;
    private final Set<Integer> caughtSet = new HashSet<>();
    private final Set<Integer> seenSet = new HashSet<>();

    private int activeTab;
    private int radarBrowseZoneId = -1;
    private int radarMethodFilter = 0; // 0=All, 1=Grass, 2=Flowers, 3=Surf/Rod, 4=Other/Cave

    private JSONObject liveHudObj;
    private JSONObject zoneMapObj;
    private boolean mapFilterExits = true, mapFilterTrainers = true, mapFilterItems = true, mapFilterNpcs = true;
    private float mapWpX = -1f, mapWpY = -1f;
    private String mapWpLabel = "";

    private final android.os.Handler uiHandler = new android.os.Handler(android.os.Looper.getMainLooper());
    private final PokeZDexPanel dexPanel;
    private PokeZMapView activeCompanionMapView;
    private final float[] companionPoseBuf = new float[5];
    private final float[] companionNpcBuf = new float[128 * 6];
    private final float[] companionWildBuf = new float[16 * 5];
    private final byte[] companionEventFlagsBuf = new byte[416];
    private boolean mapLiveTickerRunning = false;
    private final Runnable mapLiveTicker = new Runnable() {
        @Override public void run() {
            PokeZMapView mv = activeCompanionMapView;
            if (mv == null || activeTab != TAB_MAP || !gameRunning || activity.isFinishing()) {
                mapLiveTickerRunning = false;
                return;
            }
            if (nativeLivePlayerPose(companionPoseBuf)) {
                int zId = Math.round(companionPoseBuf[3]);
                if (zId >= 0) {
                    mv.updatePlayer(companionPoseBuf[0], companionPoseBuf[1],
                            Math.round(companionPoseBuf[2]), true);
                    int npcCnt = nativeLiveNpcPoses(zId, companionNpcBuf);
                    if (npcCnt > 0) {
                        mv.updateLiveNpcs(companionNpcBuf, npcCnt);
                    }
                    int wildCnt = nativeLiveWildPoses(zId, companionWildBuf);
                    mv.updateLiveWilds(companionWildBuf, wildCnt);
                    if (nativeLiveEventFlags(companionEventFlagsBuf)) {
                        mv.updateEventFlags(companionEventFlagsBuf);
                    }
                }
            }
            uiHandler.postDelayed(this, 160);
        }
    };

    private void stopCompanionMapTicker() {
        activeCompanionMapView = null;
        mapLiveTickerRunning = false;
        uiHandler.removeCallbacks(mapLiveTicker);
    }

    private final Button[] tabButtons = new Button[4];
    private LinearLayout lcdViewport;
    private LinearLayout bodyHost;
    private ScrollView bodyScroll;
    private TextView headerSub;

    private PokeZCompanion(Activity activity, Palette p, String titleId, boolean gameRunning, int initialTab, Runnable onConfigChanged) {
        this.activity = activity;
        this.p = p;
        this.titleId = titleId == null ? "" : titleId.toUpperCase(Locale.ROOT);
        this.gameRunning = gameRunning;
        this.onConfigChanged = onConfigChanged;
        this.activeTab = Math.max(0, Math.min(3, initialTab));
        this.dexPanel = new PokeZDexPanel(activity, false, this::renderTab);
    }

    private static volatile Runnable sStandaloneRefresh;
    private static volatile java.lang.ref.WeakReference<PokeZCompanion> sActiveCompanion;

    static void refreshStandaloneQol() {
        refreshSaveFolderUi();
    }

    static void refreshSaveFolderUi() {
        Runnable r = sStandaloneRefresh;
        if (r != null) r.run();
        PokeZCompanion active = sActiveCompanion != null ? sActiveCompanion.get() : null;
        if (active != null && !active.activity.isFinishing()) {
            active.activity.runOnUiThread(() -> {
                if (active.activeTab == TAB_GAMEPLAY && active.bodyHost != null) {
                    active.renderTab();
                }
            });
        }
    }

    static void show(Activity activity, Palette p, String titleId, boolean gameRunning, Runnable onDismiss) {
        show(activity, p, titleId, gameRunning, gameRunning ? TAB_MAP : TAB_POKEDEX, null, onDismiss);
    }

    static void show(Activity activity, Palette p, String titleId, boolean gameRunning, int initialTab, Runnable onDismiss) {
        show(activity, p, titleId, gameRunning, initialTab, null, onDismiss);
    }

    static void show(Activity activity, Palette p, String titleId, boolean gameRunning, int initialTab, Runnable onConfigChanged, Runnable onDismiss) {
        new PokeZCompanion(activity, p, titleId, gameRunning, initialTab, onConfigChanged).open(onDismiss);
    }

    static void showStandaloneGameplayOptions(
            Activity activity,
            Palette p,
            String titleId,
            boolean gameRunning,
            Runnable onPickSaveFolder,
            Runnable onResetSaveFolder,
            Runnable onConfigChanged,
            Runnable onDismiss) {
        new PokeZCompanion(activity, p, titleId, gameRunning, TAB_GAMEPLAY, onConfigChanged)
                .openStandaloneGameplayOptions(onPickSaveFolder, onResetSaveFolder, onDismiss);
    }

    private int dp(float v) {
        return p.dp(v);
    }

    private boolean isWideFold() {
        return activity.getResources().getDisplayMetrics().widthPixels >= dp(600);
    }

    private void open(Runnable onDismiss) {
        // Outer Gen 1 Kanto Crimson Metallic Pokédex Shell
        LinearLayout root = new LinearLayout(activity);
        root.setOrientation(LinearLayout.VERTICAL);
        root.setBackground(PokeZTheme.kantoPokedexChassisDrawable(activity));
        root.setPadding(dp(12), dp(8), dp(12), dp(16));

        // Top Hardware Bar: Cyan Lens + LEDs | Title & Status | Close Button
        boolean hasBezel = PokeZTheme.hasKantoBezelAsset(activity);
        LinearLayout header = new LinearLayout(activity);
        header.setOrientation(LinearLayout.HORIZONTAL);
        header.setGravity(Gravity.CENTER_VERTICAL);
        if (hasBezel) {
            header.setBackground(PokeZTheme.kantoPokedexHeaderDrawable(activity));
            header.setMinimumHeight(dp(56));
            header.setPadding(dp(8), dp(4), dp(10), dp(4));
            View spacer = new View(activity);
            LinearLayout.LayoutParams slp = new LinearLayout.LayoutParams(dp(124), dp(46));
            slp.setMarginEnd(dp(10));
            header.addView(spacer, slp);
        } else {
            header.setPadding(dp(4), dp(2), dp(4), dp(8));
            View sensorCluster = PokeZTheme.kantoPokedexSensorCluster(activity);
            LinearLayout.LayoutParams slp = new LinearLayout.LayoutParams(-2, -2);
            slp.setMarginEnd(dp(10));
            header.addView(sensorCluster, slp);
        }

        LinearLayout hdrTextCol = new LinearLayout(activity);
        hdrTextCol.setOrientation(LinearLayout.VERTICAL);

        TextView titleTv = new TextView(activity);
        titleTv.setText("Kalos Companion · Pokémon X / Y");
        titleTv.setTextColor(0xffffffff);
        titleTv.setTextSize(17.5f);
        titleTv.setTypeface(Typeface.DEFAULT_BOLD);
        titleTv.setShadowLayer(2f, 0f, dp(1), 0x77000000);
        titleTv.setSingleLine(true);
        titleTv.setEllipsize(TextUtils.TruncateAt.END);
        hdrTextCol.addView(titleTv);

        headerSub = new TextView(activity);
        headerSub.setText("Loading ROM Pokédex & SAV6XY...");
        headerSub.setTextColor(0xfffff5d6);
        headerSub.setTextSize(11.5f);
        headerSub.setSingleLine(true);
        headerSub.setEllipsize(TextUtils.TruncateAt.END);
        headerSub.setPadding(0, dp(2), 0, 0);
        hdrTextCol.addView(headerSub);
        header.addView(hdrTextCol, new LinearLayout.LayoutParams(0, -2, 1f));

        final android.app.Dialog[] dlgHolder = new android.app.Dialog[1];
        TextView closeBtn = new TextView(activity);
        closeBtn.setText("✕ Close");
        closeBtn.setTextColor(0xffffffff);
        closeBtn.setTextSize(12);
        closeBtn.setTypeface(Typeface.DEFAULT_BOLD);
        closeBtn.setPadding(dp(14), dp(8), dp(14), dp(8));
        closeBtn.setBackground(PokeZTheme.glossButton(activity, 0xffef4444, 0xffb91c1c, 0xfffca5a5, 9));
        closeBtn.setOnClickListener(v -> {
            PokeZSfx.playCancel();
            if (dlgHolder[0] != null) dlgHolder[0].dismiss();
        });
        LinearLayout.LayoutParams clp = new LinearLayout.LayoutParams(-2, -2);
        clp.setMarginStart(dp(8));
        header.addView(closeBtn, clp);
        LinearLayout.LayoutParams hlp = new LinearLayout.LayoutParams(-1, -2);
        if (hasBezel) hlp.bottomMargin = dp(6);
        root.addView(header, hlp);

        // Hardware 4-Tab Bar (Map | Radar | Pokédex | Gameplay / QoL)
        LinearLayout tabs = new LinearLayout(activity);
        tabs.setOrientation(LinearLayout.HORIZONTAL);
        tabs.setPadding(dp(4), dp(4), dp(4), dp(4));
        GradientDrawable tabTrack = new GradientDrawable();
        tabTrack.setColor(0x55000000);
        tabTrack.setCornerRadius(dp(11));
        tabTrack.setStroke(dp(1), 0x44000000);
        tabs.setBackground(tabTrack);

        String[] names = {"Map", "Radar", "Pokédex", "Gameplay / QoL"};
        int[] tabIcons = {
            PokeZTheme.ICON_MAP_PIN, PokeZTheme.ICON_RADAR,
            PokeZTheme.ICON_POKEDEX, PokeZTheme.ICON_SETTINGS
        };
        for (int i = 0; i < names.length; i++) {
            final int idx = i;
            Button btn = new Button(activity);
            btn.setText(names[i]);
            btn.setAllCaps(false);
            btn.setTextSize(12.5f);
            btn.setPadding(dp(12), dp(6), dp(10), dp(6));
            btn.setMinimumHeight(dp(38));
            btn.setStateListAnimator(null);
            PokeZTheme.setLeftIcon(activity, btn, tabIcons[i], 16, 6);
            btn.setOnClickListener(v -> {
                PokeZSfx.playSelect();
                selectTab(idx);
            });
            tabButtons[i] = btn;
            LinearLayout.LayoutParams lp = new LinearLayout.LayoutParams(0, dp(38), 1f);
            if (i > 0) lp.setMarginStart(dp(5));
            tabs.addView(btn, lp);
        }
        LinearLayout.LayoutParams tabsLp = new LinearLayout.LayoutParams(-1, -2);
        tabsLp.bottomMargin = dp(8);
        root.addView(tabs, tabsLp);

        // Silver Chamfered LCD Bezel + Dark Glass Viewport
        FrameLayout lcdBezel = new FrameLayout(activity);
        lcdBezel.setBackground(PokeZTheme.kantoPokedexLcdBezelDrawable(activity));
        lcdBezel.setPadding(dp(10), dp(10), dp(10), dp(10));

        lcdViewport = new LinearLayout(activity);
        lcdViewport.setOrientation(LinearLayout.VERTICAL);
        lcdBezel.addView(lcdViewport, new FrameLayout.LayoutParams(-1, -1));

        bodyScroll = new ScrollView(activity);
        bodyScroll.setVerticalScrollBarEnabled(false);
        bodyScroll.setFillViewport(true);

        bodyHost = new LinearLayout(activity);
        bodyHost.setOrientation(LinearLayout.VERTICAL);
        bodyHost.setPadding(dp(4), dp(4), dp(4), dp(6));

        root.addView(lcdBezel, new LinearLayout.LayoutParams(-1, 0, 1f));

        android.app.Dialog dialog = PokeZTheme.createFullscreenDialog(activity, root, 0xff181c24);
        dlgHolder[0] = dialog;
        sActiveCompanion = new java.lang.ref.WeakReference<>(this);
        PokeZFashionDialog.setOnSmImportCompleted(() -> {
            if (activeTab == TAB_GAMEPLAY && bodyHost != null) renderTab();
        });
        dialog.setOnDismissListener(d -> {
            PokeZCompanion cur = sActiveCompanion != null ? sActiveCompanion.get() : null;
            if (cur == this) sActiveCompanion = null;
            stopCompanionMapTicker();
            dexPanel.stopAnimations();
            PokeZFashionDialog.setOnSmImportCompleted(null);
            if (onDismiss != null) onDismiss.run();
        });
        dialog.setOnKeyListener((d, code, event) -> {
            if (code == KeyEvent.KEYCODE_BUTTON_B && event.getAction() == KeyEvent.ACTION_UP) {
                if (activeTab == TAB_POKEDEX && dexPanel.handleBack()) {
                    return true;
                }
                d.cancel();
                return true;
            }
            if ((code == KeyEvent.KEYCODE_BUTTON_L1 || code == KeyEvent.KEYCODE_BUTTON_R1)
                    && event.getAction() == KeyEvent.ACTION_UP) {
                int step = code == KeyEvent.KEYCODE_BUTTON_L1 ? -1 : 1;
                selectTab((activeTab + step + 4) % 4);
                return true;
            }
            return false;
        });
        dialog.show();
        PokeZTheme.applyFullscreenWindow(dialog.getWindow(), 0xff181c24);
        if (dialog.getWindow() != null) {
            dialog.getWindow().clearFlags(
                    android.view.WindowManager.LayoutParams.FLAG_NOT_FOCUSABLE
                            | android.view.WindowManager.LayoutParams.FLAG_ALT_FOCUSABLE_IM);
            dialog.getWindow().setSoftInputMode(
                    android.view.WindowManager.LayoutParams.SOFT_INPUT_ADJUST_PAN
                            | android.view.WindowManager.LayoutParams.SOFT_INPUT_STATE_HIDDEN);
        }

        styleTabs();
        loadDataAsync();
        renderTab();
        PokeZTheme.applyTreeFont(activity, root);
        PokeZTheme.makeClickablesInteractive(root);
        PokeZTheme.animateDialogEnter(root);
    }

    private void selectTab(int idx) {
        if (activeTab == idx && idx == TAB_POKEDEX && dexPanel.isEntrySummaryMode()) {
            dexPanel.clearEntrySummaryMode();
        }
        activeTab = idx;
        if (idx != TAB_POKEDEX) {
            dexPanel.clearEntrySummaryMode();
        }
        styleTabs();
        renderTab();
    }

    private void styleTabs() {
        for (int i = 0; i < tabButtons.length; i++) {
            Button b = tabButtons[i];
            if (b == null) continue;
            boolean sel = i == activeTab;
            b.setBackground(PokeZTheme.kantoPokedexTabDrawable(activity, sel));
            b.setTextColor(sel ? 0xffffffff : 0xffcbd5e1);
            b.setTypeface(sel ? Typeface.DEFAULT_BOLD : Typeface.DEFAULT);
        }
    }

    private void loadDataAsync() {
        dexLoading = true;
        new Thread(() -> {
            loadDexCacheSync();
            loadSaveSummarySync();
            activity.runOnUiThread(() -> {
                dexLoading = false;
                updateHeaderSubtitle();
                renderTab();
            });
        }, "pokez-companion-load").start();
    }

    private void loadDexCacheSync() {
        speciesById.clear();
        zoneById.clear();
        preEvosById.clear();
        abilityNames.clear();
        itemNames.clear();
        allZoneNames.clear();
        allSpecies.clear();
        allZones.clear();
        dexError = null;
        dexRoot = null;

        File cacheFile = new File(activity.getFilesDir(), "companion/" + titleId + "/dex_cache.json");
        if (!cacheFile.isFile()) {
            dexError = "ROM Pokédex cache not extracted yet. Launch Pokémon X/Y once to auto-extract Pokédex, Evolutions & Encounters directly from your ROM.";
            return;
        }
        try {
            byte[] raw = SaveManager.readFileBytes(cacheFile);
            JSONObject obj = new JSONObject(new String(raw, StandardCharsets.UTF_8));
            JSONArray ablArr = obj.optJSONArray("abilities");
            if (ablArr != null) for (int i = 0; i < ablArr.length(); i++) abilityNames.add(ablArr.optString(i, ""));
            JSONArray itemArr = obj.optJSONArray("items");
            if (itemArr != null) for (int i = 0; i < itemArr.length(); i++) itemNames.add(itemArr.optString(i, ""));

            JSONArray spArr = obj.optJSONArray("species");
            if (spArr != null) {
                for (int i = 0; i < spArr.length(); i++) {
                    JSONObject s = spArr.getJSONObject(i);
                    int sid = s.optInt("id");
                    speciesById.put(sid, s);
                    allSpecies.add(s);
                    JSONArray evos = s.optJSONArray("evos");
                    if (evos != null) {
                        for (int j = 0; j < evos.length(); j++) {
                            JSONObject e = evos.optJSONObject(j);
                            if (e == null) continue;
                            int target = e.optInt("sp");
                            List<PokeZDexPanel.PreEvoEdge> list = preEvosById.get(target);
                            if (list == null) {
                                list = new ArrayList<>();
                                preEvosById.put(target, list);
                            }
                            list.add(new PokeZDexPanel.PreEvoEdge(sid, e.optInt("m"), e.optInt("a")));
                        }
                    }
                }
            }
            JSONArray znNames = obj.optJSONArray("zone_names");
            if (znNames != null) {
                for (int i = 0; i < znNames.length(); i++) {
                    allZoneNames.add(znNames.optString(i, ""));
                }
            }
            JSONArray znArr = obj.optJSONArray("zones");
            if (znArr != null) {
                for (int i = 0; i < znArr.length(); i++) {
                    JSONObject z = znArr.getJSONObject(i);
                    zoneById.put(z.optInt("id"), z);
                    allZones.add(z);
                }
            }
            dexRoot = obj;
        } catch (Exception e) {
            dexError = "Failed to load dex cache: " + e.getMessage();
        }
    }

    private void loadSaveSummarySync() {
        caughtSet.clear();
        seenSet.clear();
        File main = SaveManager.findMainSaveFile(activity, titleId);
        if (main.isFile()) {
            try {
                String rawJson = nativeInspectSaveJson(main.getAbsolutePath());
                if (rawJson != null && !rawJson.isEmpty()) {
                    saveSummary = new JSONObject(rawJson);
                    JSONArray cArr = saveSummary.optJSONArray("caught_ids");
                    if (cArr != null) {
                        for (int i = 0; i < cArr.length(); i++) caughtSet.add(cArr.optInt(i));
                    }
                    JSONArray sArr = saveSummary.optJSONArray("seen_ids");
                    if (sArr != null) {
                        for (int i = 0; i < sArr.length(); i++) seenSet.add(sArr.optInt(i));
                    }
                }
            } catch (Exception ignored) {
                saveSummary = null;
            }
        } else {
            saveSummary = null;
        }
        if (gameRunning) {
            try {
                String liveRaw = nativeLiveHudJson();
                if (liveRaw != null && !liveRaw.isEmpty()) {
                    JSONObject live = new JSONObject(liveRaw);
                    liveHudObj = live;
                    JSONArray lca = live.optJSONArray("caught_ids");
                    if (lca != null) {
                        for (int i = 0; i < lca.length(); i++) {
                            int id = lca.optInt(i);
                            if (id > 0) {
                                caughtSet.add(id);
                                seenSet.add(id);
                            }
                        }
                    }
                    JSONArray lsa = live.optJSONArray("seen_ids");
                    if (lsa != null) {
                        for (int i = 0; i < lsa.length(); i++) {
                            int id = lsa.optInt(i);
                            if (id > 0) seenSet.add(id);
                        }
                    }
                    JSONArray liveParty = live.optJSONArray("party");
                    if (liveParty != null && liveParty.length() > 0) {
                        for (int i = 0; i < liveParty.length(); i++) {
                            JSONObject pm = liveParty.optJSONObject(i);
                            if (pm != null && !pm.optBoolean("is_egg")) {
                                int sp = pm.optInt("species");
                                if (sp > 0) {
                                    caughtSet.add(sp);
                                    seenSet.add(sp);
                                }
                            }
                        }
                        if (saveSummary == null) saveSummary = new JSONObject();
                        saveSummary.put("party", liveParty);
                        JSONArray liveDc = live.optJSONArray("daycare");
                        if (liveDc != null && liveDc.length() == 2) saveSummary.put("daycare", liveDc);
                        saveSummary.put("egg_available", live.optBoolean("egg_available"));
                        saveSummary.put("badges", live.optInt("badges", saveSummary.optInt("badges")));
                        saveSummary.put("repel_steps", live.optInt("repel_steps", saveSummary.optInt("repel_steps")));
                        saveSummary.put("level_cap", live.optInt("level_cap", 12));
                        saveSummary.put("hard_level_cap", live.optBoolean("hard_level_cap", false));
                    }
                }
            } catch (Exception ignored) {
            }
        }
        dexPanel.setData(dexRoot, allSpecies, speciesById, zoneById, preEvosById,
                abilityNames, itemNames, caughtSet, seenSet);
    }

    private void updateHeaderSubtitle() {
        if (headerSub == null) return;
        StringBuilder sb = new StringBuilder();
        if (dexRoot != null) {
            sb.append(allSpecies.size()).append(" Pokémon · ").append(allZones.size()).append(" Wild Zones");
            if (dexRoot.optBoolean("trade_evo_fixes")) sb.append(" · TradeEvosFixed");
            if (dexRoot.optBoolean("catch_em_all")) sb.append(" · CatchEmAll");
        } else {
            sb.append("Title ").append(titleId);
        }
        if (saveSummary != null && saveSummary.has("ot_name")) {
            sb.append(" | OT: ").append(saveSummary.optString("ot_name", ""));
        } else if (liveHudObj != null && !liveHudObj.optString("trainer_name", "").isEmpty()) {
            sb.append(" | OT: ").append(liveHudObj.optString("trainer_name"));
        }
        headerSub.setText(sb.toString());
    }

    private void renderTab() {
        if (lcdViewport == null || bodyHost == null) return;
        stopCompanionMapTicker();
        dexPanel.stopAnimations();

        lcdViewport.removeAllViews();
        bodyHost.removeAllViews();
        if (bodyHost.getParent() instanceof android.view.ViewGroup) {
            ((android.view.ViewGroup) bodyHost.getParent()).removeView(bodyHost);
        }

        if (activeTab == TAB_POKEDEX && isWideFold()) {
            lcdViewport.addView(bodyHost, new LinearLayout.LayoutParams(-1, -1));
            renderDexTab();
            PokeZTheme.applyTreeFont(activity, bodyHost);
            PokeZTheme.makeClickablesInteractive(bodyHost);
            return;
        }

        bodyScroll.addView(bodyHost, new ScrollView.LayoutParams(-1, -2));
        lcdViewport.addView(bodyScroll, new LinearLayout.LayoutParams(-1, -1));

        switch (activeTab) {
            case TAB_MAP:
                renderMapTab();
                break;
            case TAB_RADAR:
                renderRadarTab();
                break;
            default:
                renderGameplayOptionsTab();
                break;
        }
        PokeZTheme.applyTreeFont(activity, bodyHost);
        PokeZTheme.makeClickablesInteractive(bodyHost);
    }

    private void pollZoneMapAsync(int retries) {
        if (!gameRunning || retries <= 0) return;
        uiHandler.postDelayed(() -> {
            if (bodyHost == null || activeTab != TAB_MAP) return;
            try {
                JSONObject m = new JSONObject(nativeZoneMapJson());
                if (m.optInt("zone_id", -1) >= 0) {
                    zoneMapObj = m;
                    renderTab();
                    return;
                }
            } catch (Exception ignored) {
            }
            pollZoneMapAsync(retries - 1);
        }, 180);
    }

    // =========================================================================
    // TAB 0: LIVE MAP (01 | COMPANION — LIVE MAP)
    // =========================================================================
    private void renderMapTab() {
        if (!gameRunning) {
            LinearLayout c = darkGlassCard();
            c.addView(label("Kalos Overhead Cartography Map", 15.5f, 0xffffffff, true));
            TextView msg = label("Open Kalos Companion in-game while exploring Kalos to view live terrain contours, tall grass, ledges, trainers, warps, and hidden items.",
                    12.5f, 0xffcbd5e1, false);
            msg.setPadding(0, dp(4), 0, 0);
            c.addView(msg);
            bodyHost.addView(c);
            return;
        }

        int liveZone = nativeLiveZoneId();
        try {
            String lr = nativeLiveHudJson();
            if (lr != null && !lr.isEmpty()) liveHudObj = new JSONObject(lr);
            String mr = nativeZoneMapJson();
            if (mr != null && !mr.isEmpty()) zoneMapObj = new JSONObject(mr);
        } catch (Exception ignored) {
        }
        if (liveZone >= 0 && (zoneMapObj == null || zoneMapObj.optInt("zone_id", -1) != liveZone)) {
            nativeRequestZoneMap(liveZone);
            pollZoneMapAsync(6);
        }

        LinearLayout cardBox = darkGlassCard();
        boolean mapReady = zoneMapObj != null && zoneMapObj.optInt("zone_id", -1) >= 0;
        String zName = mapReady
                ? zoneMapObj.optString("name", "Zone #" + liveZone)
                : (liveZone >= 0 ? ("Zone #" + liveZone + " (loading map...)") : "Waiting for Kalos zone...");
        cardBox.addView(label("Kalos Cartography · " + zName, 15.5f, 0xffffffff, true));

        String metaLine = mapReady && liveHudObj != null
                ? String.format(Locale.ROOT, "Player: (%.0f, %.0f) · %d×%d tiles · Tap marker to track",
                        liveHudObj.optDouble("player_tx"), liveHudObj.optDouble("player_ty"),
                        zoneMapObj.optInt("width", 0), zoneMapObj.optInt("height", 0))
                : "Synchronizing live Kalos tile grid...";
        TextView metaTv = label(metaLine, 11.5f, 0xff93c5fd, false);
        metaTv.setPadding(0, dp(2), 0, dp(8));
        cardBox.addView(metaTv);

        PokeZMapView mapView = new PokeZMapView(activity);
        mapView.setBackgroundColor(0xff081224);
        mapView.setFilters(mapFilterExits, mapFilterTrainers, mapFilterItems, mapFilterNpcs);
        mapView.setMapData(zoneMapObj);
        if (liveHudObj != null) {
            int zId = liveHudObj.optInt("zone_id", -1);
            mapView.updatePlayer(
                    (float) liveHudObj.optDouble("player_tx"),
                    (float) liveHudObj.optDouble("player_ty"),
                    liveHudObj.optInt("player_rot"),
                    zId >= 0);
            if (zId >= 0) {
                int npcCnt = nativeLiveNpcPoses(zId, companionNpcBuf);
                if (npcCnt > 0) {
                    mapView.updateLiveNpcs(companionNpcBuf, npcCnt);
                }
                int wildCnt = nativeLiveWildPoses(zId, companionWildBuf);
                mapView.updateLiveWilds(companionWildBuf, wildCnt);
                if (nativeLiveEventFlags(companionEventFlagsBuf)) {
                    mapView.updateEventFlags(companionEventFlagsBuf);
                }
            }
        }
        activeCompanionMapView = mapView;
        if (!mapLiveTickerRunning) {
            mapLiveTickerRunning = true;
            uiHandler.postDelayed(mapLiveTicker, 160);
        }
        if (mapWpX >= 0f && mapWpY >= 0f) {
            mapView.setWaypoint(mapWpX, mapWpY, mapWpLabel);
        } else if (mapView.hasActiveWaypoint()) {
            mapWpX = mapView.activeWaypointX();
            mapWpY = mapView.activeWaypointY();
            mapWpLabel = mapView.activeWaypointLabel();
        }
        TextView wpStatus = label(mapWpX >= 0f
                ? ("Tracking: " + mapWpLabel
                        + String.format(Locale.ROOT, " @ (%.0f, %.0f) · %d steps  [Tap to clear]",
                                mapWpX, mapWpY, mapView.activeRouteSteps()))
                : "Tap an exit, HM obstacle, trainer, or item on the map (or list below) to trace route",
                11.5f, KALOS_GOLD, false);
        wpStatus.setPadding(0, dp(6), 0, dp(4));
        wpStatus.setOnClickListener(v -> {
            if (mapWpX >= 0f || mapView.hasActiveWaypoint()) {
                mapWpX = -1f;
                mapWpY = -1f;
                mapWpLabel = "";
                mapView.clearWaypoint();
                wpStatus.setText("Tap an exit, HM obstacle, trainer, or item on the map (or list below) to trace route");
            }
        });
        mapView.setOnPoiSelectedListener((kind, lbl, tx, ty) -> {
            mapWpX = tx;
            mapWpY = ty;
            mapWpLabel = lbl;
            wpStatus.setText("Tracking: " + lbl
                    + String.format(Locale.ROOT, " @ (%.0f, %.0f) · %d steps  [Tap to clear]",
                            tx, ty, mapView.activeRouteSteps()));
        });
        cardBox.addView(mapView, new LinearLayout.LayoutParams(-1, isWideFold() ? dp(285) : dp(235)));
        cardBox.addView(wpStatus);

        LinearLayout tools = new LinearLayout(activity);
        tools.setPadding(0, dp(4), 0, 0);
        String[] act = {"+", "−", "Center", mapFilterExits ? "Exits ✓" : "Exits",
                mapFilterTrainers ? "Foes ✓" : "Foes", mapFilterItems ? "Items ✓" : "Items"};
        boolean[] toggles = {false, false, false, mapFilterExits, mapFilterTrainers, mapFilterItems};
        for (int i = 0; i < act.length; i++) {
            final int idx = i;
            boolean activePill = toggles[i];
            Button b = new Button(activity);
            b.setText(act[i]);
            b.setAllCaps(false);
            b.setTextSize(11.5f);
            b.setTypeface(Typeface.DEFAULT_BOLD);
            b.setStateListAnimator(null);
            b.setPadding(dp(4), dp(2), dp(4), dp(2));
            b.setBackground(PokeZTheme.glassPanel(activity,
                    activePill ? 0xff2563eb : 0xff16294a,
                    activePill ? 0xff1d4ed8 : 0xff0f1e38,
                    activePill ? 0xff93c5fd : 0xff3b598a, 1, 8));
            b.setTextColor(0xffffffff);
            b.setOnClickListener(v -> {
                PokeZSfx.playSelect();
                switch (idx) {
                    case 0: mapView.zoomBy(1.3f); break;
                    case 1: mapView.zoomBy(0.77f); break;
                    case 2: mapView.centerOnPlayer(); break;
                    case 3: mapFilterExits = !mapFilterExits; renderTab(); break;
                    case 4: mapFilterTrainers = !mapFilterTrainers; renderTab(); break;
                    case 5: mapFilterItems = !mapFilterItems; renderTab(); break;
                }
            });
            LinearLayout.LayoutParams blp = new LinearLayout.LayoutParams(0, dp(36), 1f);
            if (i > 0) blp.setMarginStart(dp(5));
            tools.addView(b, blp);
        }
        cardBox.addView(tools);
        bodyHost.addView(cardBox);

        if (mapReady) {
            addMapPoiListCard("Exits & Warps", zoneMapObj.optJSONArray("warps"), true, mapView, wpStatus);
            addMapPoiListCard("Items & Hidden Spots", zoneMapObj.optJSONArray("items"), false, mapView, wpStatus);
        }
    }

    private void addMapPoiListCard(String title, JSONArray arr, boolean isWarp, PokeZMapView mapView, TextView wpStatus) {
        if (arr == null || arr.length() == 0) return;
        boolean hasFlags = !isWarp && nativeLiveEventFlags(companionEventFlagsBuf);
        LinearLayout c = darkGlassCard();
        c.addView(label(title + " (" + arr.length() + ")", 13.5f, 0xffffffff, true));
        int limit = Math.min(arr.length(), 16);
        for (int i = 0; i < limit; i++) {
            JSONObject o = arr.optJSONObject(i);
            if (o == null) continue;
            float tx = (float) o.optDouble("x");
            float ty = (float) o.optDouble("y");
            String itemLbl = o.optString("label", "");
            int evFlag = !isWarp ? o.optInt("event_flag", 0) : 0;
            boolean collected = hasFlags && evFlag > 0 && evFlag < 3328
                    && (((companionEventFlagsBuf[evFlag >> 3] & 0xFF) & (1 << (evFlag & 7))) != 0);
            String lbl = isWarp
                    ? ("[" + o.optString("kind") + "] " + o.optString("dest_name"))
                    : (!itemLbl.isEmpty()
                            ? ("[" + o.optString("kind") + "] " + itemLbl)
                            : ("[" + o.optString("kind") + "] #" + o.optInt("script")));
            TextView row = label(
                    String.format(Locale.ROOT, "%s%s  (%.0f, %.0f)", collected ? "✓ " : "• ", lbl, tx, ty),
                    12f, collected ? 0xff64748b : 0xff93c5fd, false);
            if (collected) {
                row.setPaintFlags(row.getPaintFlags() | android.graphics.Paint.STRIKE_THRU_TEXT_FLAG);
            }
            row.setPadding(0, dp(4), 0, dp(4));
            row.setOnClickListener(v -> {
                PokeZSfx.playDecide();
                mapWpX = tx;
                mapWpY = ty;
                mapWpLabel = lbl;
                mapView.setWaypoint(tx, ty, lbl);
                wpStatus.setText("Tracking: " + lbl
                        + String.format(Locale.ROOT, " @ (%.0f, %.0f) · %d steps  [Tap to clear]",
                                tx, ty, mapView.activeRouteSteps()));
            });
            c.addView(row);
        }
        bodyHost.addView(c);
    }

    // =========================================================================
    // TAB 1: EXPANDED ROUTE RADAR (02 | COMPANION — ROUTE RADAR)
    // =========================================================================
    private void renderRadarTab() {
        if (dexLoading) {
            bodyHost.addView(label("Reading ROM Kalos encounter data...", 14, 0xffcbd5e1, false));
            return;
        }
        if (dexRoot == null) {
            LinearLayout c = darkGlassCard();
            c.addView(label("Kalos Route Radar", 15, 0xffffffff, true));
            c.addView(label(dexError != null ? dexError : "Boot Pokémon X/Y once to populate Kalos encounter tables.",
                    13, 0xffcbd5e1, false));
            bodyHost.addView(c);
            return;
        }

        int liveZone = gameRunning ? nativeLiveZoneId() : -1;
        int savedZone = saveSummary != null ? saveSummary.optInt("current_zone", -1) : -1;
        int playerZone = liveZone >= 0 ? liveZone : savedZone;
        int activeZone = radarBrowseZoneId >= 0 ? radarBrowseZoneId : playerZone;
        boolean isBrowsing = radarBrowseZoneId >= 0 && radarBrowseZoneId != playerZone;
        boolean isLive = !isBrowsing && liveZone >= 0;

        // Aggregate encounters by (speciesId, methodKey) using exact XY encounter slot weights
        List<RadarCardData> allCards = new ArrayList<>();
        Set<Integer> uniqueSpecies = new HashSet<>();
        Set<Integer> uniqueCaught = new HashSet<>();
        int countGrass = 0, countFlowers = 0, countSurf = 0, countOther = 0;

        JSONObject zoneObj = activeZone >= 0 ? zoneById.get(activeZone) : null;
        JSONArray rawSlots = zoneObj != null ? zoneObj.optJSONArray("slots") : null;
        if (rawSlots != null && rawSlots.length() > 0) {
            Map<String, RadarCardData> grouped = new LinkedHashMap<>();
            Map<String, Integer> methodSlotPos = new LinkedHashMap<>();
            for (int i = 0; i < rawSlots.length(); i++) {
                JSONObject sl = rawSlots.optJSONObject(i);
                if (sl == null) continue;
                int spId = sl.optInt("sp");
                if (spId <= 0) continue;
                String method = sl.optString("method", "Grass");
                int pos = methodSlotPos.containsKey(method) ? methodSlotPos.get(method) : 0;
                methodSlotPos.put(method, pos + 1);
                int w = PokeZDexPanel.xySlotWeight(method, pos);

                String key = spId + "|" + method;
                RadarCardData card = grouped.get(key);
                if (card == null) {
                    card = new RadarCardData(spId, method, sl.optInt("min"), sl.optInt("max"), w);
                    grouped.put(key, card);
                } else {
                    card.minLv = Math.min(card.minLv, sl.optInt("min"));
                    card.maxLv = Math.max(card.maxLv, sl.optInt("max"));
                    card.chancePct = Math.min(100, card.chancePct + w);
                }
            }
            for (RadarCardData c : grouped.values()) {
                allCards.add(c);
                uniqueSpecies.add(c.speciesId);
                if (caughtSet.contains(c.speciesId)) uniqueCaught.add(c.speciesId);
                int cat = methodCategory(c.method);
                if (cat == 1) countGrass++;
                else if (cat == 2) countFlowers++;
                else if (cat == 3) countSurf++;
                else countOther++;
            }
        }

        // Top Header Card: Live badge + Route Title + Caught X/Y pill + Browse Routes button
        LinearLayout hdrCard = darkGlassCard();
        LinearLayout topRow = new LinearLayout(activity);
        topRow.setGravity(Gravity.CENTER_VERTICAL);

        LinearLayout locCol = new LinearLayout(activity);
        locCol.setOrientation(LinearLayout.VERTICAL);
        if (activeZone >= 0) {
            String statusText = isLive
                    ? ("● CURRENT LOCATION (LIVE) · Zone #" + activeZone)
                    : (isBrowsing ? ("● BROWSING ROUTE · Zone #" + activeZone)
                    : ("● LAST SAVED LOCATION · Zone #" + activeZone));
            int statusColor = isLive ? CAUGHT_GREEN : (isBrowsing ? KALOS_CYAN : KALOS_GOLD);
            locCol.addView(label(statusText, 11f, statusColor, true));
            locCol.addView(label(resolveZoneName(activeZone), 19f, 0xffffffff, true));
        } else {
            locCol.addView(label("● LOCATION NOT DETECTED YET", 11f, KALOS_GOLD, true));
            locCol.addView(label("Explore Kalos or Browse Routes", 17f, 0xffffffff, true));
        }
        topRow.addView(locCol, new LinearLayout.LayoutParams(0, -2, 1f));

        if (!uniqueSpecies.isEmpty()) {
            TextView caughtPill = label(
                    "Caught: " + uniqueCaught.size() + "/" + uniqueSpecies.size(),
                    11.5f, 0xffffffff, true);
            caughtPill.setPadding(dp(11), dp(6), dp(11), dp(6));
            caughtPill.setBackground(PokeZTheme.glassPanel(activity,
                    0xff166534, 0xff14532d, 0xff4ade80, 1, 9));
            LinearLayout.LayoutParams cplp = new LinearLayout.LayoutParams(-2, -2);
            cplp.setMarginEnd(dp(7));
            topRow.addView(caughtPill, cplp);
        }

        if (isBrowsing && playerZone >= 0) {
            TextView liveBtn = label("↩ Live Zone", 11.5f, 0xffffffff, true);
            liveBtn.setPadding(dp(10), dp(7), dp(10), dp(7));
            liveBtn.setBackground(PokeZTheme.glossButton(activity, 0xff0ea5e9, 0xff0369a1, 0xff7dd3fc, 9));
            liveBtn.setOnClickListener(v -> {
                radarBrowseZoneId = -1;
                radarMethodFilter = 0;
                renderTab();
            });
            LinearLayout.LayoutParams lbp = new LinearLayout.LayoutParams(-2, -2);
            lbp.setMarginEnd(dp(7));
            topRow.addView(liveBtn, lbp);
        }

        TextView browseBtn = label("Browse " + allZones.size() + " Routes ▾", 11.5f, 0xffffffff, true);
        browseBtn.setPadding(dp(12), dp(7), dp(12), dp(7));
        browseBtn.setBackground(PokeZTheme.glossButton(activity, 0xff2563eb, 0xff1d4ed8, 0xff60a5fa, 9));
        browseBtn.setOnClickListener(v -> showRouteBrowserDialog());
        topRow.addView(browseBtn);
        hdrCard.addView(topRow);

        // Method Filter Chips Row + Caught/Uncaught Legend
        LinearLayout filterRow = new LinearLayout(activity);
        filterRow.setGravity(Gravity.CENTER_VERTICAL);
        filterRow.setPadding(0, dp(10), 0, 0);

        List<String> fNames = new ArrayList<>();
        List<Integer> fCodes = new ArrayList<>();
        fNames.add("All (" + allCards.size() + ")"); fCodes.add(0);
        fNames.add("Tall Grass (" + countGrass + ")"); fCodes.add(1);
        fNames.add("Flowers (" + countFlowers + ")"); fCodes.add(2);
        fNames.add("Surf / Rod (" + countSurf + ")"); fCodes.add(3);
        if (countOther > 0) {
            fNames.add("Cave / Rock (" + countOther + ")"); fCodes.add(4);
        }

        for (int i = 0; i < fNames.size(); i++) {
            final int fc = fCodes.get(i);
            boolean sel = radarMethodFilter == fc;
            TextView pill = label(fNames.get(i), 11f, sel ? 0xffffffff : 0xffcbd5e1, true);
            pill.setPadding(dp(10), dp(5), dp(10), dp(5));
            pill.setBackground(PokeZTheme.glassPanel(activity,
                    sel ? 0xff2563eb : 0xff16294a,
                    sel ? 0xff1d4ed8 : 0xff0f1e38,
                    sel ? 0xff93c5fd : 0xff3b598a, 1, 8));
            pill.setOnClickListener(v -> {
                radarMethodFilter = fc;
                renderTab();
            });
            LinearLayout.LayoutParams plp = new LinearLayout.LayoutParams(-2, -2);
            plp.setMarginEnd(dp(6));
            filterRow.addView(pill, plp);
        }

        filterRow.addView(new View(activity), new LinearLayout.LayoutParams(dp(4), 1, 1f));

        View caughtIc = PokeZTheme.iconView(activity, PokeZTheme.ICON_POKEBALL, 13, 0xffef4444);
        filterRow.addView(caughtIc);
        TextView cLeg = label(" Caught   ", 10.5f, 0xffcbd5e1, false);
        filterRow.addView(cLeg);
        View uncaughtIc = PokeZTheme.iconView(activity, PokeZTheme.ICON_UNCAUGHT_RING, 13, 0xff94a3b8);
        filterRow.addView(uncaughtIc);
        filterRow.addView(label(" Uncaught", 10.5f, 0xff94a3b8, false));

        hdrCard.addView(filterRow);
        bodyHost.addView(hdrCard);

        // Filtered encounter list
        List<RadarCardData> shown = new ArrayList<>();
        for (RadarCardData c : allCards) {
            if (radarMethodFilter != 0 && methodCategory(c.method) != radarMethodFilter) continue;
            shown.add(c);
        }

        if (shown.isEmpty()) {
            LinearLayout empty = darkGlassCard();
            String emptyMsg = activeZone < 0
                    ? "Step onto any wild Kalos route or tap Browse Routes above."
                    : (allCards.isEmpty()
                    ? "No wild Pokémon spawn in this area (town or interior). Tap Browse Routes to inspect any wild route."
                    : "No encounters match the selected habitat filter.");
            empty.addView(label(emptyMsg, 13f, 0xffcbd5e1, false));
            bodyHost.addView(empty);
            return;
        }

        // 2-Column Responsive Encounter Grid
        boolean twoCol = isWideFold();
        LinearLayout grid = new LinearLayout(activity);
        grid.setOrientation(LinearLayout.VERTICAL);
        int step = twoCol ? 2 : 1;
        for (int i = 0; i < shown.size(); i += step) {
            LinearLayout row = new LinearLayout(activity);
            row.setOrientation(LinearLayout.HORIZONTAL);
            LinearLayout.LayoutParams rlp = new LinearLayout.LayoutParams(-1, -2);
            rlp.topMargin = dp(7);

            row.addView(buildRadarEncounterCard(shown.get(i)), new LinearLayout.LayoutParams(0, -1, 1f));
            if (twoCol) {
                LinearLayout.LayoutParams secondLp = new LinearLayout.LayoutParams(0, -1, 1f);
                secondLp.setMarginStart(dp(8));
                if (i + 1 < shown.size()) {
                    row.addView(buildRadarEncounterCard(shown.get(i + 1)), secondLp);
                } else {
                    row.addView(new View(activity), secondLp);
                }
            }
            grid.addView(row, rlp);
        }
        bodyHost.addView(grid);

        TextView footer = label("Tap any Pokémon card for Pokédex Summary · Synced live with Top-Right PiP Radar",
                11f, 0xff94a3b8, false);
        footer.setGravity(Gravity.CENTER);
        footer.setPadding(0, dp(10), 0, dp(4));
        bodyHost.addView(footer);
    }

    private LinearLayout buildRadarEncounterCard(RadarCardData data) {
        JSONObject spObj = speciesById.get(data.speciesId);
        String name = spObj != null ? spObj.optString("name", "#" + data.speciesId) : ("#" + data.speciesId);
        int t1 = spObj != null ? spObj.optInt("t1", 0) : 0;
        int t2 = spObj != null ? spObj.optInt("t2", 255) : 255;
        int tint = (t1 >= 0 && t1 < TYPE_COLORS.length) ? TYPE_COLORS[t1] : KALOS_BLUE;
        boolean caught = caughtSet.contains(data.speciesId);

        LinearLayout card = new LinearLayout(activity);
        card.setOrientation(LinearLayout.HORIZONTAL);
        card.setGravity(Gravity.CENTER_VERTICAL);
        card.setPadding(dp(11), dp(9), dp(11), dp(9));
        card.setBackground(PokeZTheme.glassPanel(activity,
                caught ? 0xff162e52 : 0xff12233f,
                caught ? 0xff0f203b : 0xff0c182d,
                caught ? 0xff3b6bb0 : 0xff2b4776, 1, 11));

        // Left: Crisp 2D Pokémon Sprite
        ImageView spriteIv = PokeZSprites.pokemonIconView(activity, data.speciesId, 48, tint);
        LinearLayout.LayoutParams silp = new LinearLayout.LayoutParams(dp(48), dp(48));
        silp.setMarginEnd(dp(10));
        card.addView(spriteIv, silp);

        // Center: Name, Levels, Type Pills
        LinearLayout midCol = new LinearLayout(activity);
        midCol.setOrientation(LinearLayout.VERTICAL);
        TextView nameTv = label(name, 14.5f, 0xffffffff, true);
        nameTv.setSingleLine(true);
        nameTv.setEllipsize(TextUtils.TruncateAt.END);
        midCol.addView(nameTv);

        String lvText = data.minLv == data.maxLv
                ? ("Lv " + data.minLv)
                : ("Lv " + data.minLv + "–" + data.maxLv);
        midCol.addView(label(lvText, 11.5f, 0xffcbd5e1, false));

        LinearLayout typeRow = new LinearLayout(activity);
        typeRow.setPadding(0, dp(4), 0, 0);
        typeRow.addView(compactTypePill(t1));
        if (t2 != 255 && t2 != t1) {
            LinearLayout p2 = compactTypePill(t2);
            LinearLayout.LayoutParams p2lp = new LinearLayout.LayoutParams(-2, -2);
            p2lp.setMarginStart(dp(5));
            typeRow.addView(p2, p2lp);
        }
        midCol.addView(typeRow);
        card.addView(midCol, new LinearLayout.LayoutParams(0, -2, 1f));

        // Right Column: Caught/Uncaught icon (top-end) + Method & Spawn % Pill (bottom-end)
        LinearLayout rightCol = new LinearLayout(activity);
        rightCol.setOrientation(LinearLayout.VERTICAL);
        rightCol.setGravity(Gravity.END | Gravity.CENTER_VERTICAL);

        ImageView statusIv = new ImageView(activity);
        if (caught) {
            Drawable ballD = PokeZTheme.optionalResDrawable(activity, "pokeball_hd_4");
            statusIv.setImageDrawable(ballD != null ? ballD
                    : new PokeZTheme.VectorIconDrawable(PokeZTheme.ICON_POKEBALL, 0xffef4444));
        } else {
            statusIv.setImageDrawable(new PokeZTheme.VectorIconDrawable(PokeZTheme.ICON_UNCAUGHT_RING, 0xff94a3b8));
        }
        LinearLayout.LayoutParams stlp = new LinearLayout.LayoutParams(dp(18), dp(18));
        stlp.bottomMargin = dp(8);
        rightCol.addView(statusIv, stlp);

        LinearLayout ratePill = new LinearLayout(activity);
        ratePill.setGravity(Gravity.CENTER_VERTICAL);
        ratePill.setPadding(dp(7), dp(3), dp(8), dp(3));
        String ml = data.method.toLowerCase(Locale.ROOT);
        int habIcon = PokeZTheme.ICON_GRASS;
        int topC = 0xff166534, botC = 0xff14532d, strokeC = 0xff4ade80;
        if (ml.contains("flower")) {
            habIcon = PokeZTheme.ICON_FLOWERS;
            topC = 0xff854d0e; botC = 0xff713f12; strokeC = 0xfffacc15;
        } else if (ml.contains("surf") || ml.contains("rod")) {
            habIcon = PokeZTheme.ICON_WATER;
            topC = 0xff0369a1; botC = 0xff075985; strokeC = 0xff38bdf8;
        } else if (ml.contains("rock") || ml.contains("cave")) {
            habIcon = PokeZTheme.ICON_CAVE;
            topC = 0xff78350f; botC = 0xff451a03; strokeC = 0xfff59e0b;
        }
        ratePill.setBackground(PokeZTheme.glassPanel(activity, topC, botC, strokeC, 1, 7));
        View hi = PokeZTheme.iconView(activity, habIcon, 12, 0);
        LinearLayout.LayoutParams hilp = (LinearLayout.LayoutParams) hi.getLayoutParams();
        hilp.setMarginEnd(dp(4));
        ratePill.addView(hi, hilp);
        String shortMethod = data.method.contains("Flowers") ? "Flowers"
                : data.method.contains("Rock") ? "Rock" : data.method;
        ratePill.addView(label(shortMethod + " " + data.chancePct + "%", 10.5f, 0xffffffff, true));
        rightCol.addView(ratePill);

        card.addView(rightCol);
        card.setOnClickListener(v -> {
            if (speciesById.get(data.speciesId) != null) {
                dexPanel.selectSpecies(data.speciesId, true);
                selectTab(TAB_POKEDEX);
            }
        });
        return card;
    }

    private LinearLayout compactTypePill(int typeId) {
        String name = (typeId >= 0 && typeId < TYPE_SHORT.length) ? TYPE_SHORT[typeId] : "?";
        int color = (typeId >= 0 && typeId < TYPE_COLORS.length) ? TYPE_COLORS[typeId] : 0xff64748b;
        LinearLayout pill = new LinearLayout(activity);
        pill.setGravity(Gravity.CENTER_VERTICAL);
        pill.setPadding(dp(7), dp(2), dp(7), dp(2));
        GradientDrawable g = new GradientDrawable();
        g.setColor(color);
        g.setCornerRadius(dp(5));
        pill.setBackground(g);
        pill.addView(label(name, 9.5f, 0xffffffff, true));
        return pill;
    }

    private static int methodCategory(String method) {
        String m = method.toLowerCase(Locale.ROOT);
        if (m.contains("grass") || m.contains("terrain")) return 1;
        if (m.contains("flower")) return 2;
        if (m.contains("surf") || m.contains("rod")) return 3;
        return 4;
    }

    private void showRouteBrowserDialog() {
        LinearLayout box = new LinearLayout(activity);
        box.setOrientation(LinearLayout.VERTICAL);
        box.setBackground(PokeZTheme.glassPanel(activity, 0xf6132544, 0xfa091426, 0x9938bdf8, 1, 14));
        box.setPadding(dp(18), dp(14), dp(18), dp(14));

        TextView titleTv = new TextView(activity);
        titleTv.setText("Browse Kalos Wild Routes (" + allZones.size() + ")");
        titleTv.setTextColor(0xffffffff);
        PokeZTheme.applyFont(activity, titleTv, 15.5f, true);
        PokeZTheme.applyTextShadow(activity, titleTv);
        titleTv.setPadding(0, 0, 0, dp(8));
        box.addView(titleTv);

        EditText qBox = new EditText(activity);
        qBox.setHint("Filter Kalos route or Pokémon name...");
        qBox.setTextColor(0xfff1f5f9);
        qBox.setHintTextColor(0xff94a3b8);
        PokeZTheme.applyFont(activity, qBox, 13f, false);
        qBox.setBackground(PokeZTheme.glassPanel(activity, 0xff0b1628, 0xff091220, 0x6660a5fa, 1, 9));
        qBox.setPadding(dp(12), dp(8), dp(12), dp(8));
        qBox.setSingleLine(true);
        qBox.setFocusable(true);
        qBox.setFocusableInTouchMode(true);
        box.addView(qBox);

        ScrollView listScroll = new ScrollView(activity);
        LinearLayout listCol = new LinearLayout(activity);
        listCol.setOrientation(LinearLayout.VERTICAL);
        listScroll.addView(listCol);
        LinearLayout.LayoutParams slp = new LinearLayout.LayoutParams(-1, dp(320));
        slp.topMargin = dp(8);
        box.addView(listScroll, slp);

        final android.app.Dialog[] dlgRef = new android.app.Dialog[1];
        Runnable rebuild = () -> {
            listCol.removeAllViews();
            String q = qBox.getText().toString().trim().toLowerCase(Locale.ROOT);
            int liveZ = gameRunning ? nativeLiveZoneId() : -1;
            if (liveZ >= 0 && q.isEmpty()) {
                Button liveBtn = new Button(activity);
                liveBtn.setText("● Current Live Location: " + resolveZoneName(liveZ));
                liveBtn.setAllCaps(false);
                liveBtn.setBackground(p.button(Palette.PRIMARY));
                liveBtn.setTextColor(p.label(p.accent));
                liveBtn.setOnClickListener(v -> {
                    radarBrowseZoneId = -1;
                    radarMethodFilter = 0;
                    if (dlgRef[0] != null) dlgRef[0].dismiss();
                    renderTab();
                });
                listCol.addView(liveBtn);
            }
            for (JSONObject z : allZones) {
                int zid = z.optInt("id");
                String loc = z.optString("loc", "Zone #" + zid);
                JSONArray slots = z.optJSONArray("slots");
                boolean matchLoc = q.isEmpty() || loc.toLowerCase(Locale.ROOT).contains(q);
                boolean matchMon = false;
                if (!matchLoc && slots != null) {
                    for (int i = 0; i < slots.length(); i++) {
                        JSONObject sl = slots.optJSONObject(i);
                        if (sl == null) continue;
                        JSONObject spObj = speciesById.get(sl.optInt("sp"));
                        if (spObj != null && spObj.optString("name", "").toLowerCase(Locale.ROOT).contains(q)) {
                            matchMon = true;
                            break;
                        }
                    }
                }
                if (!matchLoc && !matchMon) continue;

                int nEntries = slots != null ? slots.length() : 0;
                Button b = new Button(activity);
                b.setText(loc + "  ·  " + nEntries + " encounters");
                b.setAllCaps(false);
                b.setGravity(Gravity.START | Gravity.CENTER_VERTICAL);
                b.setStateListAnimator(null);
                b.setMinimumHeight(dp(40));
                b.setPadding(dp(12), dp(8), dp(12), dp(8));
                b.setBackground(PokeZTheme.glossButton(activity, 0xff1e3a5f, 0xff132743, 0x6638bdf8, 9));
                b.setTextColor(0xfff1f5f9);
                PokeZTheme.applyFont(activity, b, 13f, false);
                PokeZTheme.makeInteractive(b);
                b.setOnClickListener(v -> {
                    radarBrowseZoneId = zid;
                    radarMethodFilter = 0;
                    if (dlgRef[0] != null) dlgRef[0].dismiss();
                    renderTab();
                });
                LinearLayout.LayoutParams blp = new LinearLayout.LayoutParams(-1, -2);
                blp.bottomMargin = dp(5);
                listCol.addView(b, blp);
            }
            PokeZTheme.applyTreeFont(activity, listCol);
            PokeZTheme.makeClickablesInteractive(listCol);
        };
        qBox.addTextChangedListener(new TextWatcher() {
            public void beforeTextChanged(CharSequence s, int start, int count, int after) {}
            public void onTextChanged(CharSequence s, int start, int before, int count) { rebuild.run(); }
            public void afterTextChanged(Editable s) {}
        });
        rebuild.run();

        Button closeBtn = new Button(activity);
        closeBtn.setText("Close");
        closeBtn.setAllCaps(false);
        closeBtn.setStateListAnimator(null);
        closeBtn.setTextColor(0xffffffff);
        PokeZTheme.applyFont(activity, closeBtn, 13f, true);
        PokeZTheme.applyTextShadow(activity, closeBtn);
        closeBtn.setMinimumHeight(dp(40));
        closeBtn.setBackground(PokeZTheme.glossButton(activity, 0xff1e3a5f, 0xff11233b, 0xff4b7cb0, 9));
        PokeZTheme.makeInteractive(closeBtn);
        closeBtn.setOnClickListener(v -> {
            if (dlgRef[0] != null) dlgRef[0].dismiss();
        });
        LinearLayout.LayoutParams clp = new LinearLayout.LayoutParams(-1, -2);
        clp.topMargin = dp(10);
        box.addView(closeBtn, clp);

        android.app.Dialog d = new android.app.Dialog(activity);
        d.requestWindowFeature(android.view.Window.FEATURE_NO_TITLE);
        d.setContentView(box);
        dlgRef[0] = d;
        d.show();
        if (d.getWindow() != null) {
            d.getWindow().setBackgroundDrawable(new android.graphics.drawable.ColorDrawable(0));
            int dlgW = Math.min(dp(500), (int) (activity.getResources().getDisplayMetrics().widthPixels * 0.86f));
            d.getWindow().setLayout(dlgW, android.view.ViewGroup.LayoutParams.WRAP_CONTENT);
        }
        PokeZTheme.animateDialogEnter(box);
    }

    private String resolveZoneName(int zoneId) {
        if (zoneId >= 0 && zoneId < allZoneNames.size()) {
            String n = allZoneNames.get(zoneId);
            if (n != null && !n.isEmpty()) return n;
        }
        JSONObject z = zoneById.get(zoneId);
        if (z != null) {
            String n = z.optString("loc", "");
            if (!n.isEmpty()) return n;
        }
        return "Kalos Zone #" + zoneId;
    }

    // =========================================================================
    // TAB 2: NATIONAL POKÉDEX (03 | COMPANION — NATIONAL POKÉDEX)
    // =========================================================================
    private void renderDexTab() {
        if (dexLoading) {
            bodyHost.addView(label("Reading ROM Pokédex cache...", 14, 0xffcbd5e1, false));
            return;
        }
        dexPanel.renderInto(bodyHost, isWideFold());
    }

    // =========================================================================
    // TAB 3: GAMEPLAY OPTIONS / QOL TOGGLES (04 | COMPANION + STANDALONE MODAL)
    // =========================================================================
    private void openStandaloneGameplayOptions(
            Runnable onPickSaveFolder, Runnable onResetSaveFolder, Runnable onDismiss) {
        android.util.DisplayMetrics dm = activity.getResources().getDisplayMetrics();
        int maxW = Math.min(dp(920), Math.round(dm.widthPixels * 0.94f));
        int maxH = Math.round(dm.heightPixels * 0.92f);

        FrameLayout scrim = new FrameLayout(activity);
        scrim.setBackgroundColor(0xb0040a14);

        LinearLayout modal = new LinearLayout(activity);
        modal.setOrientation(LinearLayout.VERTICAL);
        modal.setBackground(PokeZTheme.settingsModalBg(activity));
        modal.setPadding(dp(18), dp(14), dp(18), dp(14));

        LinearLayout header = new LinearLayout(activity);
        header.setOrientation(LinearLayout.HORIZONTAL);
        header.setGravity(Gravity.CENTER_VERTICAL);
        header.setPadding(0, 0, 0, dp(10));

        header.addView(PokeZTheme.settingsGearBadgeView(activity, 34));

        LinearLayout hdrText = new LinearLayout(activity);
        hdrText.setOrientation(LinearLayout.VERTICAL);
        TextView hdrTitle = label("GAMEPLAY OPTIONS / QOL", 16.5f, 0xffffffff, true);
        hdrText.addView(hdrTitle);
        TextView hdrSub = label(
                "Touch controls, movement, progression & Sun/Moon 3D enhancements · Changes save immediately",
                11.5f, 0xff93c5fd, false);
        hdrText.addView(hdrSub);
        LinearLayout.LayoutParams htlp = new LinearLayout.LayoutParams(0, -2, 1f);
        htlp.setMarginStart(dp(12));
        header.addView(hdrText, htlp);

        final android.app.Dialog[] dlgHolder = new android.app.Dialog[1];
        TextView closeBtn = new TextView(activity);
        closeBtn.setText("✕ Close");
        closeBtn.setTextColor(0xffffffff);
        closeBtn.setTextSize(12.5f);
        closeBtn.setTypeface(Typeface.DEFAULT_BOLD);
        closeBtn.setPadding(dp(14), dp(8), dp(14), dp(8));
        closeBtn.setBackground(PokeZTheme.glossButton(activity, 0xff1e3a5f, 0xff11233b, 0xff4b7cb0, 9));
        closeBtn.setOnClickListener(v -> {
            PokeZSfx.playCancel();
            if (dlgHolder[0] != null) dlgHolder[0].dismiss();
        });
        LinearLayout.LayoutParams clp = new LinearLayout.LayoutParams(-2, -2);
        clp.setMarginStart(dp(10));
        header.addView(closeBtn, clp);
        modal.addView(header);

        ScrollView scroll = new ScrollView(activity);
        scroll.setVerticalScrollBarEnabled(true);
        scroll.setFillViewport(true);
        LinearLayout scrollHost = new LinearLayout(activity);
        scrollHost.setOrientation(LinearLayout.VERTICAL);
        scrollHost.setPadding(0, dp(2), dp(2), dp(6));
        scroll.addView(scrollHost);
        modal.addView(scroll, new LinearLayout.LayoutParams(-1, 0, 1f));

        FrameLayout.LayoutParams mlp = new FrameLayout.LayoutParams(maxW, maxH, Gravity.CENTER);
        scrim.addView(modal, mlp);

        Runnable rebuild = () -> {
            int y = scroll.getScrollY();
            scrollHost.removeAllViews();
            populateGameplayOptions(scrollHost, onPickSaveFolder, onResetSaveFolder);
            PokeZTheme.applyTreeFont(activity, scrollHost);
            PokeZTheme.makeClickablesInteractive(scrollHost);
            scroll.post(() -> scroll.scrollTo(0, y));
        };
        rebuild.run();

        android.app.Dialog dialog = PokeZTheme.createFullscreenDialog(activity, scrim, 0x99040a14);
        dlgHolder[0] = dialog;
        sStandaloneRefresh = rebuild;
        PokeZFashionDialog.setOnSmImportCompleted(rebuild);
        dialog.setOnDismissListener(d -> {
            sStandaloneRefresh = null;
            PokeZFashionDialog.setOnSmImportCompleted(null);
            if (onDismiss != null) onDismiss.run();
        });
        dialog.setOnKeyListener((d, code, event) -> {
            if ((code == KeyEvent.KEYCODE_BUTTON_B || code == KeyEvent.KEYCODE_BACK)
                    && event.getAction() == KeyEvent.ACTION_UP) {
                d.dismiss();
                return true;
            }
            return false;
        });
        dialog.show();
        PokeZTheme.applyFullscreenWindow(dialog.getWindow(), 0x99040a14);
        PokeZTheme.applyTreeFont(activity, modal);
        PokeZTheme.makeClickablesInteractive(modal);
        PokeZTheme.animateDialogEnter(modal);
    }

    private void renderGameplayOptionsTab() {
        // Top Banner Summary Card
        LinearLayout topBanner = qolSectionCard(
                "Gameplay Options / QoL Toggles",
                "Touch controls, movement, progression, and Sun/Moon 3D enhancements. Changes save immediately.",
                0);
        bodyHost.addView(topBanner);
        populateGameplayOptions(
                bodyHost,
                () -> SaveManager.launchFolderPicker(activity, titleId, gameRunning, null),
                () -> Toast.makeText(activity, "External save folder reset to default", Toast.LENGTH_SHORT).show());
    }

    private void populateGameplayOptions(
            LinearLayout host, Runnable onPickSaveFolder, Runnable onResetSaveFolder) {
        final PokeZConfig cfg = PokeZConfig.load(activity);
        boolean wide = isWideFold();

        // 1. Virtual Controller & Speed Card
        LinearLayout ctrlCard = qolSectionCard(
                "Virtual Controller & Speed",
                "On-screen controls and emulation fast-forward.",
                8);
        qolSwitchRow(ctrlCard, "Show Virtual Controller", "Display touch buttons & sticks over the screen",
                cfg.touchVisible, true, v -> { cfg.touchVisible = v; saveQolConfig(cfg); });
        qolSliderRow(ctrlCard, "Controller Scale", 70, 140, cfg.touchScale, "%",
                val -> { cfg.touchScale = val; saveQolConfig(cfg); });
        qolSliderRow(ctrlCard, "Controller Opacity", 20, 100, cfg.touchOpacity, "%",
                val -> { cfg.touchOpacity = val; saveQolConfig(cfg); });
        qolPillGroup(ctrlCard, "Fast Forward", PokeZConfig.FF_SPEED_NAMES, cfg.fastForwardSpeed, true, idx -> {
            cfg.fastForwardSpeed = idx;
            saveQolConfig(cfg);
        });
        qolSwitchRow(ctrlCard, "Fast-Forward Frame-Skip", "Skip 3D rendering on dropped fast-forward frames so Horde battles still speed up",
                cfg.fastForwardFrameSkip, true, v -> { cfg.fastForwardFrameSkip = v; saveQolConfig(cfg); });
        qolPillGroup(ctrlCard, "3DS CPU Clock Boost", PokeZConfig.CPU_CLOCK_NAMES, cfg.cpuClockMode, true, idx -> {
            cfg.cpuClockMode = idx;
            saveQolConfig(cfg);
        });
        qolSwitchRow(ctrlCard, "Auto-Hide Touch Controls in Battles", "Hide virtual controller while in Pokémon battles",
                cfg.battleAutoHide, true, v -> { cfg.battleAutoHide = v; saveQolConfig(cfg); });

        // 2. Core Gameplay & Exploration QoL Card
        LinearLayout qolCard = qolSectionCard(
                "Gameplay & Exploration QoL",
                "RomFS patches (Trade Evo Fixes, Catch 'Em All, 3D Skateboard) apply after restarting the game.",
                8);
        qolSwitchRow(qolCard, "Trade Evolution Fixes", "Evolve trade Pokémon offline (Restart game to apply)",
                cfg.tradeEvoFixes, true, v -> { cfg.tradeEvoFixes = v; saveQolConfig(cfg); });
        qolSwitchRow(qolCard, "Gotta Catch 'Em All", "Unlock both X/Y exclusives, starters, Safari Pokémon & mythicals (Restart to apply)",
                cfg.catchEmAll, true, v -> { cfg.catchEmAll = v; saveQolConfig(cfg); });
        LinearLayout extraCatchRow = new LinearLayout(activity);
        extraCatchRow.setOrientation(LinearLayout.HORIZONTAL);
        LinearLayout.LayoutParams extraLp = new LinearLayout.LayoutParams(-1, -2);
        extraLp.topMargin = dp(6);
        Button megaBtn = new Button(activity);
        megaBtn.setText("Claim Mega Stones…");
        megaBtn.setAllCaps(false);
        megaBtn.setTextSize(12.5f);
        megaBtn.setTypeface(Typeface.DEFAULT_BOLD);
        megaBtn.setTextColor(0xffffffff);
        megaBtn.setMinimumHeight(dp(40));
        megaBtn.setBackground(PokeZTheme.glossButton(activity, 0xff2563eb, 0xff1d4ed8, 0xff60a5fa, 9));
        megaBtn.setOnClickListener(v -> showClaimMegaStonesDialog());
        extraCatchRow.addView(megaBtn, new LinearLayout.LayoutParams(0, -2, 1f));
        Button fsBtn = new Button(activity);
        fsBtn.setText("Unlock Friend Safari");
        fsBtn.setAllCaps(false);
        fsBtn.setTextSize(12.5f);
        fsBtn.setTypeface(Typeface.DEFAULT_BOLD);
        fsBtn.setTextColor(0xffffffff);
        fsBtn.setMinimumHeight(dp(40));
        fsBtn.setBackground(PokeZTheme.glossButton(activity, 0xff0f766e, 0xff115e59, 0xff2dd4bf, 9));
        fsBtn.setOnClickListener(v -> unlockFriendSafariFromCompanion());
        LinearLayout.LayoutParams fsLp = new LinearLayout.LayoutParams(0, -2, 1f);
        fsLp.setMarginStart(dp(8));
        extraCatchRow.addView(fsBtn, fsLp);
        qolCard.addView(extraCatchRow, extraLp);
        qolSwitchRow(qolCard, "HM Freedom", "Use Field Moves quickly without occupying move slots (Live)",
                cfg.hmFreedom, true, v -> { cfg.hmFreedom = v; saveQolConfig(cfg); });
        qolSwitchRow(qolCard, "Fly Anywhere", "Fly to destinations anytime from your Bag / Town Map (Live)",
                cfg.flyAnywhere, true, v -> { cfg.flyAnywhere = v; saveQolConfig(cfg); });
        qolSwitchRow(qolCard, "HD No Outlines", "Remove thick black 3D cel-shading outlines (Live)",
                cfg.noOutlines, true, v -> { cfg.noOutlines = v; saveQolConfig(cfg); });
        qolSwitchRow(qolCard, "Turbo Movement / Fast Skates", "2× walking, running, and roller skate speed (Live)",
                cfg.fastMovement, true, v -> { cfg.fastMovement = v; saveQolConfig(cfg); });
        final LinearLayout[] sk8CustomizerHolder = {null};
        qolSwitchRow(qolCard, "3D Skateboard", "Replaces Bicycle & cycling text with a Skateboard (Restart to apply)",
                cfg.skateboardMode, true, v -> {
                    cfg.skateboardMode = v;
                    saveQolConfig(cfg);
                    if (sk8CustomizerHolder[0] != null) {
                        sk8CustomizerHolder[0].setAlpha(v ? 1f : 0.45f);
                    }
                });
        LinearLayout sk8Customizer = buildSkateboardCustomizerCard(cfg);
        sk8CustomizerHolder[0] = sk8Customizer;
        qolCard.addView(sk8Customizer);
        if (gameRunning) {
            Button cheatBtn = new Button(activity);
            cheatBtn.setText("Give Skateboard Now (Test Cheat)");
            cheatBtn.setAllCaps(false);
            cheatBtn.setTextSize(12.5f);
            cheatBtn.setTypeface(Typeface.DEFAULT_BOLD);
            cheatBtn.setTextColor(0xffffffff);
            cheatBtn.setMinimumHeight(dp(40));
            cheatBtn.setBackground(PokeZTheme.glossButton(activity, 0xff854d0e, 0xff713f12, 0xfffacc15, 9));
            cheatBtn.setOnClickListener(v -> {
                PokeZFashionDialog.nativeGrantSkateboardLive();
                Toast.makeText(activity,
                        "Skateboard granted & registered to Y! Press Y outdoors or use it from Bag → Key Items.",
                        Toast.LENGTH_LONG).show();
            });
            LinearLayout.LayoutParams skLp = new LinearLayout.LayoutParams(-1, -2);
            skLp.topMargin = dp(8);
            qolCard.addView(cheatBtn, skLp);
        }

        // 3. Trainer & Wardrobe Customization Card
        LinearLayout trainerCard = qolSectionCard(
                "Trainer & Wardrobe",
                "Customize appearance presets and Trainer Card display.",
                8);
        qolSwitchRow(trainerCard, "Grayscale Custom Boy (3D Beanie & Hoodie)",
                "Apply custom forest-green beanie & charcoal hoodie textures (Restart to apply)",
                cfg.grayscaleCustomBoy, true, v -> { cfg.grayscaleCustomBoy = v; saveQolConfig(cfg); });
        qolSwitchRow(trainerCard, "Unlock All Wardrobe Clothes",
                gameRunning
                        ? "Unlock all Kalos Boutique items in your save on next game launch"
                        : "Unlock all Kalos Boutique items in your save file now",
                cfg.unlockAllClothes, true, v -> {
                    cfg.unlockAllClothes = v;
                    saveQolConfig(cfg);
                    if (v && !gameRunning) {
                        unlockBoutiqueClothesFromCompanion();
                    }
                });
        qolSwitchRow(trainerCard, "Custom Trainer Card Portrait",
                "On: Custom artwork · Off: 3D full-body player model",
                cfg.customTrainerPortrait, true, v -> { cfg.customTrainerPortrait = v; saveQolConfig(cfg); });

        // 4. 3D Following & Overworld Pokémon (Requires Sun/Moon or USUM ROM)
        boolean smImported = false;
        String smStatus = "Sun/Moon ROM Pack: Not imported yet";
        try {
            JSONObject smObj = new JSONObject(
                    PokeZFashionDialog.nativeSmWalkPackStatusJson(activity.getFilesDir().getAbsolutePath()));
            smImported = smObj.optBoolean("imported", false);
            smStatus = smObj.optString("status", smStatus);
        } catch (Exception ignored) {
        }

        LinearLayout smCard = qolSectionCard(
                "3D Following & Overworld Pokémon",
                smImported
                        ? "Sun/Moon Walk/Run models active — toggles apply live."
                        : "Import a decrypted Sun, Moon, Ultra Sun, or Ultra Moon ROM (or a/0/9/4) below to unlock these options.",
                8);
        qolSwitchRow(smCard, "3D Following Pokémon",
                smImported ? "Render your lead party Pokémon following behind you (Live)" : "Requires imported Sun/Moon ROM",
                smImported && cfg.followingPokemon, smImported,
                v -> { cfg.followingPokemon = v; saveQolConfig(cfg); });
        qolSwitchRow(smCard, "3D Overworld Pokémon",
                smImported ? "Spawn roaming wild 3D Pokémon across Kalos routes (Live)" : "Requires imported Sun/Moon ROM",
                smImported && cfg.overworldWilds, smImported,
                v -> { cfg.overworldWilds = v; saveQolConfig(cfg); });

        String[] densityShort = {"1", "2", "3", "4", "5", "6"};
        int densityIdx = Math.max(0, Math.min(5, cfg.overworldWildDensity - 1));
        qolPillGroup(smCard,
                "Overworld Wild Spawn Density · " + PokeZConfig.WILD_DENSITY_NAMES[densityIdx],
                densityShort, densityIdx, smImported, idx -> {
                    cfg.overworldWildDensity = idx + 1;
                    saveQolConfig(cfg);
                });

        TextView smStatusTv = label(smStatus, 11.5f, smImported ? KALOS_GOLD : 0xff94a3b8, smImported);
        smStatusTv.setPadding(0, dp(8), 0, dp(6));
        smCard.addView(smStatusTv);

        Button smImportBtn = new Button(activity);
        smImportBtn.setText(smImported ? "Re-import Sun/Moon / USUM ROM…" : "Import Sun/Moon / USUM ROM…");
        smImportBtn.setAllCaps(false);
        smImportBtn.setTextSize(13.5f);
        smImportBtn.setTypeface(Typeface.DEFAULT_BOLD);
        smImportBtn.setTextColor(0xffffffff);
        smImportBtn.setMinimumHeight(dp(44));
        smImportBtn.setBackground(PokeZTheme.glossButton(activity, 0xff2563eb, 0xff1d4ed8, 0xff60a5fa, 10));
        smImportBtn.setOnClickListener(v -> {
            Intent pick = new Intent(Intent.ACTION_OPEN_DOCUMENT)
                    .setType("*/*")
                    .addCategory(Intent.CATEGORY_OPENABLE);
            activity.startActivityForResult(pick, PokeZFashionDialog.REQ_SM_WALK_PACK);
        });
        LinearLayout.LayoutParams smBtnLp = new LinearLayout.LayoutParams(-1, -2);
        smBtnLp.topMargin = dp(4);
        smCard.addView(smImportBtn, smBtnLp);

        // 5. Challenge, Encounters & World Card
        LinearLayout challengeCard = qolSectionCard(
                "Challenge, Encounters & World",
                "Level caps, encounters, shiny odds, Repel automation, and live Kalos clock.",
                8);
        qolSwitchRow(challengeCard, "Hard Badge Level Caps", "Enforce Kalos Gym Ace level caps (Live)",
                cfg.hardLevelCap, true, v -> { cfg.hardLevelCap = v; saveQolConfig(cfg); });
        String[] expShareShort = {"Vanilla", "Always On", "Always Off"};
        qolPillGroup(challengeCard, "Modern Exp. Share", expShareShort, cfg.expShareMode, true, idx -> {
            cfg.expShareMode = idx;
            saveQolConfig(cfg);
        });
        TextView expHint = label(
                "Vanilla follows the Key Item (unlocked after Gym 1) · Always On grants party-wide 100%/50% EXP from the start (Live)",
                11f, 0xff94a3b8, false);
        expHint.setPadding(0, 0, 0, dp(4));
        challengeCard.addView(expHint);
        qolSwitchRow(challengeCard, "No Random Encounters", "Disable invisible grass, cave, and surf battles (3D Overworld Pokémon still battle on contact)",
                cfg.noRandomEncounters, true, v -> { cfg.noRandomEncounters = v; saveQolConfig(cfg); });
        qolSwitchRow(challengeCard, "Always-Bite Fishing", "Guarantee a Pokémon bite on every fishing cast (Live)",
                cfg.alwaysBiteFishing, true, v -> { cfg.alwaysBiteFishing = v; saveQolConfig(cfg); });
        qolSwitchRow(challengeCard, "Remove Shiny Locks", "Allow legendaries and gift Pokémon to shine (Live)",
                cfg.disableShinyLock, true, v -> { cfg.disableShinyLock = v; saveQolConfig(cfg); });

        qolChoiceRow(challengeCard, "Shiny Odds Multiplier", PokeZConfig.SHINY_ODDS_NAMES[cfg.shinyOddsMode], valTv -> {
            AlertDialog list = new AlertDialog.Builder(activity, p.dialogTheme())
                    .setTitle("Shiny Odds Multiplier")
                    .setSingleChoiceItems(PokeZConfig.SHINY_ODDS_NAMES, cfg.shinyOddsMode, (d, which) -> {
                        cfg.shinyOddsMode = which;
                        saveQolConfig(cfg);
                        valTv.setText(PokeZConfig.SHINY_ODDS_NAMES[which] + " ▾");
                        d.dismiss();
                    })
                    .setNegativeButton("Cancel", null)
                    .create();
            list.show();
            p.dialog(list, false);
        });

        String[] repelShort = {"Off", "Quick Prompt", "Auto-Renew"};
        qolPillGroup(challengeCard, "Repel Helper", repelShort, cfg.repelMode, true, idx -> {
            cfg.repelMode = idx;
            saveQolConfig(cfg);
        });

        qolChoiceRow(challengeCard, "Live RTC Clock Override", PokeZConfig.CLOCK_NAMES[cfg.clockOverride], valTv -> {
            AlertDialog list = new AlertDialog.Builder(activity, p.dialogTheme())
                    .setTitle("Live RTC Clock Override")
                    .setSingleChoiceItems(PokeZConfig.CLOCK_NAMES, cfg.clockOverride, (d, which) -> {
                        cfg.clockOverride = which;
                        saveQolConfig(cfg);
                        valTv.setText(PokeZConfig.CLOCK_NAMES[which] + " ▾");
                        d.dismiss();
                    })
                    .setNegativeButton("Cancel", null)
                    .create();
            list.show();
            p.dialog(list, false);
        });

        LinearLayout extSaveCard = null;
        if (onPickSaveFolder != null) {
            boolean hasFolder = cfg.externalSaveUri != null && !cfg.externalSaveUri.isEmpty();
            extSaveCard = qolSectionCard(
                    "Save Location Folder (PKForge)",
                    "Sync raw 415 KB Gen 6 main saves automatically with a public folder.",
                    8);
            String curLabel = hasFolder
                    ? "Active: " + SaveManager.describeSyncedPath(activity, titleId)
                    : "Not set — using private internal storage";
            TextView curTv = label(curLabel, 12f,
                    hasFolder ? 0xff86efac : 0xffcbd5e1, false);
            curTv.setPadding(0, dp(4), 0, dp(8));
            extSaveCard.addView(curTv);

            LinearLayout btnRow = new LinearLayout(activity);
            btnRow.setOrientation(LinearLayout.HORIZONTAL);
            Button pickBtn = new Button(activity);
            pickBtn.setText(hasFolder ? "Change Folder…" : "Choose Folder…");
            pickBtn.setAllCaps(false);
            pickBtn.setTextSize(13f);
            pickBtn.setTypeface(Typeface.DEFAULT_BOLD);
            pickBtn.setTextColor(0xffffffff);
            pickBtn.setMinimumHeight(dp(42));
            pickBtn.setBackground(PokeZTheme.glossButton(activity, 0xff2563eb, 0xff1d4ed8, 0xff60a5fa, 9));
            pickBtn.setOnClickListener(v -> onPickSaveFolder.run());
            btnRow.addView(pickBtn, new LinearLayout.LayoutParams(0, -2, 1f));

            if (hasFolder) {
                Button manageBtn = new Button(activity);
                manageBtn.setText("Sync / Options");
                manageBtn.setAllCaps(false);
                manageBtn.setTextSize(12.5f);
                manageBtn.setTypeface(Typeface.DEFAULT_BOLD);
                manageBtn.setTextColor(0xffffffff);
                manageBtn.setMinimumHeight(dp(42));
                manageBtn.setBackground(PokeZTheme.glossButton(activity, 0xff1e3a5f, 0xff11233b, 0xff4b7cb0, 9));
                manageBtn.setOnClickListener(v -> SaveManager.showSaveLocationDialog(
                        activity, p, titleId, gameRunning, PokeZCompanion::refreshSaveFolderUi));
                LinearLayout.LayoutParams mlp = new LinearLayout.LayoutParams(-2, -2);
                mlp.setMarginStart(dp(8));
                btnRow.addView(manageBtn, mlp);
            }

            if (onResetSaveFolder != null && hasFolder) {
                Button resetBtn = new Button(activity);
                resetBtn.setText("Reset");
                resetBtn.setAllCaps(false);
                resetBtn.setTextSize(12.5f);
                resetBtn.setTextColor(0xffe2e8f0);
                resetBtn.setMinimumHeight(dp(42));
                resetBtn.setBackground(PokeZTheme.glassPanel(activity, 0xff182c4e, 0xff0f1e36, 0xff3b5b92, 1, 9));
                resetBtn.setOnClickListener(v -> {
                    SaveManager.resetExternalFolder(activity, titleId, onResetSaveFolder);
                    curTv.setText("Not set — using private internal storage");
                    curTv.setTextColor(0xffcbd5e1);
                });
                LinearLayout.LayoutParams rlp = new LinearLayout.LayoutParams(-2, -2);
                rlp.setMarginStart(dp(8));
                btnRow.addView(resetBtn, rlp);
            }
            extSaveCard.addView(btnRow);
        }

        LinearLayout toolsCard = qolSectionCard(
                "Diagnostics & Tools",
                "Sync imported Gen 5 PC Box Pokémon to the native Pokédex or export Hook verification progress.",
                8);
        LinearLayout toolsBtnRow = new LinearLayout(activity);
        toolsBtnRow.setOrientation(LinearLayout.HORIZONTAL);
        toolsBtnRow.setPadding(0, dp(6), 0, 0);

        Button syncDexBtn = new Button(activity);
        syncDexBtn.setText("Sync PC → Pokédex");
        syncDexBtn.setAllCaps(false);
        syncDexBtn.setTextSize(12.5f);
        syncDexBtn.setTypeface(Typeface.DEFAULT_BOLD);
        syncDexBtn.setTextColor(0xffffffff);
        syncDexBtn.setMinimumHeight(dp(42));
        syncDexBtn.setBackground(PokeZTheme.glossButton(activity, 0xff16a34a, 0xff15803d, 0xff86efac, 9));
        syncDexBtn.setOnClickListener(v -> syncPcToPokedexFromCompanion());
        toolsBtnRow.addView(syncDexBtn, new LinearLayout.LayoutParams(0, -2, 1f));

        Button hookTrackerBtn = new Button(activity);
        hookTrackerBtn.setText("Hook Test Tracker…");
        hookTrackerBtn.setAllCaps(false);
        hookTrackerBtn.setTextSize(12.5f);
        hookTrackerBtn.setTypeface(Typeface.DEFAULT_BOLD);
        hookTrackerBtn.setTextColor(0xffffffff);
        hookTrackerBtn.setMinimumHeight(dp(42));
        hookTrackerBtn.setBackground(PokeZTheme.glossButton(activity, 0xff2563eb, 0xff1d4ed8, 0xff93c5fd, 9));
        hookTrackerBtn.setOnClickListener(v -> PokeZHookTrackerDialog.show(activity, p));
        LinearLayout.LayoutParams hlp = new LinearLayout.LayoutParams(0, -2, 1f);
        hlp.setMarginStart(dp(8));
        toolsBtnRow.addView(hookTrackerBtn, hlp);
        toolsCard.addView(toolsBtnRow);

        if (wide) {
            LinearLayout twoCol = new LinearLayout(activity);
            twoCol.setOrientation(LinearLayout.HORIZONTAL);

            LinearLayout leftCol = new LinearLayout(activity);
            leftCol.setOrientation(LinearLayout.VERTICAL);
            leftCol.addView(ctrlCard);
            leftCol.addView(qolCard);
            leftCol.addView(trainerCard);
            twoCol.addView(leftCol, new LinearLayout.LayoutParams(0, -2, 1f));

            LinearLayout rightCol = new LinearLayout(activity);
            rightCol.setOrientation(LinearLayout.VERTICAL);
            rightCol.addView(smCard);
            rightCol.addView(challengeCard);
            if (extSaveCard != null) rightCol.addView(extSaveCard);
            rightCol.addView(toolsCard);
            LinearLayout.LayoutParams rclp = new LinearLayout.LayoutParams(0, -2, 1f);
            rclp.setMarginStart(dp(10));
            twoCol.addView(rightCol, rclp);

            host.addView(twoCol);
        } else {
            host.addView(ctrlCard);
            host.addView(smCard);
            host.addView(qolCard);
            host.addView(trainerCard);
            host.addView(challengeCard);
            if (extSaveCard != null) host.addView(extSaveCard);
            host.addView(toolsCard);
        }
    }

    private void syncPcToPokedexFromCompanion() {
        if (gameRunning) {
            nativeSyncPcToPokedexLive();
            Toast.makeText(activity,
                    "Syncing Party & PC Boxes to live Pokédex…",
                    Toast.LENGTH_SHORT).show();
            uiHandler.postDelayed(() -> new Thread(() -> {
                loadSaveSummarySync();
                uiHandler.post(() -> {
                    if (headerSub != null) updateHeaderSubtitle();
                });
            }, "pokez-sync-dex-refresh").start(), 350L);
            return;
        }
        new Thread(() -> {
            String msg;
            try (SaveArchive.Guard ignored = SaveArchive.lock(activity.getFilesDir(), titleId)) {
                SaveArchive.recover(activity.getFilesDir(), titleId);
                File main = SaveManager.findMainSaveFile(activity, titleId);
                if (!main.isFile()) throw new IllegalStateException("No main save found yet.");
                byte[] backup = SaveManager.readFileBytes(main);
                File safety = new File(activity.getFilesDir(), "savedata/" + titleId + "/backups/pre_dex_sync_main");
                SaveManager.writeFileAtomic(safety, backup, System.currentTimeMillis());

                String resRaw = nativeSyncPcToPokedexSave(main.getAbsolutePath());
                JSONObject res = new JSONObject(resRaw == null ? "{}" : resRaw);
                if (!res.optBoolean("ok", false)) {
                    throw new IllegalStateException(res.optString("error", "Pokédex sync failed"));
                }
                SaveManager.syncToExternal(activity, titleId);
                loadSaveSummarySync();
                msg = res.optString("message", "PC & Party synced to Pokédex!");
            } catch (Exception e) {
                msg = "Sync skipped: " + e.getMessage();
            }
            final String finalMsg = msg;
            uiHandler.post(() -> {
                if (headerSub != null) updateHeaderSubtitle();
                Toast.makeText(activity, finalMsg, Toast.LENGTH_LONG).show();
            });
        }, "pokez-qol-sync-dex").start();
    }

    private void saveQolConfig(PokeZConfig cfg) {
        try {
            cfg.save(activity);
            if (onConfigChanged != null) onConfigChanged.run();
        } catch (Exception e) {
            Toast.makeText(activity, e.getMessage(), Toast.LENGTH_LONG).show();
        }
    }

    private void unlockBoutiqueClothesFromCompanion() {
        new Thread(() -> {
            String msg;
            try (SaveArchive.Guard ignored = SaveArchive.lock(activity.getFilesDir(), titleId)) {
                SaveArchive.recover(activity.getFilesDir(), titleId);
                File main = SaveManager.findMainSaveFile(activity, titleId);
                if (!main.isFile()) throw new IllegalStateException("No main save found yet.");
                byte[] backup = SaveManager.readFileBytes(main);
                File safety = new File(activity.getFilesDir(), "savedata/" + titleId + "/backups/pre_wardrobe_main");
                SaveManager.writeFileAtomic(safety, backup, System.currentTimeMillis());

                String resRaw = PokeZFashionDialog.nativeUnlockBoutiqueClothes(main.getAbsolutePath());
                JSONObject res = new JSONObject(resRaw == null ? "{}" : resRaw);
                if (!res.optBoolean("ok", false)) {
                    throw new IllegalStateException(res.optString("error", "Unlock failed"));
                }
                SaveManager.syncToExternal(activity, titleId);
                msg = res.optString("message", "All Boutique clothes unlocked!");
            } catch (Exception e) {
                msg = "Unlock skipped: " + e.getMessage();
            }
            final String finalMsg = msg;
            uiHandler.post(() -> Toast.makeText(activity, finalMsg, Toast.LENGTH_LONG).show());
        }, "pokez-qol-unlock-clothes").start();
    }

    private void showClaimMegaStonesDialog() {
        String[] choices = {"Opposite-Version + Blazikenite", "All 28 Gen 6 Mega Stones"};
        AlertDialog dlg = new AlertDialog.Builder(activity, p.dialogTheme())
                .setTitle("Claim Missing Mega Stones")
                .setItems(choices, (d, which) -> {
                    boolean includeAll = which == 1;
                    if (gameRunning) {
                        nativeGrantMegaStonesLive(includeAll ? 2 : 1);
                        Toast.makeText(activity,
                                "Requested Mega Stones — check Bag -> Items!",
                                Toast.LENGTH_SHORT).show();
                    } else {
                        grantMegaStonesInSaveFromCompanion(includeAll);
                    }
                })
                .setNegativeButton("Cancel", null)
                .create();
        dlg.show();
        p.dialog(dlg, false);
    }

    private void grantMegaStonesInSaveFromCompanion(boolean includeAll) {
        new Thread(() -> {
            String msg;
            try (SaveArchive.Guard ignored = SaveArchive.lock(activity.getFilesDir(), titleId)) {
                SaveArchive.recover(activity.getFilesDir(), titleId);
                File main = SaveManager.findMainSaveFile(activity, titleId);
                if (!main.isFile()) throw new IllegalStateException("No main save found yet.");
                byte[] backup = SaveManager.readFileBytes(main);
                File safety = new File(activity.getFilesDir(), "savedata/" + titleId + "/backups/pre_mega_main");
                SaveManager.writeFileAtomic(safety, backup, System.currentTimeMillis());

                String resRaw = nativeGrantMegaStonesSave(main.getAbsolutePath(), includeAll);
                JSONObject res = new JSONObject(resRaw == null ? "{}" : resRaw);
                if (!res.optBoolean("ok", false)) {
                    throw new IllegalStateException(res.optString("error", "Mega Stone claim failed"));
                }
                SaveManager.syncToExternal(activity, titleId);
                msg = res.optString("message", "Mega Stones updated!");
            } catch (Exception e) {
                msg = "Claim skipped: " + e.getMessage();
            }
            final String finalMsg = msg;
            uiHandler.post(() -> Toast.makeText(activity, finalMsg, Toast.LENGTH_LONG).show());
        }, "pokez-qol-mega-stones").start();
    }

    private void unlockFriendSafariFromCompanion() {
        if (gameRunning) {
            Toast.makeText(activity,
                    "Quit to Title/Main Menu first so Friend Safari Block 45 writes cleanly to your main save.",
                    Toast.LENGTH_LONG).show();
            return;
        }
        new Thread(() -> {
            String msg;
            try (SaveArchive.Guard ignored = SaveArchive.lock(activity.getFilesDir(), titleId)) {
                SaveArchive.recover(activity.getFilesDir(), titleId);
                File main = SaveManager.findMainSaveFile(activity, titleId);
                if (!main.isFile()) throw new IllegalStateException("No main save found yet.");
                byte[] backup = SaveManager.readFileBytes(main);
                File safety = new File(activity.getFilesDir(), "savedata/" + titleId + "/backups/pre_safari_main");
                SaveManager.writeFileAtomic(safety, backup, System.currentTimeMillis());

                String resRaw = nativeUnlockFriendSafariSave(main.getAbsolutePath());
                JSONObject res = new JSONObject(resRaw == null ? "{}" : resRaw);
                if (!res.optBoolean("ok", false)) {
                    throw new IllegalStateException(res.optString("error", "Friend Safari unlock failed"));
                }
                SaveManager.syncToExternal(activity, titleId);
                msg = res.optString("message", "Offline Friend Safari unlocked!");
            } catch (Exception e) {
                msg = "Friend Safari unlock skipped: " + e.getMessage();
            }
            final String finalMsg = msg;
            uiHandler.post(() -> Toast.makeText(activity, finalMsg, Toast.LENGTH_LONG).show());
        }, "pokez-qol-friend-safari").start();
    }

    private LinearLayout darkGlassCard() {
        LinearLayout box = new LinearLayout(activity);
        box.setOrientation(LinearLayout.VERTICAL);
        box.setBackground(PokeZTheme.glassPanel(activity, 0xff112240, 0xff0c182d, 0xff2b4776, 1, 12));
        box.setPadding(dp(12), dp(10), dp(12), dp(10));
        LinearLayout.LayoutParams lp = new LinearLayout.LayoutParams(-1, -2);
        lp.setMargins(0, dp(6), 0, 0);
        box.setLayoutParams(lp);
        return box;
    }

    private LinearLayout qolSectionCard(String title, String subtitle, int topMarginDp) {
        LinearLayout box = new LinearLayout(activity);
        box.setOrientation(LinearLayout.VERTICAL);
        box.setBackground(PokeZTheme.glassPanel(activity, 0xff132544, 0xff0d1a33, 0xff2b4776, 1, 12));
        box.setPadding(dp(13), dp(11), dp(13), dp(11));
        LinearLayout.LayoutParams lp = new LinearLayout.LayoutParams(-1, -2);
        lp.setMargins(0, dp(topMarginDp), 0, 0);
        box.setLayoutParams(lp);

        box.addView(label(title, 15, 0xffffffff, true));
        if (subtitle != null && !subtitle.isEmpty()) {
            TextView subTv = label(subtitle, 11.5f, 0xffcbd5e1, false);
            subTv.setPadding(0, dp(2), 0, dp(4));
            box.addView(subTv);
        }
        return box;
    }

    private void qolSwitchRow(
            LinearLayout parent, String title, String subtitle, boolean checked, boolean enabled,
            java.util.function.Consumer<Boolean> onChanged) {
        LinearLayout row = new LinearLayout(activity);
        row.setOrientation(LinearLayout.HORIZONTAL);
        row.setGravity(Gravity.CENTER_VERTICAL);
        row.setBackground(PokeZTheme.glassPanel(activity, 0xff193058, 0xff122342, 0xff34548a, 1, 10));
        row.setPadding(dp(12), dp(9), dp(12), dp(9));
        LinearLayout.LayoutParams rlp = new LinearLayout.LayoutParams(-1, -2);
        rlp.topMargin = dp(6);
        row.setAlpha(enabled ? 1f : 0.45f);
        row.setEnabled(enabled);

        LinearLayout textCol = new LinearLayout(activity);
        textCol.setOrientation(LinearLayout.VERTICAL);
        textCol.addView(label(title, 13.5f, 0xffffffff, true));
        if (subtitle != null && !subtitle.isEmpty()) {
            TextView subTv = label(subtitle, 11f, enabled ? 0xffcbd5e1 : 0xff94a3b8, false);
            subTv.setPadding(0, dp(2), 0, 0);
            textCol.addView(subTv);
        }
        row.addView(textCol, new LinearLayout.LayoutParams(0, -2, 1f));

        Switch sw = new Switch(activity);
        sw.setChecked(checked);
        sw.setEnabled(enabled);
        PokeZTheme.styleKalosSwitch(activity, sw);
        if (!enabled) sw.setAlpha(0.45f);
        if (enabled) {
            sw.setOnCheckedChangeListener((b, isChecked) -> {
                PokeZSfx.playDecide2();
                onChanged.accept(isChecked);
            });
            row.setOnClickListener(v -> sw.toggle());
        }
        LinearLayout.LayoutParams swLp = new LinearLayout.LayoutParams(-2, -2);
        swLp.setMarginStart(dp(10));
        row.addView(sw, swLp);
        parent.addView(row, rlp);
    }

    private LinearLayout buildSkateboardCustomizerCard(PokeZConfig cfg) {
        LinearLayout card = new LinearLayout(activity);
        card.setOrientation(LinearLayout.VERTICAL);
        card.setBackground(PokeZTheme.glassPanel(activity, 0xff16294b, 0xff101f3a, 0xff34548a, 1, 10));
        card.setPadding(dp(12), dp(10), dp(12), dp(10));
        LinearLayout.LayoutParams clp = new LinearLayout.LayoutParams(-1, -2);
        clp.topMargin = dp(6);
        card.setLayoutParams(clp);
        card.setAlpha(cfg.skateboardMode ? 1f : 0.45f);

        LinearLayout hdrRow = new LinearLayout(activity);
        hdrRow.setOrientation(LinearLayout.HORIZONTAL);
        hdrRow.setGravity(Gravity.CENTER_VERTICAL);
        LinearLayout hdrText = new LinearLayout(activity);
        hdrText.setOrientation(LinearLayout.VERTICAL);
        hdrText.addView(label("Skateboard Board & Wheel Colors", 13.5f, 0xffffffff, true));
        TextView hintTv = label("Customize deck & wheels separately (Restart to apply)", 10.5f, 0xffcbd5e1, false);
        hintTv.setPadding(0, dp(2), 0, 0);
        hdrText.addView(hintTv);
        hdrRow.addView(hdrText, new LinearLayout.LayoutParams(0, -2, 1f));

        View preview = new View(activity) {
            private final Paint paint = new Paint(Paint.ANTI_ALIAS_FLAG);
            private final RectF rect = new RectF();

            @Override
            protected void onDraw(Canvas canvas) {
                super.onDraw(canvas);
                float w = getWidth();
                float h = getHeight();
                if (w <= 4f || h <= 4f) return;

                int boardCol = PokeZConfig.SKATEBOARD_BOARD_COLOR_ARGB[
                        Math.max(0, Math.min(9, cfg.skateboardBoardColor))];
                int wheelCol = PokeZConfig.SKATEBOARD_WHEEL_COLOR_ARGB[
                        Math.max(0, Math.min(9, cfg.skateboardWheelColor))];

                float deckW = w * 0.84f;
                float deckH = h * 0.44f;
                float cx = w * 0.5f;
                float cy = h * 0.5f;
                float dl = cx - deckW * 0.5f;
                float dr = cx + deckW * 0.5f;
                float dt = cy - deckH * 0.5f;
                float db = cy + deckH * 0.5f;

                // Wheels peeking past top & bottom rail at front/back trucks
                float wheelW = deckW * 0.14f;
                float wheelH = h * 0.17f;
                float[] truckX = {cx - deckW * 0.27f, cx + deckW * 0.27f};
                for (float tx : truckX) {
                    paint.setColor(0xff94a3b8);
                    canvas.drawRect(tx - dp(2), dt - wheelH * 0.7f, tx + dp(2), db + wheelH * 0.7f, paint);
                    for (float wy : new float[]{dt - wheelH * 0.85f, db - wheelH * 0.15f}) {
                        rect.set(tx - wheelW * 0.5f, wy, tx + wheelW * 0.5f, wy + wheelH);
                        paint.setColor(wheelCol);
                        canvas.drawRoundRect(rect, dp(3), dp(3), paint);
                        paint.setStyle(Paint.Style.STROKE);
                        paint.setStrokeWidth(dp(1));
                        paint.setColor(0xff1e293b);
                        canvas.drawRoundRect(rect, dp(3), dp(3), paint);
                        paint.setStyle(Paint.Style.FILL);
                    }
                }

                // Popsicle deck outline in chosen board color
                rect.set(dl, dt, dr, db);
                paint.setColor(boardCol);
                canvas.drawRoundRect(rect, deckH * 0.5f, deckH * 0.5f, paint);
                paint.setStyle(Paint.Style.STROKE);
                paint.setStrokeWidth(dp(1));
                paint.setColor(0x88ffffff);
                canvas.drawRoundRect(rect, deckH * 0.5f, deckH * 0.5f, paint);
                paint.setStyle(Paint.Style.FILL);

                // Inner charcoal grip pad + nose racing stripe + bolts
                float inset = dp(2.5f);
                rect.set(dl + inset, dt + inset, dr - inset, db - inset);
                paint.setColor(0xff20242c);
                canvas.drawRoundRect(rect, (deckH - inset * 2f) * 0.5f, (deckH - inset * 2f) * 0.5f, paint);

                paint.setColor(boardCol);
                float stripeX = cx + deckW * 0.24f;
                canvas.drawRect(stripeX - dp(2.5f), dt + inset, stripeX + dp(2.5f), db - inset, paint);

                paint.setColor(0xffcbd5e1);
                for (float bx : new float[]{cx - deckW * 0.23f, cx + deckW * 0.16f}) {
                    for (float by : new float[]{cy - dp(3), cy + dp(3)}) {
                        canvas.drawCircle(bx - dp(2), by, dp(0.9f), paint);
                        canvas.drawCircle(bx + dp(2), by, dp(0.9f), paint);
                    }
                }
            }
        };
        LinearLayout.LayoutParams pvLp = new LinearLayout.LayoutParams(dp(118), dp(44));
        pvLp.setMarginStart(dp(10));
        hdrRow.addView(preview, pvLp);
        card.addView(hdrRow);

        addSkateboardColorSwatchGrid(
                card,
                "Board Color",
                PokeZConfig.SKATEBOARD_BOARD_COLOR_NAMES,
                PokeZConfig.SKATEBOARD_BOARD_COLOR_ARGB,
                cfg.skateboardBoardColor,
                idx -> {
                    if (!cfg.skateboardMode) return;
                    cfg.skateboardBoardColor = idx;
                    saveQolConfig(cfg);
                    preview.invalidate();
                });

        addSkateboardColorSwatchGrid(
                card,
                "Wheel Color",
                PokeZConfig.SKATEBOARD_WHEEL_COLOR_NAMES,
                PokeZConfig.SKATEBOARD_WHEEL_COLOR_ARGB,
                cfg.skateboardWheelColor,
                idx -> {
                    if (!cfg.skateboardMode) return;
                    cfg.skateboardWheelColor = idx;
                    saveQolConfig(cfg);
                    preview.invalidate();
                });

        return card;
    }

    private void addSkateboardColorSwatchGrid(
            LinearLayout parent,
            String titlePrefix,
            String[] names,
            int[] argbs,
            int selectedIdx,
            IntConsumer onPick) {
        int clampedSel = Math.max(0, Math.min(names.length - 1, selectedIdx));
        TextView lbl = label(titlePrefix + " · " + names[clampedSel], 12f, 0xffe2e8f0, true);
        lbl.setPadding(0, dp(8), 0, dp(4));
        parent.addView(lbl);

        final View[] swatches = new View[names.length];
        // Draw 2 clean rows of 5 circular swatches so every colorway fits without scrolling
        for (int row = 0; row < 2; row++) {
            LinearLayout rowLayout = new LinearLayout(activity);
            rowLayout.setOrientation(LinearLayout.HORIZONTAL);
            rowLayout.setGravity(Gravity.START);
            LinearLayout.LayoutParams rlp = new LinearLayout.LayoutParams(-1, -2);
            if (row > 0) rlp.topMargin = dp(6);
            for (int col = 0; col < 5; col++) {
                int idx = row * 5 + col;
                if (idx >= names.length) break;
                FrameLayout chip = new FrameLayout(activity);
                GradientDrawable bg = new GradientDrawable();
                bg.setShape(GradientDrawable.OVAL);
                bg.setColor(argbs[idx]);
                bg.setStroke(idx == clampedSel ? dp(2.5f) : dp(1), idx == clampedSel ? 0xfffacc15 : 0x66ffffff);
                chip.setBackground(bg);
                chip.setContentDescription(titlePrefix + ": " + names[idx]);
                swatches[idx] = chip;
                chip.setOnClickListener(v -> {
                    onPick.accept(idx);
                    lbl.setText(titlePrefix + " · " + names[idx]);
                    for (int i = 0; i < swatches.length; i++) {
                        if (swatches[i] != null && swatches[i].getBackground() instanceof GradientDrawable) {
                            GradientDrawable gd = (GradientDrawable) swatches[i].getBackground();
                            gd.setStroke(i == idx ? dp(2.5f) : dp(1), i == idx ? 0xfffacc15 : 0x66ffffff);
                        }
                    }
                });
                LinearLayout.LayoutParams clp = new LinearLayout.LayoutParams(dp(28), dp(28));
                if (col > 0) clp.setMarginStart(dp(10));
                rowLayout.addView(chip, clp);
            }
            parent.addView(rowLayout, rlp);
        }
    }

    private void qolSliderRow(
            LinearLayout parent, String title, int min, int max, int current, String unit,
            java.util.function.Consumer<Integer> onChanged) {
        LinearLayout row = new LinearLayout(activity);
        row.setOrientation(LinearLayout.VERTICAL);
        row.setBackground(PokeZTheme.glassPanel(activity, 0xff193058, 0xff122342, 0xff34548a, 1, 10));
        row.setPadding(dp(12), dp(9), dp(12), dp(9));
        LinearLayout.LayoutParams rlp = new LinearLayout.LayoutParams(-1, -2);
        rlp.topMargin = dp(6);

        LinearLayout hdr = new LinearLayout(activity);
        hdr.setGravity(Gravity.CENTER_VERTICAL);
        hdr.addView(label(title, 13.5f, 0xffffffff, true), new LinearLayout.LayoutParams(0, -2, 1f));
        TextView valTv = label(current + unit, 13f, 0xff93c5fd, true);
        hdr.addView(valTv);
        row.addView(hdr);

        SeekBar sb = new SeekBar(activity);
        sb.setMax(max - min);
        sb.setProgress(Math.max(0, Math.min(max - min, current - min)));
        sb.setProgressTintList(ColorStateList.valueOf(0xff3b82f6));
        sb.setProgressBackgroundTintList(ColorStateList.valueOf(0xff334155));
        sb.setThumbTintList(ColorStateList.valueOf(0xff93c5fd));
        sb.setOnSeekBarChangeListener(new SeekBar.OnSeekBarChangeListener() {
            public void onProgressChanged(SeekBar bar, int progress, boolean user) {
                int v = min + progress;
                valTv.setText(v + unit);
                if (user) onChanged.accept(v);
            }
            public void onStartTrackingTouch(SeekBar bar) {}
            public void onStopTrackingTouch(SeekBar bar) {}
        });
        LinearLayout.LayoutParams slp = new LinearLayout.LayoutParams(-1, -2);
        slp.topMargin = dp(4);
        row.addView(sb, slp);
        parent.addView(row, rlp);
    }

    private void qolPillGroup(
            LinearLayout parent, String title, String[] options, int initialIdx, boolean enabled,
            java.util.function.Consumer<Integer> onSelected) {
        LinearLayout row = new LinearLayout(activity);
        row.setOrientation(LinearLayout.VERTICAL);
        row.setBackground(PokeZTheme.glassPanel(activity, 0xff193058, 0xff122342, 0xff34548a, 1, 10));
        row.setPadding(dp(12), dp(9), dp(12), dp(10));
        LinearLayout.LayoutParams rlp = new LinearLayout.LayoutParams(-1, -2);
        rlp.topMargin = dp(6);
        row.setAlpha(enabled ? 1f : 0.45f);

        TextView hdrTv = label(title, 13.5f, 0xffffffff, true);
        row.addView(hdrTv);

        LinearLayout pillRow = new LinearLayout(activity);
        pillRow.setOrientation(LinearLayout.HORIZONTAL);
        pillRow.setPadding(0, dp(7), 0, 0);

        final TextView[] pills = new TextView[options.length];
        final int[] activeIdx = {Math.max(0, Math.min(options.length - 1, initialIdx))};
        Runnable refreshStyles = () -> {
            for (int i = 0; i < pills.length; i++) {
                boolean sel = enabled && i == activeIdx[0];
                pills[i].setBackground(PokeZTheme.glassPanel(
                        activity,
                        sel ? 0xff2563eb : 0xff0f1e3a,
                        sel ? 0xff1d4ed8 : 0xff091326,
                        sel ? 0xff93c5fd : 0xff334e7c,
                        1, 8));
                pills[i].setTextColor(sel ? 0xffffffff : 0xffcbd5e1);
            }
        };
        for (int i = 0; i < options.length; i++) {
            final int idx = i;
            TextView tv = label(options[i], 12.5f, 0xffffffff, true);
            tv.setGravity(Gravity.CENTER);
            tv.setPadding(dp(6), dp(8), dp(6), dp(8));
            tv.setEnabled(enabled);
            if (enabled) {
                tv.setOnClickListener(v -> {
                    PokeZSfx.playSelect();
                    activeIdx[0] = idx;
                    refreshStyles.run();
                    if (title.startsWith("Overworld Wild Spawn Density")) {
                        hdrTv.setText("Overworld Wild Spawn Density · " + PokeZConfig.WILD_DENSITY_NAMES[idx]);
                    }
                    onSelected.accept(idx);
                });
            }
            pills[i] = tv;
            LinearLayout.LayoutParams plp = new LinearLayout.LayoutParams(0, -2, 1f);
            if (i > 0) plp.setMarginStart(dp(5));
            pillRow.addView(tv, plp);
        }
        refreshStyles.run();
        row.addView(pillRow);
        parent.addView(row, rlp);
    }

    private void qolChoiceRow(
            LinearLayout parent, String title, String valueLabel,
            java.util.function.Consumer<TextView> onClick) {
        LinearLayout row = new LinearLayout(activity);
        row.setOrientation(LinearLayout.HORIZONTAL);
        row.setGravity(Gravity.CENTER_VERTICAL);
        row.setBackground(PokeZTheme.glassPanel(activity, 0xff193058, 0xff122342, 0xff34548a, 1, 10));
        row.setPadding(dp(12), dp(11), dp(12), dp(11));
        LinearLayout.LayoutParams rlp = new LinearLayout.LayoutParams(-1, -2);
        rlp.topMargin = dp(6);

        row.addView(label(title, 13.5f, 0xffffffff, true), new LinearLayout.LayoutParams(0, -2, 1f));

        TextView valTv = label(valueLabel + " ▾", 12.5f, 0xff93c5fd, true);
        valTv.setBackground(PokeZTheme.glassPanel(activity, 0xff0f1e3a, 0xff091326, 0xff3b5b92, 1, 8));
        valTv.setPadding(dp(10), dp(6), dp(10), dp(6));
        row.addView(valTv);
        row.setOnClickListener(v -> {
            PokeZSfx.playDecide();
            onClick.accept(valTv);
        });
        parent.addView(row, rlp);
    }

    private TextView label(String text, float sizeSp, int color, boolean bold) {
        TextView tv = new TextView(activity);
        tv.setText(text);
        tv.setTextSize(sizeSp);
        tv.setTextColor(color);
        if (bold) tv.setTypeface(Typeface.DEFAULT_BOLD);
        return tv;
    }
}
