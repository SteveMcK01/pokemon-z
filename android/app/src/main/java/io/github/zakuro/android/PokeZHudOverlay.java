package io.github.zakuro.android;

import android.app.Activity;
import android.graphics.Color;
import android.graphics.Typeface;
import android.graphics.drawable.GradientDrawable;
import android.text.TextUtils;
import android.util.SparseArray;
import android.view.Gravity;
import android.view.View;
import android.view.WindowManager;
import android.widget.LinearLayout;
import android.widget.ScrollView;
import android.widget.TextView;
import java.io.File;
import java.nio.charset.StandardCharsets;
import java.util.HashSet;
import java.util.Locale;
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
        void openSettings();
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

    private final LinearLayout pipRoot;
    private final LinearLayout battleRoot;
    private final LinearLayout repelRoot;
    private final LinearLayout xMenuRoot;
    private int pipScreen = 0; // 0=MAP, 1=RADAR, 2=EGGS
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
    private boolean megaArmed = false;
    private boolean battleInFightMenu = false;
    private boolean battlePartyOpen = false;
    private boolean xMenuHmOpen = false;

    PokeZHudOverlay(Activity activity, String titleId, HostActions hostActions) {
        this.activity = activity;
        this.titleId = titleId == null ? "" : titleId.toUpperCase(Locale.ROOT);
        this.hostActions = hostActions;
        this.cfg = PokeZConfig.load(activity);
        this.selectedBallId = this.cfg.lastPokeballId;

        this.pipRoot = new LinearLayout(activity);
        this.pipRoot.setOrientation(LinearLayout.VERTICAL);
        this.pipRoot.setVisibility(View.GONE);

        this.pipMapView = new PokeZMapView(activity);
        this.pipMapView.setMiniMode(true);

        this.battleRoot = new LinearLayout(activity);
        this.battleRoot.setOrientation(LinearLayout.VERTICAL);
        this.battleRoot.setVisibility(View.GONE);

        this.repelRoot = new LinearLayout(activity);
        this.repelRoot.setOrientation(LinearLayout.VERTICAL);
        this.repelRoot.setVisibility(View.GONE);

        this.xMenuRoot = new LinearLayout(activity);
        this.xMenuRoot.setOrientation(LinearLayout.VERTICAL);
        this.xMenuRoot.setVisibility(View.GONE);

        loadStaticDataAsync();
    }

    View pipView() {
        return pipRoot;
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

    void reloadConfig() {
        cfg = PokeZConfig.load(activity);
        selectedBallId = cfg.lastPokeballId;
        lastPipShellState = -1;
        renderPip();
        renderBattleDock();
        renderXMenu();
        renderRepelBanner();
    }

    /** Fast UI state poll (160 ms) for crisp Eidos Battle UI & Floating Kalos X-Menu transitions. */
    void tickFastUi() {
        int bits = PokeZCompanion.nativeUiStateBits();
        if (bits != lastUiBits) {
            lastUiBits = bits;
            boolean nextInBattle = (bits & (1 << 0)) != 0;
            boolean nextXMenu = (bits & (1 << 1)) != 0;
            uiInBattle = nextInBattle;
            uiXMenuOpen = nextXMenu;
            uiRawBottomVisible = (bits & (1 << 2)) != 0;
            uiMacroBusy = (bits & (1 << 3)) != 0;
            if (!nextInBattle || uiRawBottomVisible) {
                megaArmed = false;
                battleInFightMenu = false;
                battlePartyOpen = false;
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
            renderPip();
            renderBattleDock();
            renderXMenu();
            renderRepelBanner();
        }
    }

    boolean isLiveMapActive() {
        boolean inBattle = uiInBattle || (lastLiveObj != null && lastLiveObj.optBoolean("in_battle"));
        return cfg.pipEnabled && !cfg.pipCollapsed && pipScreen == 0 && dexReady && !inBattle && !uiXMenuOpen;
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
        if (cfg.pipEnabled && !cfg.pipCollapsed && pipScreen == 0 && !inBattle && dexReady) {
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
            if (!cfg.pipCollapsed && pipScreen == 0 && lastPipShellState == 0
                    && pipRoot.getVisibility() == View.VISIBLE
                    && !uiXMenuOpen
                    && (repelSteps > 0 ? 1 : 0) == (lastPipRepelBadge > 0 ? 1 : 0)
                    && (repelSteps == 0 || repelSteps == lastPipRepelBadge)) {
                updatePipMapHeader();
            } else {
                renderPip();
            }
            renderBattleDock();
            renderXMenu();
            renderRepelBanner();
        } else {
            if (pipRoot.getVisibility() == View.GONE && cfg.pipEnabled && !uiXMenuOpen && !uiInBattle) {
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
                    renderPip();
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

    private void renderPip() {
        pipRoot.removeAllViews();
        pipMapTitleTv = null;
        if (pipMapView.getParent() instanceof android.view.ViewGroup) {
            ((android.view.ViewGroup) pipMapView.getParent()).removeView(pipMapView);
        }
        boolean inBattle = uiInBattle || (lastLiveObj != null && lastLiveObj.optBoolean("in_battle"));
        if (!cfg.pipEnabled || inBattle || uiXMenuOpen || !dexReady) {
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
        if (cfg.pipCollapsed) {
            lastPipShellState = 100;
            String pillLabel = repelSteps > 0 ? ("PiP ▾ · R:" + repelSteps) : "PiP HUD ▾";
            TextView pill = txt(pillLabel, 11, 0xffffffff, true);
            pill.setPadding(dp(10), dp(5), dp(10), dp(5));
            pill.setBackground(boxBg(0xdd18325a, outerBorder, 2, 10));
            pill.setOnClickListener(v -> {
                cfg.pipCollapsed = false;
                try { cfg.save(activity); } catch (Exception ignored) {}
                renderPip();
            });
            pipRoot.addView(pill);
            return;
        }

        pipScreen = Math.max(0, Math.min(2, pipScreen));
        lastPipShellState = pipScreen;

        LinearLayout shell = new LinearLayout(activity);
        shell.setOrientation(LinearLayout.VERTICAL);
        shell.setBackground(boxBg(0xeb0f172a, outerBorder, 2, 12));
        shell.setPadding(dp(8), dp(6), dp(8), dp(8));

        // Header + 3 tabs (MAP / RADAR / EGGS) + collapse button
        LinearLayout top = new LinearLayout(activity);
        top.setGravity(Gravity.CENTER_VERTICAL);
        String[] tabNames = {"MAP", "RADAR", "EGGS"};
        for (int i = 0; i < tabNames.length; i++) {
            final int idx = i;
            TextView tab = txt(tabNames[i], 9, i == pipScreen ? 0xffffffff : 0xff94a3b8, true);
            tab.setPadding(dp(6), dp(3), dp(6), dp(3));
            tab.setBackground(boxBg(i == pipScreen ? KALOS_BLUE : 0xff1e293b, 0, 0, 6));
            tab.setOnClickListener(v -> {
                pipScreen = idx;
                renderPip();
            });
            LinearLayout.LayoutParams tlp = new LinearLayout.LayoutParams(-2, -2);
            tlp.setMarginEnd(dp(3));
            top.addView(tab, tlp);
        }
        View spacer = new View(activity);
        top.addView(spacer, new LinearLayout.LayoutParams(dp(4), 1, 1f));
        if (repelSteps > 0) {
            top.addView(badge("R:" + repelSteps, 0xff0284c7));
        }

        TextView hide = txt("▲", 11, 0xffe2e8f0, true);
        hide.setPadding(dp(8), dp(2), dp(6), dp(2));
        hide.setBackground(boxBg(KALOS_NAVY, 0, 0, 6));
        hide.setOnClickListener(v -> {
            cfg.pipCollapsed = true;
            try { cfg.save(activity); } catch (Exception ignored) {}
            renderPip();
        });
        top.addView(hide);
        shell.addView(top);

        if (pipScreen == 0) {
            LinearLayout mapBox = new LinearLayout(activity);
            mapBox.setOrientation(LinearLayout.VERTICAL);
            mapBox.setPadding(0, dp(5), 0, 0);
            fillPipMap(mapBox);
            shell.addView(mapBox, new LinearLayout.LayoutParams(dp(250), -2));
        } else {
            ScrollView scroller = new ScrollView(activity);
            LinearLayout content = new LinearLayout(activity);
            content.setOrientation(LinearLayout.VERTICAL);
            content.setPadding(0, dp(6), 0, 0);
            scroller.addView(content);
            shell.addView(scroller, new LinearLayout.LayoutParams(dp(250), dp(148)));

            if (pipScreen == 1) {
                fillPipRadar(content);
            } else {
                fillPipEggs(content);
            }
        }
        pipRoot.addView(shell);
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

    private void fillPipRadar(LinearLayout content) {
        int zoneId = lastLiveObj != null ? lastLiveObj.optInt("zone_id", -1) : -1;
        if (zoneId < 0) {
            content.addView(txt("Waiting for Kalos zone...", 11, 0xff94a3b8, false));
            return;
        }
        String loc = zoneNames.get(zoneId);
        if (loc == null || loc.isEmpty()) {
            JSONObject zo = zoneById.get(zoneId);
            loc = zo != null ? zo.optString("loc", "Zone #" + zoneId) : "Zone #" + zoneId;
        }
        content.addView(txt(loc, 12, 0xffffffff, true));
        JSONObject z = zoneById.get(zoneId);
        JSONArray slots = z != null ? z.optJSONArray("slots") : null;
        if (slots == null || slots.length() == 0) {
            content.addView(txt("Town / Interior (no wild spawns)", 11, 0xff94a3b8, false));
            return;
        }
        for (int i = 0; i < slots.length(); i++) {
            JSONObject sl = slots.optJSONObject(i);
            if (sl == null) continue;
            int sp = sl.optInt("sp");
            JSONObject spObj = speciesById.get(sp);
            String name = spObj != null ? spObj.optString("name", "#" + sp) : "#" + sp;
            LinearLayout row = new LinearLayout(activity);
            row.setGravity(Gravity.CENTER_VERTICAL);
            row.setPadding(0, dp(2), 0, dp(2));
            if (caughtSet.contains(sp)) row.addView(badge("C", 0xff16a34a));
            else if (seenSet.contains(sp)) row.addView(badge("S", 0xffd97706));
            else row.addView(badge("N", 0xff2563eb));
            TextView tv = txt(String.format(Locale.ROOT, "%s · %s %d-%d",
                    name, sl.optString("method"), sl.optInt("min"), sl.optInt("max")), 10, 0xffe2e8f0, false);
            tv.setSingleLine(true);
            tv.setEllipsize(TextUtils.TruncateAt.END);
            row.addView(tv);
            content.addView(row);
        }
    }

    private void fillPipEggs(LinearLayout content) {
        boolean eggReady = lastLiveObj != null && lastLiveObj.optBoolean("egg_available");
        content.addView(txt(eggReady ? "★ Day Care: EGG READY!" : "Day Care (Route 7)", 12,
                eggReady ? KALOS_GOLD : 0xffffffff, true));
        JSONArray dc = lastLiveObj != null ? lastLiveObj.optJSONArray("daycare") : null;
        if (dc != null) {
            for (int i = 0; i < dc.length(); i++) {
                JSONObject s = dc.optJSONObject(i);
                if (s == null) continue;
                if (s.optBoolean("occupied")) {
                    int sp = s.optInt("species");
                    JSONObject spObj = speciesById.get(sp);
                    String name = spObj != null ? spObj.optString("name", "#" + sp) : "#" + sp;
                    content.addView(txt("• Slot " + s.optInt("slot") + ": " + name, 10, 0xffcbd5e1, false));
                }
            }
        }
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
                content.addView(txt(String.format(Locale.ROOT, "Egg %s: %dc (~%d / %d⚡)",
                        name, mon.optInt("egg_cycles"), mon.optInt("egg_steps"), mon.optInt("egg_steps_flame")),
                        10, 0xff93c5fd, true));
            }
        }
        if (eggs == 0) content.addView(txt("No Eggs in party", 10, 0xff94a3b8, false));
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
        LinearLayout track = new LinearLayout(activity);
        track.setBackground(boxBg(0xff1e293b, 0xff334155, 1, heightDp));
        float frac = (hpMax > 0) ? Math.max(0f, Math.min(1f, (float) hp / (float) hpMax)) : 0f;
        int fillColor = hpBarColor(hp, hpMax);
        View fill = new View(activity);
        fill.setBackground(boxBg(fillColor, 0, 0, heightDp));
        track.addView(fill, new LinearLayout.LayoutParams(0, -1, Math.max(0.001f, frac)));
        if (frac < 1f) {
            View empty = new View(activity);
            track.addView(empty, new LinearLayout.LayoutParams(0, -1, 1f - frac));
        }
        return track;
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
        if (!inBattle) {
            battleRoot.setVisibility(View.GONE);
            syncTouchable(battleRoot, false);
            return;
        }

        boolean eidosMode = cfg.oneScreenMode && cfg.nativeGen6Ui;
        if (!eidosMode) {
            renderLegacyBattleDock();
            return;
        }

        int outerBorder = (cfg.uiTheme == 0) ? 0xffef4444 : KALOS_BLUE;
        int screenW = activity.getResources().getDisplayMetrics().widthPixels;
        int dockW = Math.max(dp(248), Math.min(dp(360), screenW - dp(24)));

        // If user popped up the raw 3DS bottom screen via PIP or BAG/SWITCH, keep overlay slim
        if (uiRawBottomVisible) {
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
            strip.addView(actionPill("◀ Native UI", KALOS_BLUE, 0xff93c5fd,
                    () -> PokeZCompanion.nativeSetRawBottomScreen(false)));

            battleRoot.addView(strip, new LinearLayout.LayoutParams(-2, -2));
            battleRoot.setVisibility(View.VISIBLE);
            syncTouchable(battleRoot, true);
            return;
        }

        JSONObject pBtl = lastLiveObj != null ? lastLiveObj.optJSONObject("player_battler") : null;
        JSONObject eBtl = lastLiveObj != null ? lastLiveObj.optJSONObject("enemy_battler") : null;
        JSONArray moves = pBtl != null ? pBtl.optJSONArray("moves") : null;
        JSONArray party = lastLiveObj != null ? lastLiveObj.optJSONArray("party") : null;
        int eSp = eBtl != null ? eBtl.optInt("species") : 0;
        JSONObject eObj = (dexReady && eSp > 0) ? speciesById.get(eSp) : null;
        int eT1 = eObj != null ? eObj.optInt("t1", 0) : -1;
        int eT2 = eObj != null ? eObj.optInt("t2", 255) : 255;
        int eAbl = eBtl != null ? eBtl.optInt("ability", 0) : 0;

        LinearLayout dock = new LinearLayout(activity);
        dock.setOrientation(LinearLayout.VERTICAL);
        dock.setBackground(boxBg(0xed0b1324, outerBorder, 2, 14));
        dock.setPadding(dp(9), dp(7), dp(9), dp(7));

        // 1. Clean Header (pure game info — ZERO A/B/3DS clutter)
        LinearLayout foeRow = new LinearLayout(activity);
        foeRow.setGravity(Gravity.CENTER_VERTICAL);
        foeRow.setPadding(0, 0, 0, dp(5));
        if (eBtl != null && eObj != null) {
            boolean liveKnown = !lastLiveObj.isNull("enemy_caught");
            boolean isCaught = liveKnown ? lastLiveObj.optBoolean("enemy_caught") : caughtSet.contains(eSp);
            if (isCaught) foeRow.addView(badge("C", 0xff16a34a));
            else if (seenSet.contains(eSp)) foeRow.addView(badge("S", 0xffd97706));
            else foeRow.addView(badge("NEW", 0xff2563eb));

            String eName = (eBtl.optBoolean("is_shiny") ? "★ " : "")
                    + eObj.optString("name", "#" + eSp) + " Lv." + eBtl.optInt("level");
            TextView foeTv = txt(eName + " ", 11, 0xffffffff, true);
            foeTv.setSingleLine(true);
            foeTv.setEllipsize(TextUtils.TruncateAt.END);
            foeRow.addView(foeTv, new LinearLayout.LayoutParams(0, -2, 1f));

            if (eT1 >= 0 && eT1 < TYPE_SHORT.length) foeRow.addView(badge(TYPE_SHORT[eT1], TYPE_COLORS[eT1]));
            if (eT2 >= 0 && eT2 < TYPE_SHORT.length && eT2 != eT1) foeRow.addView(badge(TYPE_SHORT[eT2], TYPE_COLORS[eT2]));
            if (lastLiveObj.optBoolean("hard_level_cap")) {
                foeRow.addView(badge("CAP " + lastLiveObj.optInt("level_cap", 12), 0xffd97706));
            }
        } else {
            foeRow.addView(badge("BATTLE", KALOS_BLUE));
            String leadLabel = "Tap battlefield to advance";
            if (pBtl != null) {
                int pSp = pBtl.optInt("species");
                JSONObject pObj = speciesById.get(pSp);
                String pName = pObj != null ? pObj.optString("name", "#" + pSp) : ("#" + pSp);
                leadLabel = pName + " · " + pBtl.optInt("hp") + "/" + Math.max(1, pBtl.optInt("hp_max", 1)) + " HP";
            }
            TextView infoTv = txt(leadLabel, 10, 0xffe2e8f0, true);
            infoTv.setSingleLine(true);
            infoTv.setEllipsize(TextUtils.TruncateAt.END);
            foeRow.addView(infoTv, new LinearLayout.LayoutParams(0, -2, 1f));
        }
        if (uiMacroBusy) {
            foeRow.addView(badge("SENDING…", 0xffd97706));
        }
        dock.addView(foeRow);

        // 2. Corner Cluster Body: Main Commands | Fight 4-Moves | Inline Party
        if (battleInFightMenu) {
            int moveCount = moves != null ? Math.min(4, moves.length()) : 0;
            int cardsCount = moveCount > 0 ? moveCount : 4;
            LinearLayout movesGrid = new LinearLayout(activity);
            movesGrid.setOrientation(LinearLayout.VERTICAL);
            LinearLayout curRow = null;
            for (int i = 0; i < cardsCount; i++) {
                if (curRow == null || i % 2 == 0) {
                    curRow = new LinearLayout(activity);
                    curRow.setOrientation(LinearLayout.HORIZONTAL);
                    if (i > 0) curRow.setPadding(0, dp(4), 0, 0);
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
                chip.setOrientation(LinearLayout.VERTICAL);
                chip.setBackground(boxBg(blendColor(0xff0f172a, typeColor, 0.30f), typeColor, 1, 8));
                chip.setPadding(dp(7), dp(5), dp(7), dp(5));
                chip.setOnClickListener(v -> {
                    int code = (megaArmed ? 11 : 1) + slotIdx;
                    megaArmed = false;
                    battleInFightMenu = false;
                    battlePartyOpen = false;
                    PokeZCompanion.nativeUiAction(code);
                    renderBattleDock();
                });

                TextView nm = txt(mvName, 11, 0xffffffff, true);
                nm.setSingleLine(true);
                nm.setEllipsize(TextUtils.TruncateAt.END);
                chip.addView(nm);

                LinearLayout meta = new LinearLayout(activity);
                meta.setGravity(Gravity.CENTER_VERTICAL);
                meta.setPadding(0, dp(2), 0, 0);
                if (mvMeta != null && mvType >= 0 && mvType < TYPE_SHORT.length) {
                    meta.addView(badge(TYPE_SHORT[mvType], TYPE_COLORS[mvType]));
                    String catTag = (mvCat == 0) ? "STA" : (mvCat == 2 ? "SPC" : "PHY");
                    meta.addView(badge(catTag, 0xff334155));
                    if (mvCat == 0) {
                        meta.addView(badge("STAT", 0xff475569));
                    } else if (eObj != null) {
                        float mult = PokeZCompanion.nativeMoveEffectiveness(mvType, eT1, eT2 == 255 ? -1 : eT2, eAbl, false);
                        meta.addView(effectBadge(mult));
                    }
                }
                View msp = new View(activity);
                meta.addView(msp, new LinearLayout.LayoutParams(dp(2), 1, 1f));
                if (mvPpMax > 0) {
                    meta.addView(txt(String.format(Locale.ROOT, "%d/%d", mvPp, mvPpMax), 9, 0xffe2e8f0, true));
                }
                chip.addView(meta);

                LinearLayout.LayoutParams clp = new LinearLayout.LayoutParams(0, -2, 1f);
                if (i % 2 > 0) clp.setMarginStart(dp(4));
                curRow.addView(chip, clp);
            }
            dock.addView(movesGrid);

            LinearLayout fBar = new LinearLayout(activity);
            fBar.setOrientation(LinearLayout.HORIZONTAL);
            fBar.setPadding(0, dp(6), 0, 0);
            TextView megaBtn = actionPill(megaArmed ? "✦ MEGA ARMED" : "✦ Mega Evolution",
                    megaArmed ? 0xff7c3aed : 0xff1e293b,
                    megaArmed ? KALOS_GOLD : 0xff6d28d9,
                    () -> {
                        megaArmed = !megaArmed;
                        renderBattleDock();
                    });
            fBar.addView(megaBtn, new LinearLayout.LayoutParams(0, -2, 1f));

            TextView backBtn = actionPill("◀ Back", 0xff334155, 0xff64748b, () -> {
                battleInFightMenu = false;
                renderBattleDock();
            });
            LinearLayout.LayoutParams blp = new LinearLayout.LayoutParams(-2, -2);
            blp.setMarginStart(dp(5));
            fBar.addView(backBtn, blp);
            dock.addView(fBar);
        } else if (battlePartyOpen) {
            if (party != null && party.length() > 0) {
                LinearLayout pGrid = new LinearLayout(activity);
                pGrid.setOrientation(LinearLayout.VERTICAL);
                for (int r = 0; r < 2; r++) {
                    if (r * 3 >= party.length()) break;
                    LinearLayout row = new LinearLayout(activity);
                    row.setOrientation(LinearLayout.HORIZONTAL);
                    if (r > 0) row.setPadding(0, dp(4), 0, 0);
                    for (int c = 0; c < 3; c++) {
                        int idx = r * 3 + c;
                        if (idx < party.length()) {
                            JSONObject mon = party.optJSONObject(idx);
                            boolean isEgg = mon != null && mon.optBoolean("is_egg");
                            int sp = mon != null ? mon.optInt("species") : 0;
                            int hp = mon != null ? mon.optInt("hp") : 0;
                            int hpMax = mon != null ? Math.max(1, mon.optInt("hp_max", 1)) : 1;
                            JSONObject spObj = speciesById.get(sp);
                            String monName = isEgg ? "Egg" : (spObj != null ? spObj.optString("name", "#" + sp) : ("#" + sp));
                            LinearLayout card = new LinearLayout(activity);
                            card.setOrientation(LinearLayout.VERTICAL);
                            card.setPadding(dp(5), dp(4), dp(5), dp(4));
                            card.setBackground(boxBg(hp == 0 && !isEgg ? 0xff1f1215 : 0xff172554,
                                    hp == 0 && !isEgg ? 0xff7f1d1d : 0xff3b82f6, 1, 7));
                            if (!isEgg && hp > 0) {
                                card.setOnClickListener(v -> {
                                    battlePartyOpen = false;
                                    PokeZCompanion.nativeUiAction(21);
                                    renderBattleDock();
                                });
                            }
                            TextView nTv = txt(monName, 9, hp == 0 && !isEgg ? 0xfffca5a5 : 0xfff8fafc, true);
                            nTv.setSingleLine(true);
                            nTv.setEllipsize(TextUtils.TruncateAt.END);
                            card.addView(nTv);
                            card.addView(txt(isEgg ? "EGG" : ("Lv" + mon.optInt("level") + " · " + hp + "/" + hpMax), 8, 0xffcbd5e1, false));
                            if (!isEgg) {
                                LinearLayout hpBar = makeHpBar(hp, hpMax, 3);
                                LinearLayout.LayoutParams hlp = new LinearLayout.LayoutParams(-1, dp(3));
                                hlp.topMargin = dp(2);
                                card.addView(hpBar, hlp);
                            }
                            LinearLayout.LayoutParams clp = new LinearLayout.LayoutParams(0, -2, 1f);
                            if (c > 0) clp.setMarginStart(dp(4));
                            row.addView(card, clp);
                        } else {
                            View empty = new View(activity);
                            LinearLayout.LayoutParams elp = new LinearLayout.LayoutParams(0, 1, 1f);
                            if (c > 0) elp.setMarginStart(dp(4));
                            row.addView(empty, elp);
                        }
                    }
                    pGrid.addView(row);
                }
                dock.addView(pGrid);
            } else {
                dock.addView(txt("Loading party…", 10, 0xff94a3b8, false));
            }

            LinearLayout pAct = new LinearLayout(activity);
            pAct.setOrientation(LinearLayout.HORIZONTAL);
            pAct.setPadding(0, dp(6), 0, 0);
            TextView swBtn = actionPill("Open 3DS Switch Screen", 0xff15803d, 0xff4ade80, () -> {
                battlePartyOpen = false;
                PokeZCompanion.nativeUiAction(21);
            });
            pAct.addView(swBtn, new LinearLayout.LayoutParams(0, -2, 1f));
            TextView backBtn = actionPill("◀ Back", 0xff334155, 0xff64748b, () -> {
                battlePartyOpen = false;
                renderBattleDock();
            });
            LinearLayout.LayoutParams blp = new LinearLayout.LayoutParams(-2, -2);
            blp.setMarginStart(dp(5));
            pAct.addView(backBtn, blp);
            dock.addView(pAct);
        } else {
            // Main Command View: Clear FIGHT / BAG / POKÉMON + Quick-Throw & RUN
            int moveCount = moves != null ? Math.min(4, moves.length()) : 0;
            String fightTitle = moveCount > 0 ? ("⚔ FIGHT  (" + moveCount + " Moves)") : "⚔ FIGHT";
            TextView fightBtn = txt(fightTitle, 13, 0xffffffff, true);
            fightBtn.setGravity(Gravity.CENTER);
            fightBtn.setPadding(dp(10), dp(9), dp(10), dp(9));
            fightBtn.setBackground(boxBg(0xffdc2626, 0xfffca5a5, 1, 10));
            fightBtn.setOnClickListener(v -> {
                battleInFightMenu = true;
                battlePartyOpen = false;
                renderBattleDock();
            });
            dock.addView(fightBtn, new LinearLayout.LayoutParams(-1, -2));

            LinearLayout midRow = new LinearLayout(activity);
            midRow.setOrientation(LinearLayout.HORIZONTAL);
            midRow.setPadding(0, dp(5), 0, 0);
            TextView bagBtn = actionPill("BAG", 0xffb45309, 0xfffbbf24, () -> PokeZCompanion.nativeUiAction(20));
            bagBtn.setTextSize(11);
            bagBtn.setPadding(dp(8), dp(7), dp(8), dp(7));
            TextView partyBtn = actionPill("POKÉMON", 0xff15803d, 0xff4ade80, () -> {
                battlePartyOpen = true;
                battleInFightMenu = false;
                renderBattleDock();
            });
            partyBtn.setTextSize(11);
            partyBtn.setPadding(dp(8), dp(7), dp(8), dp(7));
            midRow.addView(bagBtn, new LinearLayout.LayoutParams(0, -2, 1f));
            LinearLayout.LayoutParams plp = new LinearLayout.LayoutParams(0, -2, 1f);
            plp.setMarginStart(dp(5));
            midRow.addView(partyBtn, plp);
            dock.addView(midRow);

            LinearLayout botRow = new LinearLayout(activity);
            botRow.setOrientation(LinearLayout.HORIZONTAL);
            botRow.setGravity(Gravity.CENTER_VERTICAL);
            botRow.setPadding(0, dp(5), 0, 0);

            JSONArray balls = lastLiveObj != null ? lastLiveObj.optJSONArray("pokeballs") : null;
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

                TextView prevBtn = actionPill("◀", KALOS_NAVY, 0xff334155, null);
                final int curIdxFinal = selIdx;
                prevBtn.setOnClickListener(v -> cycleSelectedBall(balls, curIdxFinal, -1));
                prevBtn.setPadding(dp(7), dp(5), dp(7), dp(5));
                botRow.addView(prevBtn);

                LinearLayout ballPill = new LinearLayout(activity);
                ballPill.setGravity(Gravity.CENTER_VERTICAL);
                ballPill.setBackground(boxBg(0xff1e293b, 0xff334155, 1, 7));
                ballPill.setPadding(dp(6), dp(4), dp(6), dp(4));

                View dot = new View(activity);
                dot.setBackground(boxBg(ballDotColor(chosenId), 0xffffffff, 1, 5));
                LinearLayout.LayoutParams dlp = new LinearLayout.LayoutParams(dp(9), dp(9));
                dlp.setMarginEnd(dp(4));
                ballPill.addView(dot, dlp);

                TextView bNameTv = txt(ballName + " ×" + chosenQty, 9, 0xfff8fafc, true);
                bNameTv.setSingleLine(true);
                bNameTv.setEllipsize(TextUtils.TruncateAt.END);
                ballPill.addView(bNameTv);

                LinearLayout.LayoutParams bplp = new LinearLayout.LayoutParams(0, -2, 1f);
                bplp.setMarginStart(dp(3));
                bplp.setMarginEnd(dp(3));
                botRow.addView(ballPill, bplp);

                TextView nextBtn = actionPill("▶", KALOS_NAVY, 0xff334155, null);
                nextBtn.setOnClickListener(v -> cycleSelectedBall(balls, curIdxFinal, 1));
                nextBtn.setPadding(dp(7), dp(5), dp(7), dp(5));
                botRow.addView(nextBtn);

                TextView throwBtn = actionPill("THROW", 0xffdc2626, 0xfffca5a5,
                        () -> PokeZCompanion.nativeQuickThrowBall(chosenId));
                LinearLayout.LayoutParams tlp = new LinearLayout.LayoutParams(-2, -2);
                tlp.setMarginStart(dp(4));
                botRow.addView(throwBtn, tlp);
            } else {
                botRow.addView(new View(activity), new LinearLayout.LayoutParams(0, 1, 1f));
            }

            TextView runBtn = actionPill("RUN", KALOS_BLUE, 0xff93c5fd, () -> PokeZCompanion.nativeUiAction(22));
            LinearLayout.LayoutParams rlp = new LinearLayout.LayoutParams(-2, -2);
            rlp.setMarginStart(dp(4));
            botRow.addView(runBtn, rlp);
            dock.addView(botRow);
        }

        battleRoot.addView(dock, new LinearLayout.LayoutParams(dockW, -2));
        battleRoot.setVisibility(View.VISIBLE);
        syncTouchable(battleRoot, true);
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
        if (!cfg.oneScreenMode || !cfg.nativeGen6Ui || !uiXMenuOpen || inBattle || uiRawBottomVisible || !dexReady) {
            xMenuRoot.setVisibility(View.GONE);
            syncTouchable(xMenuRoot, false);
            return;
        }

        int outerBorder = (cfg.uiTheme == 0) ? 0xffef4444 : 0xff60a5fa;
        int screenW = activity.getResources().getDisplayMetrics().widthPixels;
        int screenH = activity.getResources().getDisplayMetrics().heightPixels;
        int cardW = Math.max(dp(248), Math.min(dp(335), screenW - dp(24)));
        int maxCardH = Math.max(dp(240), screenH - dp(108));

        ScrollView scrollWrap = new ScrollView(activity);
        scrollWrap.setVerticalScrollBarEnabled(false);

        LinearLayout card = new LinearLayout(activity);
        card.setOrientation(LinearLayout.VERTICAL);
        card.setBackground(boxBg(0xf20b1324, outerBorder, 2, 14));
        card.setPadding(dp(11), dp(9), dp(11), dp(9));

        // 1. Kalos X-Menu Header
        LinearLayout hdr = new LinearLayout(activity);
        hdr.setGravity(Gravity.CENTER_VERTICAL);
        hdr.setPadding(0, 0, 0, dp(6));

        hdr.addView(txt("KALOS X-MENU", 13, 0xffffffff, true));
        int zoneId = lastLiveObj != null ? lastLiveObj.optInt("zone_id", -1) : -1;
        String loc = zoneId >= 0 ? zoneNames.get(zoneId) : null;
        if (loc != null && !loc.isEmpty()) {
            TextView zTv = txt(" · " + loc, 10, 0xff93c5fd, false);
            zTv.setSingleLine(true);
            zTv.setEllipsize(TextUtils.TruncateAt.END);
            hdr.addView(zTv, new LinearLayout.LayoutParams(0, -2, 1f));
        } else {
            hdr.addView(new View(activity), new LinearLayout.LayoutParams(dp(6), 1, 1f));
        }
        int badges = lastLiveObj != null ? lastLiveObj.optInt("badges", 0) : 0;
        hdr.addView(badge("★ " + badges + "/8", 0xffd97706));

        TextView closeBtn = actionPill("✕", KALOS_NAVY, 0xff475569, () -> PokeZCompanion.nativeUiAction(46));
        closeBtn.setPadding(dp(9), dp(3), dp(9), dp(3));
        hdr.addView(closeBtn);
        card.addView(hdr);

        // 2. Live 6-Slot Party Grid (2x3)
        JSONArray party = lastLiveObj != null ? lastLiveObj.optJSONArray("party") : null;
        if (party != null && party.length() > 0) {
            LinearLayout pGrid = new LinearLayout(activity);
            pGrid.setOrientation(LinearLayout.VERTICAL);
            pGrid.setPadding(0, 0, 0, dp(7));
            for (int r = 0; r < 2; r++) {
                if (r * 3 >= party.length()) break;
                LinearLayout row = new LinearLayout(activity);
                row.setOrientation(LinearLayout.HORIZONTAL);
                if (r > 0) row.setPadding(0, dp(4), 0, 0);
                for (int c = 0; c < 3; c++) {
                    int idx = r * 3 + c;
                    if (idx < party.length()) {
                        JSONObject mon = party.optJSONObject(idx);
                        boolean isEgg = mon != null && mon.optBoolean("is_egg");
                        int sp = mon != null ? mon.optInt("species") : 0;
                        int hp = mon != null ? mon.optInt("hp") : 0;
                        int hpMax = mon != null ? Math.max(1, mon.optInt("hp_max", 1)) : 1;
                        boolean shiny = mon != null && mon.optBoolean("is_shiny");
                        JSONObject spObj = speciesById.get(sp);
                        String nm = isEgg ? "Egg" : (shiny ? "★ " : "") + (spObj != null ? spObj.optString("name", "#" + sp) : "#" + sp);
                        LinearLayout slotCard = new LinearLayout(activity);
                        slotCard.setOrientation(LinearLayout.VERTICAL);
                        slotCard.setBackground(boxBg(0xff172554, 0xff3b82f6, 1, 7));
                        slotCard.setPadding(dp(6), dp(4), dp(6), dp(4));
                        slotCard.setOnClickListener(v -> PokeZCompanion.nativeUiAction(41));

                        TextView nmTv = txt(nm, 9, 0xfff8fafc, true);
                        nmTv.setSingleLine(true);
                        nmTv.setEllipsize(TextUtils.TruncateAt.END);
                        slotCard.addView(nmTv);

                        String sub = isEgg ? (mon.optInt("egg_steps") + " steps")
                                : ("Lv" + mon.optInt("level") + " · " + hp + "/" + hpMax);
                        slotCard.addView(txt(sub, 8, 0xffcbd5e1, false));
                        if (!isEgg) {
                            LinearLayout hpBar = makeHpBar(hp, hpMax, 3);
                            LinearLayout.LayoutParams hlp = new LinearLayout.LayoutParams(-1, dp(3));
                            hlp.topMargin = dp(2);
                            slotCard.addView(hpBar, hlp);
                        }
                        LinearLayout.LayoutParams slp = new LinearLayout.LayoutParams(0, -2, 1f);
                        if (c > 0) slp.setMarginStart(dp(4));
                        row.addView(slotCard, slp);
                    } else {
                        View empty = new View(activity);
                        LinearLayout.LayoutParams elp = new LinearLayout.LayoutParams(0, 1, 1f);
                        if (c > 0) elp.setMarginStart(dp(4));
                        row.addView(empty, elp);
                    }
                }
                pGrid.addView(row);
            }
            card.addView(pGrid);
        }

        // 3. 3DS Core Menu Icons (Pokédex, Pokémon, Bag, Trainer Card, Save, Options)
        String[] coreLabels = {"Pokédex", "Pokémon", "Bag", "Trainer Card", "Save Game", "Options"};
        int[] coreBg = {0xffb91c1c, 0xff15803d, 0xffb45309, 0xff1d4ed8, 0xff0369a1, 0xff334155};
        int[] coreStroke = {0xfff87171, 0xff4ade80, 0xfffbbf24, 0xff60a5fa, 0xff38bdf8, 0xff94a3b8};
        for (int r = 0; r < 2; r++) {
            LinearLayout row = new LinearLayout(activity);
            row.setOrientation(LinearLayout.HORIZONTAL);
            if (r > 0) row.setPadding(0, dp(4), 0, 0);
            for (int c = 0; c < 3; c++) {
                final int slot = r * 3 + c;
                TextView btn = actionPill(coreLabels[slot], coreBg[slot], coreStroke[slot],
                        () -> PokeZCompanion.nativeUiAction(40 + slot));
                btn.setPadding(dp(6), dp(7), dp(6), dp(7));
                LinearLayout.LayoutParams blp = new LinearLayout.LayoutParams(0, -2, 1f);
                if (c > 0) blp.setMarginStart(dp(4));
                row.addView(btn, blp);
            }
            card.addView(row);
        }

        // 4. Native Pokémon Z Tools (PC Anywhere, Wardrobe, Companion, HM Moves, Settings, 3DS Amie/PSS)
        LinearLayout toolsRow1 = new LinearLayout(activity);
        toolsRow1.setOrientation(LinearLayout.HORIZONTAL);
        toolsRow1.setPadding(0, dp(7), 0, 0);
        TextView pcBtn = actionPill("PC Anywhere", KALOS_NAVY, 0xff3b82f6, () -> {
            PokeZCompanion.nativeUiAction(46);
            if (hostActions != null) hostActions.openCompanion(4);
        });
        TextView wardBtn = actionPill("Wardrobe", KALOS_NAVY, 0xff3b82f6, () -> {
            PokeZCompanion.nativeUiAction(46);
            if (hostActions != null) hostActions.openWardrobe();
        });
        TextView compBtn = actionPill("Companion", KALOS_NAVY, 0xff3b82f6, () -> {
            PokeZCompanion.nativeUiAction(46);
            if (hostActions != null) hostActions.openCompanion(0);
        });
        toolsRow1.addView(pcBtn, new LinearLayout.LayoutParams(0, -2, 1f));
        LinearLayout.LayoutParams wlp = new LinearLayout.LayoutParams(0, -2, 1f);
        wlp.setMarginStart(dp(4));
        toolsRow1.addView(wardBtn, wlp);
        LinearLayout.LayoutParams clp = new LinearLayout.LayoutParams(0, -2, 1f);
        clp.setMarginStart(dp(4));
        toolsRow1.addView(compBtn, clp);
        card.addView(toolsRow1);

        LinearLayout toolsRow2 = new LinearLayout(activity);
        toolsRow2.setOrientation(LinearLayout.HORIZONTAL);
        toolsRow2.setPadding(0, dp(4), 0, 0);
        TextView hmBtn = actionPill(xMenuHmOpen ? "HM Moves ▲" : "HM Moves ▾",
                xMenuHmOpen ? KALOS_BLUE : 0xff1e293b, 0xff38bdf8, () -> {
                    xMenuHmOpen = !xMenuHmOpen;
                    renderXMenu();
                });
        TextView setBtn = actionPill("Settings", 0xff1e293b, 0xff64748b, () -> {
            PokeZCompanion.nativeUiAction(46);
            if (hostActions != null) hostActions.openSettings();
        });
        TextView rawBtn = actionPill("3DS (Amie/PSS)", 0xff334155, 0xff94a3b8,
                () -> PokeZCompanion.nativeUiAction(47));
        toolsRow2.addView(hmBtn, new LinearLayout.LayoutParams(0, -2, 1f));
        LinearLayout.LayoutParams slp = new LinearLayout.LayoutParams(0, -2, 1f);
        slp.setMarginStart(dp(4));
        toolsRow2.addView(setBtn, slp);
        LinearLayout.LayoutParams rlp = new LinearLayout.LayoutParams(0, -2, 1f);
        rlp.setMarginStart(dp(4));
        toolsRow2.addView(rawBtn, rlp);
        card.addView(toolsRow2);

        if (xMenuHmOpen) {
            LinearLayout hmDrawer = new LinearLayout(activity);
            hmDrawer.setOrientation(LinearLayout.VERTICAL);
            hmDrawer.setBackground(boxBg(0xff0f172a, 0xff334155, 1, 8));
            hmDrawer.setPadding(dp(6), dp(6), dp(6), dp(6));
            LinearLayout.LayoutParams hdlp = new LinearLayout.LayoutParams(-1, -2);
            hdlp.topMargin = dp(5);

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
                        if (hmIds[idx] == 19) {
                            PokeZCompanion.nativeUiAction(41);
                        }
                    });
                    b.setPadding(dp(4), dp(4), dp(4), dp(4));
                    LinearLayout.LayoutParams blp = new LinearLayout.LayoutParams(0, -2, 1f);
                    if (c > 0) blp.setMarginStart(dp(3));
                    hmRow.addView(b, blp);
                }
                hmDrawer.addView(hmRow);
            }
            JSONObject borrow = lastLiveObj.optJSONObject("active_field_borrow");
            if (borrow != null) {
                LinearLayout bRow = new LinearLayout(activity);
                bRow.setGravity(Gravity.CENTER_VERTICAL);
                bRow.setPadding(0, dp(4), 0, 0);
                bRow.addView(txt("Active: " + borrow.optString("move_name") + " (" + borrow.optInt("seconds_left") + "s)",
                        9, 0xfffbbf24, true), new LinearLayout.LayoutParams(0, -2, 1f));
                bRow.addView(actionPill("Restore", 0xffb91c1c, 0xfffca5a5, PokeZCompanion::nativeRestoreFieldMove));
                hmDrawer.addView(bRow);
            }
            card.addView(hmDrawer, hdlp);
        }

        scrollWrap.addView(card, new LinearLayout.LayoutParams(cardW, -2));
        card.measure(
                View.MeasureSpec.makeMeasureSpec(cardW, View.MeasureSpec.EXACTLY),
                View.MeasureSpec.makeMeasureSpec(0, View.MeasureSpec.UNSPECIFIED));
        int desiredH = card.getMeasuredHeight();
        int finalH = desiredH > maxCardH ? maxCardH : -2;
        xMenuRoot.addView(scrollWrap, new LinearLayout.LayoutParams(cardW, finalH));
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
        if (cfg.repelMode != 1 || inBattle || lastLiveObj == null || !lastLiveObj.optBoolean("repel_prompt")) {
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
}
