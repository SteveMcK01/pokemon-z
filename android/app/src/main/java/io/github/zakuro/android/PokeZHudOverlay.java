package io.github.zakuro.android;

import android.app.Activity;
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

    private final Activity activity;
    private final String titleId;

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

    PokeZHudOverlay(Activity activity, String titleId) {
        this.activity = activity;
        this.titleId = titleId == null ? "" : titleId.toUpperCase(Locale.ROOT);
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

    void reloadConfig() {
        cfg = PokeZConfig.load(activity);
        selectedBallId = cfg.lastPokeballId;
        lastPipShellState = -1;
        renderPip();
        renderBattleDock();
        renderRepelBanner();
    }

    boolean isLiveMapActive() {
        boolean inBattle = lastLiveObj != null && lastLiveObj.optBoolean("in_battle");
        return cfg.pipEnabled && !cfg.pipCollapsed && pipScreen == 0 && dexReady && !inBattle;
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
                    && (repelSteps > 0 ? 1 : 0) == (lastPipRepelBadge > 0 ? 1 : 0)
                    && (repelSteps == 0 || repelSteps == lastPipRepelBadge)) {
                updatePipMapHeader();
            } else {
                renderPip();
            }
            renderBattleDock();
            renderRepelBanner();
        } else {
            if (pipRoot.getVisibility() == View.GONE && cfg.pipEnabled) {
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
        boolean inBattle = lastLiveObj != null && lastLiveObj.optBoolean("in_battle");
        if (!cfg.pipEnabled || inBattle || !dexReady) {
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

    private void renderBattleDock() {
        battleRoot.removeAllViews();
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
