package io.github.zakuro.android;

import android.app.Activity;
import android.app.AlertDialog;
import android.graphics.Typeface;
import android.graphics.drawable.GradientDrawable;
import android.text.Editable;
import android.text.TextWatcher;
import android.util.SparseArray;
import android.view.Gravity;
import android.view.KeyEvent;
import android.view.View;
import android.widget.AdapterView;
import android.widget.ArrayAdapter;
import android.widget.Button;
import android.widget.EditText;
import android.widget.LinearLayout;
import android.widget.ProgressBar;
import android.widget.ScrollView;
import android.widget.Spinner;
import android.widget.TextView;
import android.widget.Toast;
import java.io.File;
import java.nio.charset.StandardCharsets;
import java.util.ArrayList;
import java.util.HashSet;
import java.util.List;
import java.util.Locale;
import java.util.Set;
import org.json.JSONArray;
import org.json.JSONObject;

/**
 * Gen 6-styled Kalos Companion suite for Pokémon X & Y:
 * Live Location-Aware Kalos Route Radar, ROM Pokédex Lookup (with Type Matchups),
 * Party / Egg Step & Day Care Inspector, and PKForge-safe PC Box & Bag Auto-Sorter.
 */
final class PokeZCompanion {
    static {
        System.loadLibrary("zakuro_android");
    }

    static native int nativeLiveZoneId();
    static native String nativeLiveHudJson();
    static native float nativeMoveEffectiveness(int moveType, int defType1, int defType2, int defAbility, boolean inverse);
    static native String nativeTypeMatchupJson(int type1, int type2, int abilityId, boolean inverse);
    static native String nativeInspectSaveJson(String mainPath);
    static native String nativeSortBoxes(String mainPath, int mode);
    static native String nativeSortBag(String mainPath, int mode);
    static native void nativeApplyRepel(int itemId);
    static native void nativeDismissRepelPrompt();
    static native String nativeZoneMapJson();
    static native void nativeRequestZoneMap(int zoneId);
    static native String nativeLivePcBoxJson();
    static native void nativeRequestPcBox(int boxIndex);
    static native void nativePcSwapParty(int partySlot, int boxIndex, int boxSlot);
    static native void nativePcMoveSlot(int srcBox, int srcSlot, int dstBox, int dstSlot);
    static native void nativePcSort(int scopeBox, int activeBox, int mode);
    static native void nativeUseFieldMove(int moveId);
    static native void nativeRestoreFieldMove();
    static native void nativeQuickThrowBall(int itemId);
    static native int nativeUiStateBits();
    static native void nativeSetRawBottomScreen(boolean show);
    static native void nativeUiAction(int actionCode);
    static native int[] nativeTownMapState();
    static native void nativeBottomTouchTap(int x, int y);
    static native int[] nativePokemonSpriteArgb(int speciesId);
    static native int[] nativePokemonModelArgb(int speciesId, int form, boolean shiny, int sizePx, int yawDeg, int animTick);
    static native byte[] nativePokemonCryWav(int speciesId, int form);
    static native int[] nativeItemSpriteArgb(int itemId);
    static native String nativeLiveBagJson();
    static native void nativeRequestLiveBag();
    static native void nativeSwapPartySlots(int slotA, int slotB);
    static native void nativeQuickHealParty(int partySlot);
    static native void nativeUseBagItem(int pouchIdx, int itemId, int partySlot);
    static native void nativeSetPartyHeldItem(int partySlot, int itemId);
    static native void nativePinBagItem(int pouchIdx, int itemId);
    static native void nativeSortBagPouch(int pouchIdx);
    static native void nativeSetLiveGameConfig(int rawBits);
    static native void nativeSetLiveAudioMute(boolean muted);

    private static final int KALOS_NAVY = 0xff18325a;
    private static final int KALOS_BLUE = 0xff2563eb;
    private static final int KALOS_GOLD = 0xffeab308;
    private static final int CAUGHT_GREEN = 0xff16a34a;
    private static final int SEEN_AMBER = 0xffd97706;
    private static final int NEW_BLUE = 0xff2563eb;

    private static final String[] TYPE_NAMES = {
        "Normal", "Fighting", "Flying", "Poison", "Ground", "Rock", "Bug", "Ghost", "Steel",
        "Fire", "Water", "Grass", "Electric", "Psychic", "Ice", "Dragon", "Dark", "Fairy"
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

    private static final int[] OBEDIENCE_CAPS = {20, 30, 40, 50, 60, 70, 80, 90, 100};

    private final Activity activity;
    private final Palette p;
    private final String titleId;
    private final boolean gameRunning;

    private JSONObject dexRoot;
    private boolean dexLoading;
    private String dexError;
    private final SparseArray<JSONObject> speciesById = new SparseArray<>();
    private final SparseArray<JSONObject> moveById = new SparseArray<>();
    private final SparseArray<JSONObject> zoneById = new SparseArray<>();
    private final List<String> allZoneNames = new ArrayList<>();
    private final List<JSONObject> allSpecies = new ArrayList<>();
    private final List<JSONObject> allZones = new ArrayList<>();

    private JSONObject saveSummary;
    private boolean saveLoading;
    private final Set<Integer> caughtSet = new HashSet<>();
    private final Set<Integer> seenSet = new HashSet<>();

    private int activeTab; // 0=Map, 1=Radar, 2=Pokédex, 3=Party, 4=PC/Bag
    private int selectedSpeciesId = -1;
    private String dexQuery = "";
    private int dexTypeFilter = -1;
    private String radarQuery = "";
    private boolean browseAllZones = false;

    private JSONObject liveHudObj;
    private JSONObject zoneMapObj;
    private boolean mapFilterExits = true, mapFilterTrainers = true, mapFilterItems = true, mapFilterNpcs = false;
    private float mapWpX = -1f, mapWpY = -1f;
    private String mapWpLabel = "";

    private int activePcBox = 0;
    private JSONObject pcBoxObj;
    private final android.os.Handler uiHandler = new android.os.Handler(android.os.Looper.getMainLooper());

    private final Button[] tabButtons = new Button[5];
    private LinearLayout bodyHost;
    private TextView headerSub;

    private PokeZCompanion(Activity activity, Palette p, String titleId, boolean gameRunning, int initialTab) {
        this.activity = activity;
        this.p = p;
        this.titleId = titleId == null ? "" : titleId.toUpperCase(Locale.ROOT);
        this.gameRunning = gameRunning;
        this.activeTab = Math.max(0, Math.min(4, initialTab));
    }

    static void show(Activity activity, Palette p, String titleId, boolean gameRunning, Runnable onDismiss) {
        show(activity, p, titleId, gameRunning, gameRunning ? 0 : 2, onDismiss);
    }

    static void show(Activity activity, Palette p, String titleId, boolean gameRunning, int initialTab, Runnable onDismiss) {
        new PokeZCompanion(activity, p, titleId, gameRunning, initialTab).open(onDismiss);
    }

    private int dp(float v) {
        return p.dp(v);
    }

    private void open(Runnable onDismiss) {
        LinearLayout root = new LinearLayout(activity);
        root.setOrientation(LinearLayout.VERTICAL);
        root.setBackgroundColor(PokeZTheme.BG_CANVAS);
        root.setPadding(dp(12), dp(10), dp(12), dp(10));

        // Gen 6 Kalos Navy Header Bar with Close button
        LinearLayout header = new LinearLayout(activity);
        header.setOrientation(LinearLayout.HORIZONTAL);
        header.setGravity(Gravity.CENTER_VERTICAL);
        header.setPadding(dp(16), dp(12), dp(14), dp(12));
        GradientDrawable hdrBg = new GradientDrawable();
        hdrBg.setColor(KALOS_NAVY);
        hdrBg.setCornerRadius(dp(14));
        hdrBg.setStroke(dp(1), KALOS_BLUE);
        header.setBackground(hdrBg);

        LinearLayout hdrTextCol = new LinearLayout(activity);
        hdrTextCol.setOrientation(LinearLayout.VERTICAL);

        TextView titleTv = new TextView(activity);
        titleTv.setText("Kalos Companion · Pokémon X / Y");
        titleTv.setTextColor(0xffffffff);
        titleTv.setTextSize(18);
        titleTv.setTypeface(Typeface.DEFAULT_BOLD);
        hdrTextCol.addView(titleTv);

        headerSub = new TextView(activity);
        headerSub.setText("Loading ROM Pokédex & SAV6XY...");
        headerSub.setTextColor(0xffcbd5e1);
        headerSub.setTextSize(12);
        headerSub.setPadding(0, dp(3), 0, 0);
        hdrTextCol.addView(headerSub);
        header.addView(hdrTextCol, new LinearLayout.LayoutParams(0, -2, 1f));

        final android.app.Dialog[] dlgHolder = new android.app.Dialog[1];
        TextView closeBtn = new TextView(activity);
        closeBtn.setText("✕ Close");
        closeBtn.setTextColor(0xffffffff);
        closeBtn.setTextSize(12);
        closeBtn.setTypeface(Typeface.DEFAULT_BOLD);
        closeBtn.setPadding(dp(12), dp(8), dp(12), dp(8));
        closeBtn.setBackground(PokeZTheme.glossButton(activity, 0xffdc2626, 0xff991b1b, 0xfff87171, 9));
        closeBtn.setOnClickListener(v -> {
            if (dlgHolder[0] != null) dlgHolder[0].dismiss();
        });
        header.addView(closeBtn);
        root.addView(header);

        // 5-Tab Bar (Map, Radar, Pokédex, Party, PC/Bag)
        LinearLayout tabs = new LinearLayout(activity);
        tabs.setPadding(0, dp(10), 0, dp(8));
        String[] names = {"Map", "Radar", "Pokédex", "Party", "PC/Bag"};
        for (int i = 0; i < names.length; i++) {
            final int idx = i;
            Button btn = new Button(activity);
            btn.setText(names[i]);
            btn.setAllCaps(false);
            btn.setTextSize(12);
            btn.setPadding(dp(4), dp(6), dp(4), dp(6));
            btn.setMinimumHeight(dp(40));
            btn.setOnClickListener(v -> selectTab(idx));
            tabButtons[i] = btn;
            LinearLayout.LayoutParams lp = new LinearLayout.LayoutParams(0, -2, 1f);
            if (i > 0) lp.setMarginStart(dp(3));
            tabs.addView(btn, lp);
        }
        root.addView(tabs);

        ScrollView scroll = new ScrollView(activity);
        bodyHost = new LinearLayout(activity);
        bodyHost.setOrientation(LinearLayout.VERTICAL);
        bodyHost.setPadding(dp(2), dp(4), dp(2), dp(12));
        scroll.addView(bodyHost);
        LinearLayout.LayoutParams scrollLp = new LinearLayout.LayoutParams(-1, 0, 1f);
        root.addView(scroll, scrollLp);

        android.app.Dialog dialog = PokeZTheme.createFullscreenDialog(activity, root, PokeZTheme.BG_CANVAS);
        dlgHolder[0] = dialog;
        dialog.setOnDismissListener(d -> {
            if (onDismiss != null) onDismiss.run();
        });
        dialog.setOnKeyListener((d, code, event) -> {
            if (code == KeyEvent.KEYCODE_BUTTON_B && event.getAction() == KeyEvent.ACTION_UP) {
                if (activeTab == 2 && selectedSpeciesId >= 0) {
                    selectedSpeciesId = -1;
                    renderTab();
                } else {
                    d.cancel();
                }
                return true;
            }
            return false;
        });
        dialog.show();
        PokeZTheme.applyFullscreenWindow(dialog.getWindow(), PokeZTheme.BG_CANVAS);
        if (dialog.getWindow() != null) {
            dialog.getWindow().clearFlags(
                    android.view.WindowManager.LayoutParams.FLAG_NOT_FOCUSABLE
                            | android.view.WindowManager.LayoutParams.FLAG_ALT_FOCUSABLE_IM);
            dialog.getWindow().setSoftInputMode(
                    android.view.WindowManager.LayoutParams.SOFT_INPUT_ADJUST_RESIZE
                            | android.view.WindowManager.LayoutParams.SOFT_INPUT_STATE_HIDDEN);
        }

        styleTabs();
        loadDataAsync();
        renderTab();
    }

    private void selectTab(int idx) {
        activeTab = idx;
        if (idx != 2) selectedSpeciesId = -1;
        styleTabs();
        renderTab();
    }

    private void styleTabs() {
        for (int i = 0; i < tabButtons.length; i++) {
            Button b = tabButtons[i];
            if (b == null) continue;
            boolean sel = i == activeTab;
            b.setBackground(p.shape(sel ? KALOS_BLUE : p.surface, sel ? KALOS_BLUE : p.border, 1, 10));
            b.setTextColor(sel ? 0xffffffff : p.ink);
            b.setTypeface(sel ? Typeface.DEFAULT_BOLD : Typeface.DEFAULT);
        }
    }

    private void loadDataAsync() {
        dexLoading = true;
        saveLoading = true;
        new Thread(() -> {
            loadDexCacheSync();
            loadSaveSummarySync();
            activity.runOnUiThread(() -> {
                dexLoading = false;
                saveLoading = false;
                updateHeaderSubtitle();
                renderTab();
            });
        }, "pokez-companion-load").start();
    }

    private void loadDexCacheSync() {
        speciesById.clear();
        moveById.clear();
        zoneById.clear();
        allZoneNames.clear();
        allSpecies.clear();
        allZones.clear();
        dexError = null;
        dexRoot = null;

        File cacheFile = new File(activity.getFilesDir(), "companion/" + titleId + "/dex_cache.json");
        if (!cacheFile.isFile()) {
            dexError = "ROM Pokédex cache not extracted yet. Launch Pokémon X/Y once to auto-extract Pokédex, Moves, Evolutions & Encounters directly from your ROM.";
            return;
        }
        try {
            byte[] raw = SaveManager.readFileBytes(cacheFile);
            JSONObject obj = new JSONObject(new String(raw, StandardCharsets.UTF_8));
            JSONArray spArr = obj.optJSONArray("species");
            if (spArr != null) {
                for (int i = 0; i < spArr.length(); i++) {
                    JSONObject s = spArr.getJSONObject(i);
                    speciesById.put(s.optInt("id"), s);
                    allSpecies.add(s);
                }
            }
            JSONArray mvArr = obj.optJSONArray("moves");
            if (mvArr != null) {
                for (int i = 0; i < mvArr.length(); i++) {
                    JSONObject m = mvArr.getJSONObject(i);
                    moveById.put(m.optInt("id"), m);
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
                    JSONArray liveParty = live.optJSONArray("party");
                    if (liveParty != null && liveParty.length() > 0) {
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
        }
        headerSub.setText(sb.toString());
    }

    private void renderTab() {
        if (bodyHost == null) return;
        bodyHost.removeAllViews();
        switch (activeTab) {
            case 0: renderMapTab(); break;
            case 1: renderRadarTab(); break;
            case 2: renderDexTab(); break;
            case 3: renderPartyAndDaycareTab(); break;
            default: renderToolsTab(); break;
        }
    }

    private void pollZoneMapAsync(int retries) {
        if (!gameRunning || retries <= 0) return;
        uiHandler.postDelayed(() -> {
            if (bodyHost == null || activeTab != 0) return;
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

    private void pollPcBoxAsync(int retries) {
        if (!gameRunning || retries <= 0) return;
        uiHandler.postDelayed(() -> {
            if (bodyHost == null || activeTab != 4) return;
            try {
                String lr = nativeLiveHudJson();
                if (lr != null && !lr.isEmpty()) liveHudObj = new JSONObject(lr);
                loadSaveSummarySync();
                JSONObject box = new JSONObject(nativeLivePcBoxJson());
                if (box.optJSONArray("slots") != null && box.optJSONArray("slots").length() > 0
                        && box.optInt("box_index", -1) == activePcBox) {
                    pcBoxObj = box;
                    renderTab();
                    return;
                }
            } catch (Exception ignored) {
            }
            pollPcBoxAsync(retries - 1);
        }, 180);
    }

    private void renderMapTab() {
        if (!gameRunning) {
            LinearLayout c = card();
            c.addView(label("Kalos Overhead Cartography Map", 15, p.ink, true));
            c.addView(label("Open Kalos Companion from the in-game Pause Menu while exploring Kalos to view live terrain contours, tall grass, ledges, trainers, warps, and hidden items.", 13, p.muted, false));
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

        LinearLayout cardBox = card();
        String zName = (zoneMapObj != null && zoneMapObj.optInt("zone_id", -1) >= 0)
                ? zoneMapObj.optString("name", "Zone #" + liveZone)
                : (liveZone >= 0 ? ("Zone #" + liveZone + " (loading map...)") : "Waiting for Kalos zone...");
        cardBox.addView(label("Kalos Cartography · " + zName, 14, p.ink, true));

        PokeZMapView mapView = new PokeZMapView(activity);
        mapView.setBackgroundColor(0xff0b1324);
        mapView.setFilters(mapFilterExits, mapFilterTrainers, mapFilterItems, mapFilterNpcs);
        mapView.setMapData(zoneMapObj);
        if (liveHudObj != null) {
            mapView.updatePlayer(
                    (float) liveHudObj.optDouble("player_tx"),
                    (float) liveHudObj.optDouble("player_ty"),
                    liveHudObj.optInt("player_rot"),
                    liveHudObj.optInt("zone_id", -1) >= 0);
        }
        if (mapWpX >= 0f && mapWpY >= 0f) {
            mapView.setWaypoint(mapWpX, mapWpY, mapWpLabel);
        }
        TextView wpStatus = label(mapWpX >= 0f
                ? ("Tracking: " + mapWpLabel + String.format(Locale.ROOT, " @ (%.0f, %.0f)", mapWpX, mapWpY))
                : "Tap an exit, trainer, or item on the map (or list below) to track", 11, KALOS_GOLD, false);
        mapView.setOnPoiSelectedListener((kind, lbl, tx, ty) -> {
            mapWpX = tx;
            mapWpY = ty;
            mapWpLabel = lbl;
            wpStatus.setText("Tracking: " + lbl + String.format(Locale.ROOT, " @ (%.0f, %.0f)", tx, ty));
        });
        cardBox.addView(mapView, new LinearLayout.LayoutParams(-1, dp(250)));
        cardBox.addView(wpStatus);

        LinearLayout tools = new LinearLayout(activity);
        tools.setPadding(0, dp(6), 0, 0);
        String[] act = {"+", "−", "Center", mapFilterExits ? "Exits✓" : "Exits",
                mapFilterTrainers ? "Foes✓" : "Foes", mapFilterItems ? "Items✓" : "Items"};
        for (int i = 0; i < act.length; i++) {
            final int idx = i;
            Button b = new Button(activity);
            b.setText(act[i]);
            b.setAllCaps(false);
            b.setTextSize(10);
            b.setPadding(dp(4), dp(2), dp(4), dp(2));
            b.setBackground(p.shape(KALOS_NAVY, KALOS_BLUE, 1, 6));
            b.setTextColor(0xffffffff);
            b.setOnClickListener(v -> {
                switch (idx) {
                    case 0: mapView.zoomBy(1.3f); break;
                    case 1: mapView.zoomBy(0.77f); break;
                    case 2: mapView.centerOnPlayer(); break;
                    case 3: mapFilterExits = !mapFilterExits; renderTab(); break;
                    case 4: mapFilterTrainers = !mapFilterTrainers; renderTab(); break;
                    case 5: mapFilterItems = !mapFilterItems; renderTab(); break;
                }
            });
            LinearLayout.LayoutParams blp = new LinearLayout.LayoutParams(0, dp(32), 1f);
            if (i > 0) blp.setMarginStart(dp(3));
            tools.addView(b, blp);
        }
        cardBox.addView(tools);
        bodyHost.addView(cardBox);

        if (zoneMapObj != null && zoneMapObj.optInt("zone_id", -1) >= 0) {
            addMapPoiListCard("Exits & Warps", zoneMapObj.optJSONArray("warps"), true, mapView, wpStatus);
            addMapPoiListCard("Items & Hidden Spots", zoneMapObj.optJSONArray("items"), false, mapView, wpStatus);
        }
    }

    private void addMapPoiListCard(String title, JSONArray arr, boolean isWarp, PokeZMapView mapView, TextView wpStatus) {
        if (arr == null || arr.length() == 0) return;
        LinearLayout c = card();
        c.addView(label(title + " (" + arr.length() + ")", 13, p.ink, true));
        int limit = Math.min(arr.length(), 16);
        for (int i = 0; i < limit; i++) {
            JSONObject o = arr.optJSONObject(i);
            if (o == null) continue;
            float tx = (float) o.optDouble("x");
            float ty = (float) o.optDouble("y");
            String lbl = isWarp
                    ? ("[" + o.optString("kind") + "] " + o.optString("dest_name"))
                    : ("[" + o.optString("kind") + "] #" + o.optInt("script"));
            TextView row = label(String.format(Locale.ROOT, "• %s  (%.0f, %.0f)", lbl, tx, ty), 12, KALOS_BLUE, false);
            row.setPadding(0, dp(3), 0, dp(3));
            row.setOnClickListener(v -> {
                mapWpX = tx;
                mapWpY = ty;
                mapWpLabel = lbl;
                mapView.setWaypoint(tx, ty, lbl);
                wpStatus.setText("Tracking: " + lbl + String.format(Locale.ROOT, " @ (%.0f, %.0f)", tx, ty));
            });
            c.addView(row);
        }
        bodyHost.addView(c);
    }

    private LinearLayout card() {
        LinearLayout box = new LinearLayout(activity);
        box.setOrientation(LinearLayout.VERTICAL);
        box.setBackground(p.shape(p.surface, p.border, 1, 12));
        box.setPadding(dp(12), dp(10), dp(12), dp(10));
        LinearLayout.LayoutParams lp = new LinearLayout.LayoutParams(-1, -2);
        lp.setMargins(0, dp(6), 0, 0);
        box.setLayoutParams(lp);
        return box;
    }

    private TextView label(String text, float sizeSp, int color, boolean bold) {
        TextView tv = new TextView(activity);
        tv.setText(text);
        tv.setTextSize(sizeSp);
        tv.setTextColor(color);
        if (bold) tv.setTypeface(Typeface.DEFAULT_BOLD);
        return tv;
    }

    private TextView pillBadge(String text, int color) {
        TextView b = new TextView(activity);
        b.setText(text);
        b.setTextSize(10);
        b.setTypeface(Typeface.DEFAULT_BOLD);
        b.setTextColor(0xffffffff);
        b.setPadding(dp(7), dp(2), dp(7), dp(2));
        GradientDrawable bg = new GradientDrawable();
        bg.setColor(color);
        bg.setCornerRadius(dp(6));
        b.setBackground(bg);
        LinearLayout.LayoutParams lp = new LinearLayout.LayoutParams(-2, -2);
        lp.setMarginEnd(dp(4));
        b.setLayoutParams(lp);
        return b;
    }

    private TextView typeBadge(int typeId) {
        String name = (typeId >= 0 && typeId < TYPE_NAMES.length) ? TYPE_NAMES[typeId] : "?";
        int color = (typeId >= 0 && typeId < TYPE_COLORS.length) ? TYPE_COLORS[typeId] : 0xff64748b;
        return pillBadge(name.toUpperCase(Locale.ROOT), color);
    }

    private TextView dexStatusBadge(int speciesId) {
        if (caughtSet.contains(speciesId)) return pillBadge("[C]", CAUGHT_GREEN);
        if (seenSet.contains(speciesId)) return pillBadge("[S]", SEEN_AMBER);
        return pillBadge("[NEW]", NEW_BLUE);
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

    private void renderRadarTab() {
        if (dexLoading) {
            bodyHost.addView(label("Reading ROM Kalos encounter data...", 14, p.muted, false));
            return;
        }
        if (dexRoot == null) {
            LinearLayout c = card();
            c.addView(label("Kalos Route Radar", 15, p.ink, true));
            c.addView(label(dexError != null ? dexError : "Boot Pokémon X/Y once to populate Kalos encounter tables.", 13, p.muted, false));
            bodyHost.addView(c);
            return;
        }

        int liveZone = gameRunning ? nativeLiveZoneId() : -1;
        int savedZone = saveSummary != null ? saveSummary.optInt("current_zone", -1) : -1;
        int activeZone = liveZone >= 0 ? liveZone : savedZone;
        boolean isLive = liveZone >= 0;

        LinearLayout currentCard = card();
        if (activeZone >= 0) {
            String locName = resolveZoneName(activeZone);
            String badge = isLive ? "CURRENT LOCATION (LIVE)" : "LAST SAVED LOCATION";
            currentCard.addView(label(badge + " · Zone #" + activeZone, 11, isLive ? CAUGHT_GREEN : KALOS_GOLD, true));
            currentCard.addView(label(locName, 17, p.ink, true));

            JSONObject zoneObj = zoneById.get(activeZone);
            JSONArray slots = zoneObj != null ? zoneObj.optJSONArray("slots") : null;
            if (slots == null || slots.length() == 0) {
                currentCard.addView(label("No wild Pokémon spawn in this area (town / interior).", 13, p.muted, false));
            } else {
                currentCard.addView(label("Wild Pokémon Here (" + slots.length() + " entries) · [C] Caught · [S] Seen · [NEW] Unseen", 11, p.muted, false));
                renderZoneSlots(currentCard, slots);
            }
        } else {
            currentCard.addView(label("CURRENT LOCATION NOT DETECTED YET", 12, KALOS_GOLD, true));
            currentCard.addView(label("Move into any Kalos route/town in-game (or save once) so Radar locks onto your current zone.", 13, p.muted, false));
        }
        bodyHost.addView(currentCard);

        Button toggleBrowse = new Button(activity);
        toggleBrowse.setText((browseAllZones ? "Hide All Kalos Wild Routes ▴" : "Browse All Kalos Wild Routes (" + allZones.size() + ") ▾"));
        toggleBrowse.setAllCaps(false);
        toggleBrowse.setBackground(p.button(Palette.SECONDARY));
        toggleBrowse.setTextColor(p.label(p.ink));
        LinearLayout.LayoutParams tlp = new LinearLayout.LayoutParams(-1, -2);
        tlp.setMargins(0, dp(8), 0, 0);
        toggleBrowse.setLayoutParams(tlp);
        toggleBrowse.setOnClickListener(v -> {
            browseAllZones = !browseAllZones;
            renderTab();
        });
        bodyHost.addView(toggleBrowse);

        if (!browseAllZones) return;

        EditText qBox = new EditText(activity);
        qBox.setHint("Filter Kalos route or Pokémon name...");
        qBox.setText(radarQuery);
        qBox.setTextColor(p.ink);
        qBox.setHintTextColor(p.muted);
        qBox.setSingleLine(true);
        enableKeyboardInput(qBox);
        bodyHost.addView(qBox);

        LinearLayout list = new LinearLayout(activity);
        list.setOrientation(LinearLayout.VERTICAL);
        bodyHost.addView(list);

        Runnable refresh = () -> {
            list.removeAllViews();
            String q = radarQuery.trim().toLowerCase(Locale.ROOT);
            int count = 0;
            for (JSONObject z : allZones) {
                String loc = z.optString("loc", "");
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

                LinearLayout zc = card();
                zc.addView(label(loc + " (Zone #" + z.optInt("id") + ")", 14, p.ink, true));
                if (slots != null) renderZoneSlots(zc, slots);
                list.addView(zc);
                count++;
                if (count >= 25) {
                    list.addView(label("Showing first 25 matching zones — narrow search for more.", 12, p.muted, false));
                    break;
                }
            }
            if (count == 0) {
                list.addView(label("No Kalos encounter zones match \"" + radarQuery + "\".", 13, p.muted, false));
            }
        };
        qBox.addTextChangedListener(new TextWatcher() {
            public void beforeTextChanged(CharSequence s, int start, int count, int after) {}
            public void onTextChanged(CharSequence s, int start, int before, int count) {
                radarQuery = s.toString();
                refresh.run();
            }
            public void afterTextChanged(Editable s) {}
        });
        refresh.run();
    }

    private void enableKeyboardInput(EditText edit) {
        edit.setFocusable(true);
        edit.setFocusableInTouchMode(true);
        edit.setImeOptions(android.view.inputmethod.EditorInfo.IME_ACTION_SEARCH);
        View.OnClickListener showIme = v -> edit.post(() -> {
            edit.requestFocus();
            android.view.inputmethod.InputMethodManager imm =
                    (android.view.inputmethod.InputMethodManager) activity.getSystemService(Activity.INPUT_METHOD_SERVICE);
            if (imm != null) {
                imm.showSoftInput(edit, android.view.inputmethod.InputMethodManager.SHOW_IMPLICIT);
            }
        });
        edit.setOnClickListener(showIme);
        edit.setOnFocusChangeListener((v, hasFocus) -> {
            if (hasFocus) showIme.onClick(v);
        });
    }

    private void renderZoneSlots(LinearLayout container, JSONArray slots) {
        for (int i = 0; i < slots.length(); i++) {
            JSONObject sl = slots.optJSONObject(i);
            if (sl == null) continue;
            final int spId = sl.optInt("sp");
            JSONObject spObj = speciesById.get(spId);
            String sName = spObj != null ? spObj.optString("name", "#" + spId) : "#" + spId;

            LinearLayout row = new LinearLayout(activity);
            row.setGravity(Gravity.CENTER_VERTICAL);
            row.setPadding(0, dp(4), 0, dp(4));
            if (saveSummary != null && !saveSummary.has("error")) {
                row.addView(dexStatusBadge(spId));
            }
            String text = String.format(Locale.ROOT, "[%s] %s  Lv %d–%d",
                    sl.optString("method"), sName, sl.optInt("min"), sl.optInt("max"));
            row.addView(label(text, 13, p.ink, false), new LinearLayout.LayoutParams(0, -2, 1f));
            if (spObj != null) {
                row.addView(typeBadge(spObj.optInt("t1", 0)));
                int t2 = spObj.optInt("t2", 255);
                if (t2 != 255 && t2 != spObj.optInt("t1", 0)) row.addView(typeBadge(t2));
            }
            row.setOnClickListener(v -> {
                if (speciesById.get(spId) != null) {
                    activeTab = 2;
                    selectedSpeciesId = spId;
                    styleTabs();
                    renderTab();
                }
            });
            container.addView(row);
        }
    }

    private void renderDexTab() {
        if (dexLoading) {
            bodyHost.addView(label("Reading ROM Pokédex cache...", 14, p.muted, false));
            return;
        }
        if (dexRoot == null) {
            LinearLayout c = card();
            c.addView(label("ROM Pokédex Not Extracted Yet", 15, p.ink, true));
            c.addView(label(dexError != null ? dexError : "Boot Pokémon X/Y once.", 13, p.muted, false));
            bodyHost.addView(c);
            return;
        }
        if (selectedSpeciesId > 0) {
            JSONObject sp = speciesById.get(selectedSpeciesId);
            if (sp != null) {
                renderSpeciesDetail(sp);
                return;
            }
        }

        LinearLayout searchRow = new LinearLayout(activity);
        searchRow.setGravity(Gravity.CENTER_VERTICAL);
        EditText search = new EditText(activity);
        search.setHint("Search name or #...");
        search.setText(dexQuery);
        search.setTextColor(p.ink);
        search.setHintTextColor(p.muted);
        search.setSingleLine(true);
        enableKeyboardInput(search);
        searchRow.addView(search, new LinearLayout.LayoutParams(0, -2, 1f));

        Spinner typeSpin = new Spinner(activity);
        List<String> filterOpts = new ArrayList<>();
        filterOpts.add("All Types");
        for (String t : TYPE_NAMES) filterOpts.add(t);
        ArrayAdapter<String> ad = new ArrayAdapter<>(activity, android.R.layout.simple_spinner_dropdown_item, filterOpts);
        typeSpin.setAdapter(ad);
        typeSpin.setSelection(dexTypeFilter + 1, false);
        searchRow.addView(typeSpin, new LinearLayout.LayoutParams(-2, -2));
        bodyHost.addView(searchRow);

        LinearLayout listBox = new LinearLayout(activity);
        listBox.setOrientation(LinearLayout.VERTICAL);
        bodyHost.addView(listBox);

        Runnable refreshList = () -> {
            listBox.removeAllViews();
            String q = dexQuery.trim().toLowerCase(Locale.ROOT);
            int shown = 0;
            for (JSONObject s : allSpecies) {
                int id = s.optInt("id");
                String name = s.optString("name", "");
                int t1 = s.optInt("t1", 0);
                int t2 = s.optInt("t2", 255);
                if (dexTypeFilter >= 0 && t1 != dexTypeFilter && t2 != dexTypeFilter) continue;
                if (!q.isEmpty() && !name.toLowerCase(Locale.ROOT).contains(q) && !String.valueOf(id).equals(q)) {
                    continue;
                }
                LinearLayout row = new LinearLayout(activity);
                row.setGravity(Gravity.CENTER_VERTICAL);
                row.setBackground(p.row());
                row.setPadding(dp(10), dp(8), dp(10), dp(8));
                LinearLayout.LayoutParams rlp = new LinearLayout.LayoutParams(-1, -2);
                rlp.setMargins(0, dp(4), 0, 0);
                row.setLayoutParams(rlp);

                TextView title = label(String.format(Locale.ROOT, "#%03d  %s", id, name), 14, p.ink, true);
                row.addView(title, new LinearLayout.LayoutParams(0, -2, 1f));
                row.addView(typeBadge(t1));
                if (t2 != 255 && t2 != t1) row.addView(typeBadge(t2));
                row.setOnClickListener(v -> {
                    selectedSpeciesId = id;
                    renderTab();
                });
                listBox.addView(row);
                shown++;
                if (shown >= 60) {
                    listBox.addView(label("Showing first 60 matches — refine search to narrow.", 12, p.muted, false));
                    break;
                }
            }
            if (shown == 0) {
                listBox.addView(label("No Pokémon match \"" + dexQuery + "\".", 13, p.muted, false));
            }
        };

        search.addTextChangedListener(new TextWatcher() {
            public void beforeTextChanged(CharSequence s, int start, int count, int after) {}
            public void onTextChanged(CharSequence s, int start, int before, int count) {
                dexQuery = s.toString();
                refreshList.run();
            }
            public void afterTextChanged(Editable s) {}
        });
        typeSpin.setOnItemSelectedListener(new AdapterView.OnItemSelectedListener() {
            public void onItemSelected(AdapterView<?> parent, View view, int pos, long id) {
                dexTypeFilter = pos - 1;
                refreshList.run();
            }
            public void onNothingSelected(AdapterView<?> parent) {}
        });
        refreshList.run();
    }

    private void renderSpeciesDetail(JSONObject sp) {
        Button back = new Button(activity);
        back.setText("← Back to Pokédex");
        back.setAllCaps(false);
        back.setBackground(p.button(Palette.SECONDARY));
        back.setTextColor(p.label(p.ink));
        back.setOnClickListener(v -> {
            selectedSpeciesId = -1;
            renderTab();
        });
        bodyHost.addView(back);

        LinearLayout c = card();
        int id = sp.optInt("id");
        String name = sp.optString("name", "");
        c.addView(label(String.format(Locale.ROOT, "#%03d  %s", id, name), 18, p.ink, true));

        LinearLayout typeRow = new LinearLayout(activity);
        typeRow.setPadding(0, dp(4), 0, dp(6));
        int t1 = sp.optInt("t1", 0);
        int t2 = sp.optInt("t2", 255);
        typeRow.addView(typeBadge(t1));
        if (t2 != 255 && t2 != t1) typeRow.addView(typeBadge(t2));
        if (saveSummary != null && !saveSummary.has("error")) typeRow.addView(dexStatusBadge(id));
        c.addView(typeRow);

        // Abilities + Meta
        JSONArray ablNames = dexRoot != null ? dexRoot.optJSONArray("abilities") : null;
        JSONArray abl = sp.optJSONArray("abl");
        StringBuilder abText = new StringBuilder("Abilities: ");
        if (abl != null) {
            for (int i = 0; i < abl.length(); i++) {
                int aid = abl.optInt(i);
                String aName = (ablNames != null && aid < ablNames.length()) ? ablNames.optString(aid, "#" + aid) : "#" + aid;
                if (i > 0) abText.append(" / ");
                abText.append(aName);
                if (i == 2) abText.append(" (HA)");
            }
        }
        c.addView(label(abText.toString(), 12, p.muted, false));
        int hatch = sp.optInt("hatch", 20);
        int cr = sp.optInt("catch_rate", 45);
        c.addView(label(String.format(Locale.ROOT, "Catch Rate: %d  ·  Hatch: %d cycles (~%d steps)", cr, hatch, hatch * 256), 12, p.muted, false));

        // Base stats bars
        JSONArray stats = sp.optJSONArray("stats");
        if (stats != null && stats.length() == 6) {
            String[] sNames = {"HP", "ATK", "DEF", "SPE", "SPA", "SPD"};
            int[] order = {0, 1, 2, 4, 5, 3};
            int bst = 0;
            for (int i = 0; i < 6; i++) bst += stats.optInt(i);
            c.addView(label("Base Stats (BST " + bst + ")", 14, p.ink, true));
            for (int idx : order) {
                int val = stats.optInt(idx);
                LinearLayout sr = new LinearLayout(activity);
                sr.setGravity(Gravity.CENTER_VERTICAL);
                TextView sl = label(String.format(Locale.ROOT, "%-3s %3d", sNames[idx], val), 12, p.ink, false);
                sl.setTypeface(Typeface.MONOSPACE);
                sr.addView(sl, new LinearLayout.LayoutParams(dp(72), -2));
                ProgressBar bar = new ProgressBar(activity, null, android.R.attr.progressBarStyleHorizontal);
                bar.setMax(180);
                bar.setProgress(Math.min(180, val));
                sr.addView(bar, new LinearLayout.LayoutParams(0, dp(10), 1f));
                c.addView(sr);
            }
        }
        bodyHost.addView(c);

        // Automatic Gen 6 Type Matchups Card for this Pokémon
        try {
            JSONObject mu = new JSONObject(nativeTypeMatchupJson(t1, t2 == 255 ? -1 : t2, 0, false));
            LinearLayout tc = card();
            tc.addView(label("Gen 6 Defensive Type Matchups", 14, p.ink, true));
            addMatchupRow(tc, "4× Weak", mu.optJSONArray("quad_weak"), 0xffef4444);
            addMatchupRow(tc, "2× Weak", mu.optJSONArray("weak"), 0xfff97316);
            addMatchupRow(tc, "½× Resist", mu.optJSONArray("resist"), CAUGHT_GREEN);
            addMatchupRow(tc, "¼× Resist", mu.optJSONArray("quad_resist"), 0xff10b981);
            addMatchupRow(tc, "0× Immune", mu.optJSONArray("immune"), 0xff64748b);
            bodyHost.addView(tc);
        } catch (Exception ignored) {
        }

        // Evolutions (reflecting live Trade Evo Fixes)
        JSONArray evos = sp.optJSONArray("evos");
        if (evos != null && evos.length() > 0) {
            LinearLayout ec = card();
            ec.addView(label("Evolutions (Active ROM Table)", 14, p.ink, true));
            for (int i = 0; i < evos.length(); i++) {
                JSONObject e = evos.optJSONObject(i);
                if (e == null) continue;
                int targetId = e.optInt("sp");
                JSONObject targetObj = speciesById.get(targetId);
                String tName = targetObj != null ? targetObj.optString("name", "#" + targetId) : "#" + targetId;
                String desc = describeEvolution(e.optInt("m"), e.optInt("a"));
                TextView evoRow = label("→ #" + targetId + " " + tName + "  (" + desc + ")", 13, KALOS_BLUE, true);
                evoRow.setPadding(0, dp(4), 0, dp(4));
                evoRow.setOnClickListener(v -> {
                    if (speciesById.get(targetId) != null) {
                        selectedSpeciesId = targetId;
                        renderTab();
                    }
                });
                ec.addView(evoRow);
            }
            bodyHost.addView(ec);
        }

        // Wild Habitats (reflecting live Catch 'Em All)
        JSONArray zIds = sp.optJSONArray("zones");
        if (zIds != null && zIds.length() > 0) {
            LinearLayout zc = card();
            zc.addView(label("Kalos Wild Locations (" + zIds.length() + ")", 14, p.ink, true));
            for (int i = 0; i < zIds.length(); i++) {
                JSONObject z = zoneById.get(zIds.optInt(i));
                if (z == null) continue;
                String loc = z.optString("loc", "Zone #" + z.optInt("id"));
                StringBuilder methods = new StringBuilder();
                JSONArray slots = z.optJSONArray("slots");
                if (slots != null) {
                    for (int s = 0; s < slots.length(); s++) {
                        JSONObject sl = slots.optJSONObject(s);
                        if (sl != null && sl.optInt("sp") == id) {
                            if (methods.length() > 0) methods.append(", ");
                            methods.append(sl.optString("method")).append(" Lv")
                                    .append(sl.optInt("min")).append("-").append(sl.optInt("max"));
                        }
                    }
                }
                zc.addView(label("• " + loc + ": " + methods, 12, p.muted, false));
            }
            bodyHost.addView(zc);
        }

        // Level-up Learnset
        JSONArray ls = sp.optJSONArray("learnset");
        if (ls != null && ls.length() > 0) {
            LinearLayout lc = card();
            lc.addView(label("Level-Up Learnset", 14, p.ink, true));
            for (int i = 0; i < ls.length(); i++) {
                JSONArray pair = ls.optJSONArray(i);
                if (pair == null || pair.length() < 2) continue;
                int lv = pair.optInt(0);
                int mvId = pair.optInt(1);
                JSONObject mv = moveById.get(mvId);
                LinearLayout mr = new LinearLayout(activity);
                mr.setGravity(Gravity.CENTER_VERTICAL);
                mr.setPadding(0, dp(3), 0, dp(3));
                String mvName = mv != null ? mv.optString("name", "Move #" + mvId) : "Move #" + mvId;
                mr.addView(label(String.format(Locale.ROOT, "Lv %2d  %s", lv, mvName), 13, p.ink, false),
                        new LinearLayout.LayoutParams(0, -2, 1f));
                if (mv != null) {
                    mr.addView(typeBadge(mv.optInt("t", 0)));
                    int cat = mv.optInt("cat", 0);
                    String catStr = cat == 1 ? "Phys" : cat == 2 ? "Spec" : "Stat";
                    mr.addView(label(String.format(Locale.ROOT, " %s %d/%d", catStr, mv.optInt("pwr"), mv.optInt("acc")), 11, p.muted, false));
                }
                lc.addView(mr);
            }
            bodyHost.addView(lc);
        }
    }

    private void addMatchupRow(LinearLayout parent, String title, JSONArray arr, int titleColor) {
        if (arr == null || arr.length() == 0) return;
        parent.addView(label(title + ":", 11, titleColor, true));
        LinearLayout row = new LinearLayout(activity);
        row.setPadding(0, dp(2), 0, dp(4));
        for (int i = 0; i < arr.length(); i++) {
            JSONObject entry = arr.optJSONObject(i);
            if (entry == null) continue;
            if (row.getChildCount() >= 5) {
                parent.addView(row);
                row = new LinearLayout(activity);
                row.setPadding(0, dp(2), 0, dp(4));
            }
            row.addView(typeBadge(entry.optInt("type_id")));
        }
        if (row.getChildCount() > 0) parent.addView(row);
    }

    private String describeEvolution(int method, int arg) {
        JSONArray items = dexRoot != null ? dexRoot.optJSONArray("items") : null;
        String itemName = (items != null && arg < items.length()) ? items.optString(arg, "Item #" + arg) : "Item #" + arg;
        switch (method) {
            case 1: return "Level Up (High Friendship)";
            case 2: return "Level Up Day (High Friendship)";
            case 3: return "Level Up Night (High Friendship)";
            case 4: return "Level " + arg;
            case 5: return "Trade";
            case 6: return "Trade holding " + itemName;
            case 7: return "Trade for counterpart";
            case 8: return "Use " + itemName;
            case 9: return "Lv " + arg + " (Atk > Def)";
            case 10: return "Lv " + arg + " (Atk = Def)";
            case 11: return "Lv " + arg + " (Atk < Def)";
            case 17: return "Use " + itemName + " (Male)";
            case 18: return "Use " + itemName + " (Female)";
            case 19: return "Level Up holding " + itemName + " (Day)";
            case 20: return "Level Up holding " + itemName + " (Night)";
            case 21: return "Level Up knowing Move #" + arg;
            case 22: return "Level Up w/ Pokémon #" + arg + " in party";
            case 23: return "Level " + arg + " (Male)";
            case 24: return "Level " + arg + " (Female)";
            case 25: return "Level Up in Magnetic Field";
            case 26: return "Level Up near Moss Rock";
            case 27: return "Level Up near Ice Rock";
            case 28: return "Level " + arg + " (3DS Upside-Down)";
            case 29: return "Level Up w/ Amie Affection + Fairy move";
            case 30: return "Lv " + arg + " w/ Dark-type in Party";
            case 31: return "Lv " + arg + " in Overworld Rain";
            case 32: return "Lv " + arg + " (Day)";
            case 33: return "Lv " + arg + " (Night)";
            case 34: return "Lv " + arg + " (Female)";
            default: return "Method " + method + " (arg " + arg + ")";
        }
    }

    private void renderPartyAndDaycareTab() {
        if (saveLoading) {
            bodyHost.addView(label("Reading raw SAV6XY main save...", 14, p.muted, false));
            return;
        }
        if (saveSummary == null || saveSummary.has("error")) {
            LinearLayout c = card();
            c.addView(label("No Gen 6 Save Found Yet", 15, p.ink, true));
            String msg = saveSummary != null ? saveSummary.optString("error", "Save in-game first.") : "Save in-game first to inspect Party, Eggs, and Day Care.";
            c.addView(label(msg, 13, p.muted, false));
            bodyHost.addView(c);
            return;
        }

        LinearLayout tr = card();
        String ot = saveSummary.optString("ot_name", "Trainer");
        int tid = saveSummary.optInt("tid");
        int badges = saveSummary.optInt("badges");
        int cap = OBEDIENCE_CAPS[Math.max(0, Math.min(8, badges))];
        tr.addView(label(String.format(Locale.ROOT, "%s  (ID %05d)  ·  Badges: %d/8 (Obedience Lv %d)", ot, tid, badges, cap), 14, p.ink, true));
        if (saveSummary.optBoolean("hard_level_cap")) {
            int nuzCap = saveSummary.optInt("level_cap", 12);
            tr.addView(label(String.format(Locale.ROOT, "Badge Level Cap Active: Lv.%d (%d/8 Badges)", nuzCap, badges), 13, KALOS_GOLD, true));
        }
        tr.addView(label(String.format(Locale.ROOT, "Play Time: %d:%02d:%02d  ·  Money: ₽%,d  ·  BP: %d  ·  Repel: %d steps",
                saveSummary.optInt("played_hours"), saveSummary.optInt("played_minutes"), saveSummary.optInt("played_seconds"),
                saveSummary.optLong("money"), saveSummary.optInt("bp"), saveSummary.optInt("repel_steps")), 12, p.muted, false));
        bodyHost.addView(tr);

        LinearLayout dc = card();
        boolean eggReady = saveSummary.optBoolean("egg_available");
        dc.addView(label(eggReady ? "Kalos Day Care (Route 7) — ★ EGG READY!" : "Kalos Day Care (Route 7)",
                14, eggReady ? KALOS_GOLD : p.ink, true));
        JSONArray dcArr = saveSummary.optJSONArray("daycare");
        if (dcArr != null) {
            for (int i = 0; i < dcArr.length(); i++) {
                JSONObject slot = dcArr.optJSONObject(i);
                if (slot == null) continue;
                if (slot.optBoolean("occupied")) {
                    int spId = slot.optInt("species");
                    JSONObject spObj = speciesById.get(spId);
                    String sName = spObj != null ? spObj.optString("name", "#" + spId) : "#" + spId;
                    dc.addView(label(String.format(Locale.ROOT, "Slot %d: %s (%s) · +%d EXP gained",
                            slot.optInt("slot"), sName, slot.optString("nickname"), slot.optLong("exp_gained")), 12, p.ink, false));
                } else {
                    dc.addView(label("Slot " + slot.optInt("slot") + ": Empty", 12, p.muted, false));
                }
            }
        }
        bodyHost.addView(dc);

        JSONArray party = saveSummary.optJSONArray("party");
        if (party != null) {
            for (int i = 0; i < party.length(); i++) {
                JSONObject mon = party.optJSONObject(i);
                if (mon == null) continue;
                LinearLayout mc = card();
                int spId = mon.optInt("species");
                JSONObject spObj = speciesById.get(spId);
                String sName = spObj != null ? spObj.optString("name", "#" + spId) : "#" + spId;
                boolean isEgg = mon.optBoolean("is_egg");
                boolean shiny = mon.optBoolean("is_shiny");
                String titleStr = (shiny ? "★ " : "") + sName + (isEgg ? " [EGG]" : "  Lv " + mon.optInt("level"));
                mc.addView(label(titleStr, 15, shiny ? KALOS_GOLD : p.ink, true));

                if (isEgg) {
                    int cyc = mon.optInt("egg_cycles");
                    int steps = mon.optInt("egg_steps");
                    int flame = mon.optInt("egg_steps_flame");
                    mc.addView(label(String.format(Locale.ROOT, "Egg Hatch Counter: %d cycles (~%d steps, or ~%d w/ Flame Body)", cyc, steps, flame), 13, KALOS_BLUE, true));
                } else {
                    int natIdx = mon.optInt("nature");
                    String nat = (natIdx >= 0 && natIdx < NATURES.length) ? NATURES[natIdx] : "?";
                    mc.addView(label(String.format(Locale.ROOT, "HP %d/%d  ·  Nature: %s",
                            mon.optInt("hp"), mon.optInt("hp_max"), nat), 12, p.muted, false));
                    JSONArray ivs = mon.optJSONArray("ivs");
                    if (ivs != null && ivs.length() == 6) {
                        mc.addView(label(String.format(Locale.ROOT, "IVs: %d/%d/%d/%d/%d/%d",
                                ivs.optInt(0), ivs.optInt(1), ivs.optInt(2), ivs.optInt(3), ivs.optInt(4), ivs.optInt(5)), 12, p.muted, false));
                    }
                }
                JSONArray mvs = mon.optJSONArray("moves");
                if (mvs != null) {
                    StringBuilder mvLine = new StringBuilder("Moves: ");
                    boolean any = false;
                    for (int m = 0; m < mvs.length(); m++) {
                        int mvId = mvs.optInt(m);
                        if (mvId == 0) continue;
                        if (any) mvLine.append(" / ");
                        any = true;
                        JSONObject mv = moveById.get(mvId);
                        mvLine.append(mv != null ? mv.optString("name", "#" + mvId) : "#" + mvId);
                    }
                    if (any) mc.addView(label(mvLine.toString(), 12, p.ink, false));
                }
                bodyHost.addView(mc);
            }
        }
    }

    private void renderToolsTab() {
        if (gameRunning) {
            renderLivePcBoxCard();
        }

        LinearLayout info = card();
        info.addView(label("PKForge-Safe PC Box & Bag Auto-Sorter", 15, p.ink, true));
        if (saveSummary != null && !saveSummary.has("error")) {
            info.addView(label(String.format(Locale.ROOT, "PC Boxes: %d / %d Pokémon (CRC valid: %s)",
                    saveSummary.optInt("box_occupied"), saveSummary.optInt("box_capacity"),
                    saveSummary.optBoolean("valid") ? "Yes" : "Fixed on sort"), 13, p.ink, false));
            JSONArray pouches = saveSummary.optJSONArray("bag_pouches");
            if (pouches != null) {
                StringBuilder pb = new StringBuilder("Bag: ");
                for (int i = 0; i < pouches.length(); i++) {
                    JSONObject po = pouches.optJSONObject(i);
                    if (po == null) continue;
                    if (i > 0) pb.append(" · ");
                    pb.append(po.optString("name")).append(" ").append(po.optInt("used"));
                }
                info.addView(label(pb.toString(), 12, p.muted, false));
            }
        } else {
            info.addView(label("No in-game save (main) detected yet.", 13, p.muted, false));
        }
        bodyHost.addView(info);

        if (gameRunning) {
            LinearLayout warn = card();
            warn.addView(label("Disk Auto-Sorter (Library Only)", 13, p.muted, true));
            warn.addView(label("Save in-game and open Kalos Companion from the Library to bulk-sort saved disk Boxes/Bag.", 12, p.muted, false));
            bodyHost.addView(warn);
            return;
        }

        LinearLayout boxCard = card();
        boxCard.addView(label("Sort All 31 PC Boxes (Backs up pre_sort_main first)", 14, p.ink, true));
        String[] boxLabels = {"Sort Boxes by National Dex #", "Sort Boxes by EXP (Highest First)", "Sort Boxes (Shiny First)", "Compact Empty Box Slots"};
        for (int i = 0; i < boxLabels.length; i++) {
            final int mode = i;
            Button b = new Button(activity);
            b.setText(boxLabels[i]);
            b.setAllCaps(false);
            b.setBackground(p.button(Palette.SECONDARY));
            b.setTextColor(p.label(p.ink));
            b.setOnClickListener(v -> runSaveMutation(true, mode));
            boxCard.addView(b);
        }
        bodyHost.addView(boxCard);

        LinearLayout bagCard = card();
        bagCard.addView(label("Sort All 5 Bag Pouches", 14, p.ink, true));
        String[] bagLabels = {"Sort Bag by Item ID", "Sort Bag by Quantity (Highest First)", "Compact Bag Slots"};
        for (int i = 0; i < bagLabels.length; i++) {
            final int mode = i;
            Button b = new Button(activity);
            b.setText(bagLabels[i]);
            b.setAllCaps(false);
            b.setBackground(p.button(Palette.SECONDARY));
            b.setTextColor(p.label(p.ink));
            b.setOnClickListener(v -> runSaveMutation(false, mode));
            bagCard.addView(b);
        }
                bodyHost.addView(bagCard);
    }

    private void renderLivePcBoxCard() {
        try {
            String pr = nativeLivePcBoxJson();
            if (pr != null && !pr.isEmpty()) pcBoxObj = new JSONObject(pr);
        } catch (Exception ignored) {
        }
        if (pcBoxObj == null || pcBoxObj.optInt("box_index", -1) != activePcBox
                || pcBoxObj.optJSONArray("slots") == null || pcBoxObj.optJSONArray("slots").length() == 0) {
            nativeRequestPcBox(activePcBox);
            pollPcBoxAsync(6);
        }

        LinearLayout pc = card();
        pc.addView(label("PC Anywhere · Live Box Transfer", 15, KALOS_BLUE, true));

        JSONArray counts = pcBoxObj != null ? pcBoxObj.optJSONArray("occupied_counts") : null;
        int boxUsed = (counts != null && activePcBox < counts.length()) ? counts.optInt(activePcBox) : 0;

        LinearLayout nav = new LinearLayout(activity);
        nav.setGravity(Gravity.CENTER_VERTICAL);
        nav.setPadding(0, dp(4), 0, dp(6));

        Button prev = new Button(activity);
        prev.setText("◀");
        prev.setBackground(p.shape(KALOS_NAVY, KALOS_BLUE, 1, 8));
        prev.setTextColor(0xffffffff);
        prev.setOnClickListener(v -> {
            activePcBox = (activePcBox + 30) % 31;
            nativeRequestPcBox(activePcBox);
            pollPcBoxAsync(6);
            renderTab();
        });
        nav.addView(prev, new LinearLayout.LayoutParams(dp(48), dp(36)));

        TextView boxTitle = label("Box " + (activePcBox + 1) + " / 31  (" + boxUsed + "/30)", 13, p.ink, true);
        boxTitle.setGravity(Gravity.CENTER);
        nav.addView(boxTitle, new LinearLayout.LayoutParams(0, -2, 1f));

        Button next = new Button(activity);
        next.setText("▶");
        next.setBackground(p.shape(KALOS_NAVY, KALOS_BLUE, 1, 8));
        next.setTextColor(0xffffffff);
        next.setOnClickListener(v -> {
            activePcBox = (activePcBox + 1) % 31;
            nativeRequestPcBox(activePcBox);
            pollPcBoxAsync(6);
            renderTab();
        });
        nav.addView(next, new LinearLayout.LayoutParams(dp(48), dp(36)));
        pc.addView(nav);

        boolean safeToEdit = pcBoxObj != null && pcBoxObj.optBoolean("safe_to_edit");
        JSONArray slots = pcBoxObj != null ? pcBoxObj.optJSONArray("slots") : null;
        if (slots == null || slots.length() == 0) {
            pc.addView(label("Loading Box " + (activePcBox + 1) + " from live RAM...", 12, p.muted, false));
            bodyHost.addView(pc);
            return;
        }
        if (!safeToEdit) {
            pc.addView(label("View-only during battles or title screen (swaps enable in overworld).", 12, p.danger, false));
        }

        int shown = 0;
        for (int s = 0; s < slots.length(); s++) {
            JSONObject mon = slots.optJSONObject(s);
            if (mon == null) continue;
            shown++;
            int sp = mon.optInt("species");
            JSONObject spObj = speciesById.get(sp);
            String spName = spObj != null ? spObj.optString("name", "#" + sp) : "#" + sp;
            String nick = mon.optString("nickname", "");
            boolean shiny = mon.optBoolean("is_shiny");
            boolean egg = mon.optBoolean("is_egg");
            int lv = mon.optInt("level", 1);

            LinearLayout row = new LinearLayout(activity);
            row.setOrientation(LinearLayout.VERTICAL);
            row.setBackground(p.shape(p.raised, p.border, 1, 8));
            row.setPadding(dp(10), dp(6), dp(10), dp(6));
            LinearLayout.LayoutParams rlp = new LinearLayout.LayoutParams(-1, -2);
            rlp.setMargins(0, dp(3), 0, dp(3));

            String title = String.format(Locale.ROOT, "#%02d %s%s (%s)%s",
                    s + 1, shiny ? "★ " : "", nick.isEmpty() ? spName : nick, spName,
                    egg ? " [Egg]" : (" Lv." + lv));
            row.addView(label(title, 13, shiny ? KALOS_GOLD : p.ink, true));

            if (safeToEdit) {
                final int boxSlotIdx = s;
                row.setOnClickListener(v -> showPcSlotDialog(boxSlotIdx, title, mon, slots));
            }
            pc.addView(row, rlp);
        }
        if (shown == 0) {
            pc.addView(label("Box " + (activePcBox + 1) + " is empty.", 12, p.muted, false));
        }
        bodyHost.addView(pc);
    }

    private void showPcSlotDialog(int boxSlotIdx, String title, JSONObject mon, JSONArray curSlots) {
        LinearLayout box = new LinearLayout(activity);
        box.setOrientation(LinearLayout.VERTICAL);
        box.setPadding(dp(18), dp(12), dp(18), dp(8));

        JSONArray ivs = mon.optJSONArray("ivs");
        if (ivs != null && ivs.length() == 6) {
            int nIdx = mon.optInt("nature");
            String nat = (nIdx >= 0 && nIdx < NATURES.length) ? NATURES[nIdx] : "?";
            box.addView(label(String.format(Locale.ROOT, "Nature: %s  ·  IVs: %d/%d/%d/%d/%d/%d",
                    nat, ivs.optInt(0), ivs.optInt(1), ivs.optInt(2),
                    ivs.optInt(3), ivs.optInt(4), ivs.optInt(5)), 12, p.muted, false));
        }
        box.addView(label("Swap into active Party slot:", 13, p.ink, true));

        AlertDialog[] holder = new AlertDialog[1];
        JSONArray party = saveSummary != null ? saveSummary.optJSONArray("party") : null;
        if (party != null) {
            for (int i = 0; i < party.length(); i++) {
                JSONObject pm = party.optJSONObject(i);
                if (pm == null) continue;
                int pSp = pm.optInt("species");
                JSONObject pObj = speciesById.get(pSp);
                String pName = pObj != null ? pObj.optString("name", "#" + pSp) : "#" + pSp;
                final int partySlotIdx = i;
                Button btn = new Button(activity);
                btn.setText(String.format(Locale.ROOT, "Slot %d: %s (%s)",
                        i + 1, pName, pm.optBoolean("is_egg") ? "Egg" : ("Lv." + pm.optInt("level"))));
                btn.setAllCaps(false);
                btn.setBackground(p.button(Palette.SECONDARY));
                btn.setTextColor(p.label(p.ink));
                btn.setOnClickListener(v -> {
                    nativePcSwapParty(partySlotIdx, activePcBox, boxSlotIdx);
                    if (holder[0] != null) holder[0].dismiss();
                    pollPcBoxAsync(6);
                });
                box.addView(btn);
            }
        }

        // Offer moving to first empty slot in current box if one exists
        int firstEmpty = -1;
        for (int k = 0; k < curSlots.length(); k++) {
            if (curSlots.isNull(k)) {
                firstEmpty = k;
                break;
            }
        }
        if (firstEmpty >= 0) {
            final int dst = firstEmpty;
            Button mv = new Button(activity);
            mv.setText("Move to Empty Slot #" + (dst + 1) + " in Box " + (activePcBox + 1));
            mv.setAllCaps(false);
            mv.setBackground(p.button(Palette.SECONDARY));
            mv.setTextColor(p.label(p.ink));
            mv.setOnClickListener(v -> {
                nativePcMoveSlot(activePcBox, boxSlotIdx, activePcBox, dst);
                if (holder[0] != null) holder[0].dismiss();
                pollPcBoxAsync(6);
            });
            box.addView(mv);
        }

        ScrollView sc = new ScrollView(activity);
        sc.addView(box);
        AlertDialog d = new AlertDialog.Builder(activity, p.dialogTheme())
                .setTitle(title)
                .setView(sc)
                .setNegativeButton("Cancel", null)
                .create();
        holder[0] = d;
        d.show();
        p.dialog(d, false);
    }

    private void runSaveMutation(boolean isBoxes, int mode) {
        new Thread(() -> {
            String msg;
            try (SaveArchive.Guard ignored = SaveArchive.lock(activity.getFilesDir(), titleId)) {
                SaveArchive.recover(activity.getFilesDir(), titleId);
                File main = SaveManager.findMainSaveFile(activity, titleId);
                if (!main.isFile()) {
                    throw new IllegalStateException("No main save file found yet.");
                }
                byte[] backup = SaveManager.readFileBytes(main);
                File safety = new File(activity.getFilesDir(), "savedata/" + titleId + "/backups/pre_sort_main");
                SaveManager.writeFileAtomic(safety, backup, System.currentTimeMillis());

                String resJson = isBoxes
                        ? nativeSortBoxes(main.getAbsolutePath(), mode)
                        : nativeSortBag(main.getAbsolutePath(), mode);
                JSONObject res = new JSONObject(resJson == null ? "{}" : resJson);
                if (!res.optBoolean("ok", false)) {
                    throw new IllegalStateException(res.optString("error", "Sort failed"));
                }
                msg = res.optString("message", "Sorted cleanly.");
            } catch (Exception e) {
                msg = "Sort aborted: " + e.getMessage();
            }
            String synced = msg.startsWith("Sort aborted:") ? null : SaveManager.syncToExternal(activity, titleId);
            if (synced != null) msg = msg + " · " + synced;
            loadSaveSummarySync();
            final String finalMsg = msg;
            activity.runOnUiThread(() -> {
                Toast.makeText(activity, finalMsg, Toast.LENGTH_LONG).show();
                updateHeaderSubtitle();
                renderTab();
            });
        }, "pokez-sort-save").start();
    }
}
