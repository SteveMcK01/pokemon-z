package io.github.zakuro.android;

import android.app.Activity;
import android.content.Context;
import android.graphics.Bitmap;
import android.graphics.Typeface;
import android.graphics.drawable.GradientDrawable;
import android.os.Handler;
import android.os.Looper;
import android.text.Editable;
import android.text.TextUtils;
import android.text.TextWatcher;
import android.util.SparseArray;
import android.view.Gravity;
import android.view.MotionEvent;
import android.view.View;
import android.view.ViewGroup;
import android.view.inputmethod.InputMethodManager;
import android.widget.AdapterView;
import android.widget.ArrayAdapter;
import android.widget.BaseAdapter;
import android.widget.EditText;
import android.widget.HorizontalScrollView;
import android.widget.ImageView;
import android.widget.LinearLayout;
import android.widget.ListView;
import android.widget.ScrollView;
import android.widget.Spinner;
import android.widget.TextView;
import java.util.ArrayList;
import java.util.HashSet;
import java.util.LinkedHashMap;
import java.util.List;
import java.util.Locale;
import java.util.Map;
import java.util.Set;
import java.util.concurrent.atomic.AtomicBoolean;
import org.json.JSONArray;
import org.json.JSONObject;

/**
 * Shared 3-Column Pokédex + 40/60 Deep-Dive Entry Summary component:
 * - {@code progressionGated == true} (X-Menu Pokédex): Regular XY Pokédex (hides unseen, partial info for seen, full info for caught).
 * - {@code progressionGated == false} (Companion National Pokédex): Full 721 reference database.
 */
final class PokeZDexPanel {
    static final class PreEvoEdge {
        final int fromSpecies;
        final int method;
        final int arg;

        PreEvoEdge(int fromSpecies, int method, int arg) {
            this.fromSpecies = fromSpecies;
            this.method = method;
            this.arg = arg;
        }
    }

    private static final int KALOS_NAVY = 0xff18325a;
    private static final int KALOS_BLUE = 0xff2563eb;
    private static final int KALOS_CYAN = 0xff38bdf8;
    private static final int KALOS_GOLD = 0xffeab308;
    private static final int SEEN_AMBER = 0xffd97706;
    private static final int STROKE_SUB = 0xff28426e;

    private static final String[] TYPE_NAMES = {
        "Normal", "Fighting", "Flying", "Poison", "Ground", "Rock", "Bug", "Ghost", "Steel",
        "Fire", "Water", "Grass", "Electric", "Psychic", "Ice", "Dragon", "Dark", "Fairy"
    };
    private static final int[] TYPE_COLORS = {
        0xffa8a77a, 0xffc22e28, 0xffa98ff3, 0xffa33ea1, 0xffe2bf65, 0xffb6a136,
        0xffa6b91a, 0xff735797, 0xffb7b7ce, 0xffee8130, 0xff6390f0, 0xff7ac74c,
        0xfff7d02c, 0xfff95587, 0xff96d9d6, 0xff6f35fc, 0xff705746, 0xffd685ad
    };

    private static final class DexRowHolder {
        final ImageView icon;
        final TextView label;
        final ImageView statusIcon;

        DexRowHolder(ImageView icon, TextView label, ImageView statusIcon) {
            this.icon = icon;
            this.label = label;
            this.statusIcon = statusIcon;
        }
    }

    private static final class SpawnRowData {
        final String loc;
        final String method;
        final int minLv;
        final int maxLv;
        final int chancePct;

        SpawnRowData(String loc, String method, int minLv, int maxLv, int chancePct) {
            this.loc = loc;
            this.method = method;
            this.minLv = minLv;
            this.maxLv = maxLv;
            this.chancePct = chancePct;
        }
    }

    private final Activity activity;
    private final boolean progressionGated;
    private final Handler handler = new Handler(Looper.getMainLooper());
    private final Runnable onRenderRequest;

    private JSONObject dexRoot;
    private List<JSONObject> allSpecies = new ArrayList<>();
    private SparseArray<JSONObject> speciesById = new SparseArray<>();
    private SparseArray<JSONObject> zoneById = new SparseArray<>();
    private SparseArray<List<PreEvoEdge>> preEvosById = new SparseArray<>();
    private List<String> abilityNames = new ArrayList<>();
    private List<String> itemNames = new ArrayList<>();
    private Set<Integer> caughtSet = new HashSet<>();
    private Set<Integer> seenSet = new HashSet<>();

    private int selectedSpeciesId = 653;
    private boolean entrySummaryMode = false;
    private boolean shinyToggle = false;
    private boolean femaleToggle = false;
    private int formIdx = 0;
    private int yawDeg = -22;
    private String focusedZone = null;
    private int filterMode = 0; // gated: 0=All Recorded,1=Caught,2=Seen; ungated: 0=All,1=Caught,2=Seen,3=Missing
    private boolean regionalMode = false; // gated X-Menu: false=National Dex, true=Kalos Regional Dex
    private int kalosSubDex = 0; // 0=All Kalos, 1=Central, 2=Coastal, 3=Mountain
    private int typeFilter = -1;
    private String query = "";

    private LinearLayout lastHost;
    private boolean lastWide;
    private int animGen = 0;
    private boolean animActive = false;
    private final AtomicBoolean animFrameBusy = new AtomicBoolean(false);
    private Runnable animRunnable = null;

    PokeZDexPanel(Activity activity, boolean progressionGated, Runnable onRenderRequest) {
        this.activity = activity;
        this.progressionGated = progressionGated;
        this.onRenderRequest = onRenderRequest;
    }

    void setData(
            JSONObject dexRoot,
            List<JSONObject> allSpecies,
            SparseArray<JSONObject> speciesById,
            SparseArray<JSONObject> zoneById,
            SparseArray<List<PreEvoEdge>> preEvosById,
            List<String> abilityNames,
            List<String> itemNames,
            Set<Integer> caughtSet,
            Set<Integer> seenSet) {
        this.dexRoot = dexRoot;
        this.allSpecies = allSpecies != null ? allSpecies : new ArrayList<>();
        this.speciesById = speciesById != null ? speciesById : new SparseArray<>();
        this.zoneById = zoneById != null ? zoneById : new SparseArray<>();
        this.preEvosById = preEvosById != null ? preEvosById : new SparseArray<>();
        this.abilityNames = abilityNames != null ? abilityNames : new ArrayList<>();
        this.itemNames = itemNames != null ? itemNames : new ArrayList<>();
        this.caughtSet = caughtSet != null ? caughtSet : new HashSet<>();
        this.seenSet = seenSet != null ? seenSet : new HashSet<>();
    }

    void selectSpecies(int speciesId, boolean openSummary) {
        this.selectedSpeciesId = speciesId;
        this.entrySummaryMode = openSummary;
        this.formIdx = 0;
        this.femaleToggle = false;
        this.focusedZone = null;
    }

    boolean isEntrySummaryMode() {
        return entrySummaryMode;
    }

    void clearEntrySummaryMode() {
        entrySummaryMode = false;
    }

    boolean handleBack() {
        if (entrySummaryMode) {
            entrySummaryMode = false;
            requestRender();
            return true;
        }
        return false;
    }

    void stopAnimations() {
        animGen++;
        animActive = false;
        if (animRunnable != null) {
            handler.removeCallbacks(animRunnable);
            animRunnable = null;
        }
        animFrameBusy.set(false);
    }

    private void requestRender() {
        if (onRenderRequest != null) {
            onRenderRequest.run();
        } else if (lastHost != null) {
            renderInto(lastHost, lastWide);
        }
    }

    private boolean isRecorded(int sid) {
        return caughtSet.contains(sid) || seenSet.contains(sid);
    }

    private boolean isCaught(int sid) {
        return caughtSet.contains(sid);
    }

    private static String kalosRegionShort(int region) {
        switch (region) {
            case 1: return "Cen";
            case 2: return "Cst";
            case 3: return "Mtn";
            default: return "";
        }
    }

    private static String kalosRegionFull(int region) {
        switch (region) {
            case 1: return "Central Kalos";
            case 2: return "Coastal Kalos";
            case 3: return "Mountain Kalos";
            default: return "Kalos";
        }
    }

    private String formatDexListLabel(JSONObject s) {
        int sid = s.optInt("id");
        String nm = s.optString("name", "#" + sid);
        if (progressionGated && regionalMode) {
            int reg = s.optInt("kalos_region", 0);
            int kNum = s.optInt("kalos_num", 0);
            if (reg > 0 && kNum > 0) {
                if (kalosSubDex == 0) {
                    return String.format(Locale.ROOT, " %s #%03d %s", kalosRegionShort(reg), kNum, nm);
                }
                return String.format(Locale.ROOT, " #%03d %s", kNum, nm);
            }
        }
        return String.format(Locale.ROOT, " #%03d %s", sid, nm);
    }

    private String formatDexHeroTitle(JSONObject sp) {
        int sid = sp.optInt("id");
        String name = sp.optString("name", "#" + sid);
        if (progressionGated && regionalMode) {
            int reg = sp.optInt("kalos_region", 0);
            int kNum = sp.optInt("kalos_num", 0);
            if (reg > 0 && kNum > 0) {
                return String.format(Locale.ROOT, "%s #%03d %s (Nat #%03d)",
                        kalosRegionShort(reg), kNum, name, sid);
            }
        }
        return String.format(Locale.ROOT, "#%03d %s", sid, name);
    }

    private String formatDexNavNumber(JSONObject sp, int fallbackSid) {
        int sid = sp != null ? sp.optInt("id", fallbackSid) : fallbackSid;
        if (progressionGated && regionalMode && sp != null) {
            int kNum = sp.optInt("kalos_num", 0);
            if (kNum > 0) {
                return String.format(Locale.ROOT, "#%03d", kNum);
            }
        }
        return String.format(Locale.ROOT, "#%03d", sid);
    }

    static int xySlotWeight(String method, int slotPosInMethod) {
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

    static String describeEvolution(int method, int arg, List<String> itemNames) {
        String item = (itemNames != null && arg > 0 && arg < itemNames.size())
                ? itemNames.get(arg) : ("Item #" + arg);
        if (item == null || item.isEmpty()) item = "Item #" + arg;
        switch (method) {
            case 1: return "Level Up (High Friendship)";
            case 2: return "Level Up Day (High Friendship)";
            case 3: return "Level Up Night (High Friendship)";
            case 4: return "Lv. " + arg;
            case 5: return "Trade";
            case 6: return "Trade holding " + item;
            case 7: return "Trade w/ counterpart";
            case 8: return "Use " + item;
            case 9: return "Lv. " + arg + " (Atk > Def)";
            case 10: return "Lv. " + arg + " (Atk = Def)";
            case 11: return "Lv. " + arg + " (Atk < Def)";
            case 17: return "Use " + item + " (♂)";
            case 18: return "Use " + item + " (♀)";
            case 19: return "Level Up holding " + item + " (Day)";
            case 20: return "Level Up holding " + item + " (Night)";
            case 21: return "Level Up knowing Move #" + arg;
            case 22: return "Level Up w/ #" + arg + " in party";
            case 23: return "Lv. " + arg + " (♂)";
            case 24: return "Lv. " + arg + " (♀)";
            case 25: return "Level Up in Magnetic Field";
            case 26: return "Level Up near Moss Rock";
            case 27: return "Level Up near Ice Rock";
            case 28: return "Lv. " + arg + " (Upside-Down)";
            case 29: return "Amie Affection + Fairy move";
            case 30: return "Lv. " + arg + " w/ Dark-type in party";
            case 31: return "Lv. " + arg + " in Rain";
            case 32: return "Lv. " + arg + " (Day)";
            case 33: return "Lv. " + arg + " (Night)";
            case 34: return "Lv. " + arg + " (♀)";
            default: return "Evo method #" + method + " (" + arg + ")";
        }
    }

    private int dp(float v) {
        return Math.round(v * activity.getResources().getDisplayMetrics().density);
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
                blendArgb(color, 0xffffffff, 0.14f),
                blendArgb(color, 0xff000000, 0.24f),
                0x55ffffff,
                5));
        PokeZTheme.applyTextShadow(activity, tv);
        LinearLayout.LayoutParams lp = new LinearLayout.LayoutParams(-2, -2);
        lp.setMarginEnd(dp(4));
        tv.setLayoutParams(lp);
        return tv;
    }

    private TextView pillBtn(String s, int bg, int stroke, Runnable onClick) {
        TextView tv = txt(s, 12.5f, 0xffffffff, true);
        tv.setGravity(Gravity.CENTER);
        tv.setPadding(dp(10), dp(7), dp(10), dp(7));
        GradientDrawable d = new GradientDrawable();
        d.setColor(bg);
        d.setCornerRadius(dp(8));
        d.setStroke(dp(1), stroke);
        tv.setBackground(d);
        PokeZTheme.applyTextShadow(activity, tv);
        if (onClick != null) tv.setOnClickListener(v -> {
            PokeZSfx.playForLabel(s);
            onClick.run();
        });
        return PokeZTheme.makeInteractive(tv);
    }

    private TextView glossBtn(String s, int topC, int botC, int strokeC, Runnable onClick) {
        TextView tv = txt(s, 12.5f, 0xffffffff, true);
        tv.setGravity(Gravity.CENTER);
        tv.setPadding(dp(10), dp(8), dp(10), dp(8));
        tv.setBackground(PokeZTheme.glossButton(activity, topC, botC, strokeC, 9));
        PokeZTheme.applyTextShadow(activity, tv);
        if (onClick != null) tv.setOnClickListener(v -> {
            PokeZSfx.playForLabel(s);
            onClick.run();
        });
        return PokeZTheme.makeInteractive(tv);
    }

    private LinearLayout cardPanel(int padDp) {
        LinearLayout l = new LinearLayout(activity);
        l.setOrientation(LinearLayout.VERTICAL);
        l.setBackground(PokeZTheme.glassPanel(activity,
                PokeZTheme.BG_PANEL_TOP, PokeZTheme.BG_PANEL_BOT, PokeZTheme.STROKE_METALLIC, 1, 12));
        l.setPadding(dp(padDp), dp(padDp), dp(padDp), dp(padDp));
        return l;
    }

    private static int blendArgb(int baseColor, int tintColor, float frac) {
        int a = (baseColor >>> 24) & 0xFF;
        int br = (baseColor >>> 16) & 0xFF;
        int bg = (baseColor >>> 8) & 0xFF;
        int bb = baseColor & 0xFF;
        int tr = (tintColor >>> 16) & 0xFF;
        int tg = (tintColor >>> 8) & 0xFF;
        int tb = tintColor & 0xFF;
        int r = Math.round(br + (tr - br) * frac);
        int g = Math.round(bg + (tg - bg) * frac);
        int b = Math.round(bb + (tb - bb) * frac);
        return (a << 24) | (r << 16) | (g << 8) | b;
    }

    private LinearLayout richTypePill(int typeId) {
        int color = (typeId >= 0 && typeId < TYPE_COLORS.length) ? TYPE_COLORS[typeId] : 0xff64748b;
        String label = (typeId >= 0 && typeId < TYPE_NAMES.length)
                ? TYPE_NAMES[typeId].toUpperCase(Locale.ROOT)
                : "UNKNOWN";
        LinearLayout pill = new LinearLayout(activity);
        pill.setOrientation(LinearLayout.HORIZONTAL);
        pill.setGravity(Gravity.CENTER_VERTICAL);
        pill.setPadding(dp(7), dp(4), dp(10), dp(4));
        pill.setBackground(PokeZTheme.glassPanel(
                activity,
                blendArgb(color, 0xffffffff, 0.14f),
                blendArgb(color, 0xff0b1426, 0.35f),
                blendArgb(color, 0xffffffff, 0.55f), 1, 9));
        ImageView icon = PokeZTheme.typeIconView(activity, typeId, 18, color);
        LinearLayout.LayoutParams ilp = (LinearLayout.LayoutParams) icon.getLayoutParams();
        ilp.setMarginEnd(dp(6));
        pill.addView(icon, ilp);
        pill.addView(txt(label, 11f, 0xffffffff, true));
        return pill;
    }

    private String abilityName(int id) {
        if (id > 0 && id < abilityNames.size()) {
            String n = abilityNames.get(id);
            if (n != null && !n.isEmpty()) return n;
        }
        return "Ability #" + id;
    }

    private String speciesName(int id) {
        JSONObject sp = speciesById.get(id);
        return sp != null ? sp.optString("name", "#" + id) : ("#" + id);
    }

    private void startModelAnim(
            ImageView heroView, int species, int form, boolean female, boolean shiny, int renderPx) {
        stopAnimations();
        if (species <= 0) return;
        animActive = true;
        final int gen = animGen;
        final int[] tick = {0};
        animRunnable = new Runnable() {
            @Override
            public void run() {
                if (!animActive || gen != animGen) return;
                final Runnable self = this;
                if (animFrameBusy.compareAndSet(false, true)) {
                    final int t = tick[0]++;
                    final int yaw = yawDeg;
                    PokeZSprites.postModelTask(() -> {
                        Bitmap bmp = PokeZSprites.pokemonModelBitmap(species, form, female, shiny, renderPx, yaw, t);
                        handler.post(() -> {
                            animFrameBusy.set(false);
                            if (animActive && gen == animGen) {
                                if (bmp != null) {
                                    PokeZSprites.applyModelFrame(heroView, bmp);
                                }
                                handler.postDelayed(self, 90L);
                            }
                        });
                    });
                } else {
                    handler.postDelayed(self, 90L);
                }
            }
        };
        handler.postDelayed(animRunnable, 120L);
    }

    void renderInto(LinearLayout host, boolean wide) {
        this.lastHost = host;
        this.lastWide = wide;
        stopAnimations();
        host.removeAllViews();

        if (dexRoot == null || allSpecies.isEmpty()) {
            LinearLayout c = cardPanel(14);
            c.addView(txt("ROM Pokédex Not Extracted Yet", 15, 0xffffffff, true));
            c.addView(txt("Boot Pokémon X/Y once to extract species, evolutions & spawn habitats.", 12, 0xff94a3b8, false));
            host.addView(c);
            return;
        }

        // Gather visible species respecting progression gating
        List<JSONObject> allRecorded = new ArrayList<>();
        boolean hasRegionalData = false;
        for (JSONObject s : allSpecies) {
            if (s.optInt("kalos_region", 0) > 0) {
                hasRegionalData = true;
            }
            int sid = s.optInt("id");
            if (!progressionGated || isRecorded(sid)) {
                allRecorded.add(s);
            }
        }
        if (progressionGated && allRecorded.isEmpty()) {
            entrySummaryMode = false;
            LinearLayout c = cardPanel(16);
            c.addView(txt("No Pokémon Recorded Yet", 16, 0xffffffff, true));
            TextView msg = txt("Encounter or catch Pokémon across Kalos to register them in your X-Menu Pokédex. For full offline research, open Kalos Companion → Pokédex.",
                    12.5f, 0xffcbd5e1, false);
            msg.setPadding(0, dp(6), 0, 0);
            c.addView(msg);
            host.addView(c);
            return;
        }

        List<JSONObject> accessible = new ArrayList<>();
        if (progressionGated && regionalMode) {
            for (JSONObject s : allRecorded) {
                int reg = s.optInt("kalos_region", 0);
                if (reg > 0 && (kalosSubDex == 0 || reg == kalosSubDex)) {
                    accessible.add(s);
                }
            }
            accessible.sort((a, b) -> {
                int rc = Integer.compare(a.optInt("kalos_region", 0), b.optInt("kalos_region", 0));
                if (rc != 0) return rc;
                int nc = Integer.compare(a.optInt("kalos_num", 0), b.optInt("kalos_num", 0));
                if (nc != 0) return nc;
                return Integer.compare(a.optInt("id", 0), b.optInt("id", 0));
            });
        } else {
            accessible.addAll(allRecorded);
        }

        boolean selectedAccessible = false;
        for (JSONObject s : accessible) {
            if (s.optInt("id") == selectedSpeciesId) {
                selectedAccessible = true;
                break;
            }
        }
        if (!selectedAccessible) {
            if (!accessible.isEmpty()) {
                selectedSpeciesId = accessible.get(0).optInt("id", 1);
            } else {
                entrySummaryMode = false;
            }
        }

        if (entrySummaryMode && !accessible.isEmpty()) {
            renderEntrySummary(host, wide, accessible);
            return;
        }

        // Top Filter & Search Bar
        LinearLayout topBar = new LinearLayout(activity);
        topBar.setGravity(Gravity.CENTER_VERTICAL);
        topBar.setPadding(0, 0, 0, dp(progressionGated && regionalMode ? 6 : 8));

        if (progressionGated) {
            TextView dexModeBtn = glossBtn(
                    regionalMode ? "Regional ⇄" : "National ⇄",
                    regionalMode ? 0xff059669 : 0xff1d4ed8,
                    regionalMode ? 0xff047857 : 0xff1e3a8a,
                    regionalMode ? 0xff34d399 : KALOS_CYAN,
                    () -> {
                        regionalMode = !regionalMode;
                        focusedZone = null;
                        requestRender();
                    });
            dexModeBtn.setPadding(dp(10), dp(6), dp(10), dp(6));
            LinearLayout.LayoutParams dmlp = new LinearLayout.LayoutParams(-2, -2);
            dmlp.setMarginEnd(dp(6));
            topBar.addView(dexModeBtn, dmlp);
        }

        String[] fLabels = progressionGated
                ? new String[]{"All", "Caught", "Seen"}
                : new String[]{"All", "Caught", "Seen", "Missing"};
        if (filterMode >= fLabels.length) filterMode = 0;

        for (int i = 0; i < fLabels.length; i++) {
            final int fi = i;
            TextView fb = glossBtn(fLabels[i],
                    filterMode == i ? 0xff3b82f6 : PokeZTheme.BG_CARD_TOP,
                    filterMode == i ? 0xff1d4ed8 : PokeZTheme.BG_CARD_BOT,
                    filterMode == i ? KALOS_CYAN : STROKE_SUB, () -> {
                        filterMode = fi;
                        requestRender();
                    });
            fb.setPadding(dp(10), dp(6), dp(10), dp(6));
            LinearLayout.LayoutParams flp = new LinearLayout.LayoutParams(-2, -2);
            flp.setMarginEnd(dp(5));
            topBar.addView(fb, flp);
        }

        EditText search = new EditText(activity);
        search.setHint("Search # or name…");
        search.setText(query);
        search.setTextColor(0xffffffff);
        search.setHintTextColor(0xff94a3b8);
        search.setSingleLine(true);
        search.setFocusable(true);
        search.setFocusableInTouchMode(true);
        search.setBackground(PokeZTheme.glassPanel(activity, PokeZTheme.BG_CARD_TOP, PokeZTheme.BG_CARD_BOT, STROKE_SUB, 1, 8));
        search.setPadding(dp(10), dp(6), dp(10), dp(6));
        search.setOnClickListener(v -> search.post(() -> {
            search.requestFocus();
            InputMethodManager imm = (InputMethodManager) activity.getSystemService(Context.INPUT_METHOD_SERVICE);
            if (imm != null) imm.showSoftInput(search, InputMethodManager.SHOW_IMPLICIT);
        }));
        topBar.addView(search, new LinearLayout.LayoutParams(0, -2, 1f));

        Spinner typeSpin = new Spinner(activity);
        List<String> tOpts = new ArrayList<>();
        tOpts.add("All Types");
        for (String t : TYPE_NAMES) tOpts.add(t);
        ArrayAdapter<String> tAd = new ArrayAdapter<>(activity, android.R.layout.simple_spinner_dropdown_item, tOpts);
        typeSpin.setAdapter(tAd);
        typeSpin.setSelection(typeFilter + 1, false);
        LinearLayout.LayoutParams tslp = new LinearLayout.LayoutParams(-2, -2);
        tslp.setMarginStart(dp(6));
        topBar.addView(typeSpin, tslp);
        host.addView(topBar);

        if (progressionGated && regionalMode) {
            LinearLayout subBar = new LinearLayout(activity);
            subBar.setGravity(Gravity.CENTER_VERTICAL);
            subBar.setPadding(0, 0, 0, dp(8));
            String[] subLabels = {"All Kalos", "Central", "Coastal", "Mountain"};
            for (int r = 0; r < subLabels.length; r++) {
                final int ri = r;
                TextView sb = glossBtn(subLabels[r],
                        kalosSubDex == r ? 0xff059669 : PokeZTheme.BG_CARD_TOP,
                        kalosSubDex == r ? 0xff047857 : PokeZTheme.BG_CARD_BOT,
                        kalosSubDex == r ? 0xff34d399 : STROKE_SUB,
                        () -> {
                            if (kalosSubDex != ri) {
                                kalosSubDex = ri;
                                requestRender();
                            }
                        });
                sb.setPadding(dp(10), dp(5), dp(10), dp(5));
                LinearLayout.LayoutParams slp = new LinearLayout.LayoutParams(-2, -2);
                slp.setMarginEnd(dp(5));
                subBar.addView(sb, slp);
            }
            host.addView(subBar);
        }

        if (accessible.isEmpty()) {
            LinearLayout emptyCard = cardPanel(16);
            if (!hasRegionalData) {
                emptyCard.addView(txt("Kalos Regional Data Pending", 15.5f, 0xffffffff, true));
                TextView msg = txt("Boot Pokémon X/Y once to refresh the Kalos Regional Pokédex cache.",
                        12.5f, 0xffcbd5e1, false);
                msg.setPadding(0, dp(6), 0, 0);
                emptyCard.addView(msg);
            } else {
                String scope = kalosSubDex == 0 ? "Kalos Regional Dex" : kalosRegionFull(kalosSubDex);
                emptyCard.addView(txt("No Pokémon Recorded in " + scope, 15.5f, 0xffffffff, true));
                TextView msg = txt("Switch back to National ⇄ or choose another Kalos sub-dex above.",
                        12.5f, 0xffcbd5e1, false);
                msg.setPadding(0, dp(6), 0, 0);
                emptyCard.addView(msg);
            }
            host.addView(emptyCard);
            PokeZTheme.applyTreeFont(activity, host);
            PokeZTheme.makeClickablesInteractive(host);
            return;
        }

        LinearLayout columns = new LinearLayout(activity);
        columns.setOrientation(wide ? LinearLayout.HORIZONTAL : LinearLayout.VERTICAL);

        // Col 1: Species ListView
        LinearLayout listWrap = cardPanel(8);
        TextView countLabel = txt("", 10.5f, 0xff93c5fd, true);
        countLabel.setPadding(dp(2), 0, dp(2), dp(5));
        listWrap.addView(countLabel);

        final List<JSONObject> filteredSpecies = new ArrayList<>();
        final BaseAdapter dexAdapter = new BaseAdapter() {
            @Override public int getCount() { return filteredSpecies.size(); }
            @Override public Object getItem(int position) { return filteredSpecies.get(position); }
            @Override public long getItemId(int position) { return filteredSpecies.get(position).optInt("id"); }

            @Override
            public View getView(int position, View convertView, ViewGroup parent) {
                LinearLayout row;
                DexRowHolder vh;
                if (convertView instanceof LinearLayout && convertView.getTag() instanceof DexRowHolder) {
                    row = (LinearLayout) convertView;
                    vh = (DexRowHolder) row.getTag();
                } else {
                    row = new LinearLayout(activity);
                    row.setOrientation(LinearLayout.HORIZONTAL);
                    row.setGravity(Gravity.CENTER_VERTICAL);
                    row.setPadding(dp(7), dp(6), dp(7), dp(6));
                    ImageView ic = PokeZSprites.pokemonIconView(activity, 0, 30, KALOS_BLUE);
                    row.addView(ic);
                    TextView tv = txt("", 13f, 0xffffffff, false);
                    tv.setSingleLine(true);
                    tv.setEllipsize(TextUtils.TruncateAt.END);
                    row.addView(tv, new LinearLayout.LayoutParams(0, -2, 1f));
                    ImageView stIc = PokeZTheme.iconView(activity, PokeZTheme.ICON_POKEBALL, 14, 0xffef4444);
                    LinearLayout.LayoutParams stlp = (LinearLayout.LayoutParams) stIc.getLayoutParams();
                    stlp.setMarginStart(dp(4));
                    row.addView(stIc, stlp);
                    vh = new DexRowHolder(ic, tv, stIc);
                    row.setTag(vh);
                }

                JSONObject s = filteredSpecies.get(position);
                int sid = s.optInt("id");
                String nm = s.optString("name", "#" + sid);
                int t1 = s.optInt("t1", 0);
                int tc = (t1 >= 0 && t1 < TYPE_COLORS.length) ? TYPE_COLORS[t1] : KALOS_BLUE;
                boolean sel = sid == selectedSpeciesId;
                boolean caught = isCaught(sid);
                boolean seen = isRecorded(sid);

                row.setBackground(PokeZTheme.glassPanel(activity,
                        sel ? 0xff1e40af : PokeZTheme.BG_CARD_TOP,
                        sel ? 0xff122454 : PokeZTheme.BG_CARD_BOT,
                        sel ? KALOS_CYAN : 0xff1e293b, 1, 8));
                PokeZSprites.bindPokemonIcon(vh.icon, sid, tc);
                vh.label.setText(formatDexListLabel(s));
                vh.label.setTypeface(PokeZTheme.font(activity, sel ? 800 : 600));
                if (caught) {
                    vh.statusIcon.setVisibility(View.VISIBLE);
                    android.graphics.drawable.Drawable ballD = PokeZTheme.optionalResDrawable(activity, "pokeball_hd_4");
                    if (ballD != null) vh.statusIcon.setImageDrawable(ballD);
                    else vh.statusIcon.setImageDrawable(new PokeZTheme.VectorIconDrawable(PokeZTheme.ICON_POKEBALL, 0xffef4444));
                } else if (seen) {
                    vh.statusIcon.setVisibility(View.VISIBLE);
                    vh.statusIcon.setImageDrawable(new PokeZTheme.VectorIconDrawable(PokeZTheme.ICON_UNCAUGHT_RING, SEEN_AMBER));
                } else {
                    vh.statusIcon.setVisibility(View.GONE);
                }
                return row;
            }
        };

        ListView dexListView = new ListView(activity);
        dexListView.setAdapter(dexAdapter);
        dexListView.setDivider(null);
        dexListView.setDividerHeight(dp(4));
        dexListView.setVerticalScrollBarEnabled(true);
        dexListView.setNestedScrollingEnabled(true);
        listWrap.addView(dexListView, wide
                ? new LinearLayout.LayoutParams(-1, 0, 1f)
                : new LinearLayout.LayoutParams(-1, dp(220)));

        LinearLayout detailHost = new LinearLayout(activity);
        detailHost.setOrientation(LinearLayout.VERTICAL);

        final Runnable refreshDetail = () -> {
            dexAdapter.notifyDataSetChanged();
            populateDetail(detailHost, selectedSpeciesId);
        };

        dexListView.setOnItemClickListener((parent, view, pos, id) -> {
            if (pos >= 0 && pos < filteredSpecies.size()) {
                selectedSpeciesId = filteredSpecies.get(pos).optInt("id");
                formIdx = 0;
                femaleToggle = false;
                focusedZone = null;
                refreshDetail.run();
            }
        });

        Runnable populateList = () -> {
            filteredSpecies.clear();
            String q = query.trim().toLowerCase(Locale.ROOT);
            int selPos = -1;
            int caughtInPool = 0;
            for (JSONObject s : accessible) {
                int sid = s.optInt("id");
                String nm = s.optString("name", "#" + sid);
                int t1 = s.optInt("t1", 0);
                int t2 = s.optInt("t2", 255);
                int kNum = s.optInt("kalos_num", 0);
                boolean caught = isCaught(sid);
                if (caught) caughtInPool++;
                if (typeFilter >= 0 && t1 != typeFilter && t2 != typeFilter) continue;
                boolean seen = isRecorded(sid);
                if (filterMode == 1 && !caught) continue;
                if (filterMode == 2 && !(seen && !caught) && (progressionGated || !seen)) continue;
                if (!progressionGated && filterMode == 3 && caught) continue;
                boolean matchesNum = String.valueOf(sid).equals(q)
                        || (progressionGated && regionalMode && kNum > 0 && String.valueOf(kNum).equals(q));
                if (!q.isEmpty() && !nm.toLowerCase(Locale.ROOT).contains(q) && !matchesNum) continue;

                if (sid == selectedSpeciesId) selPos = filteredSpecies.size();
                filteredSpecies.add(s);
            }
            dexAdapter.notifyDataSetChanged();
            if (progressionGated) {
                String scope = regionalMode
                        ? (kalosSubDex == 0 ? "Kalos Regional" : kalosRegionFull(kalosSubDex))
                        : "National";
                countLabel.setText(String.format(Locale.ROOT, "%s · Recorded %d · %d Caught",
                        scope, accessible.size(), caughtInPool));
            } else {
                countLabel.setText(String.format(Locale.ROOT, "Showing %d / %d Species",
                        filteredSpecies.size(), allSpecies.size()));
            }
            if (selPos >= 0) {
                final int jumpIdx = selPos;
                dexListView.post(() -> dexListView.setSelection(jumpIdx));
            }
        };

        search.addTextChangedListener(new TextWatcher() {
            @Override public void beforeTextChanged(CharSequence s, int start, int count, int after) {}
            @Override public void onTextChanged(CharSequence s, int start, int before, int count) {
                query = s.toString();
                populateList.run();
            }
            @Override public void afterTextChanged(Editable s) {}
        });
        typeSpin.setOnItemSelectedListener(new AdapterView.OnItemSelectedListener() {
            @Override public void onItemSelected(AdapterView<?> parent, View view, int pos, long id) {
                int next = pos - 1;
                if (next != typeFilter) {
                    typeFilter = next;
                    populateList.run();
                }
            }
            @Override public void onNothingSelected(AdapterView<?> parent) {}
        });

        populateList.run();
        refreshDetail.run();

        if (wide) {
            columns.addView(listWrap, new LinearLayout.LayoutParams(dp(224), -1));
            LinearLayout.LayoutParams dhp = new LinearLayout.LayoutParams(0, -1, 1f);
            dhp.setMarginStart(dp(10));
            columns.addView(detailHost, dhp);
        } else {
            columns.addView(listWrap, new LinearLayout.LayoutParams(-1, -2));
            LinearLayout.LayoutParams dhp = new LinearLayout.LayoutParams(-1, -2);
            dhp.topMargin = dp(8);
            columns.addView(detailHost, dhp);
        }
        host.addView(columns, wide
                ? new LinearLayout.LayoutParams(-1, 0, 1f)
                : new LinearLayout.LayoutParams(-1, -2));
        PokeZTheme.applyTreeFont(activity, host);
        PokeZTheme.makeClickablesInteractive(host);
    }

    private void populateDetail(LinearLayout host, int sid) {
        host.removeAllViews();
        JSONObject sp = speciesById.get(sid);
        if (sp == null) return;

        boolean wide = lastWide;
        boolean fullUnlocked = !progressionGated || isCaught(sid);
        String name = sp.optString("name", "#" + sid);
        String category = sp.optString("category", "");
        String flavor = sp.optString("flavor", "");
        int t1 = sp.optInt("t1", 0);
        int t2 = sp.optInt("t2", 255);
        int tint = (t1 >= 0 && t1 < TYPE_COLORS.length) ? TYPE_COLORS[t1] : KALOS_CYAN;
        int formCount = Math.max(1, sp.optInt("form_count", 1));
        final int activeForm = formIdx % formCount;

        // Col 2 Top: 3D Hero Stage
        LinearLayout heroStage = new LinearLayout(activity);
        heroStage.setOrientation(LinearLayout.VERTICAL);
        heroStage.setPadding(dp(11), dp(10), dp(11), dp(9));
        heroStage.setBackground(PokeZTheme.summaryHeroBackdrop(activity, tint));

        LinearLayout heroTop = new LinearLayout(activity);
        heroTop.setGravity(Gravity.CENTER_VERTICAL);
        TextView heroTitle = txt(formatDexHeroTitle(sp), 17f, 0xffffffff, true);
        heroTitle.setSingleLine(true);
        heroTitle.setEllipsize(TextUtils.TruncateAt.END);
        heroTop.addView(heroTitle, new LinearLayout.LayoutParams(0, -2, 1f));
        if (isCaught(sid)) {
            ImageView cBall = PokeZSprites.pokeballIconView(activity, 4, 18);
            LinearLayout.LayoutParams cblp = (LinearLayout.LayoutParams) cBall.getLayoutParams();
            cblp.setMarginEnd(dp(6));
            heroTop.addView(cBall, cblp);
        } else if (isRecorded(sid)) {
            View sRing = PokeZTheme.iconView(activity, PokeZTheme.ICON_UNCAUGHT_RING, 16, SEEN_AMBER);
            LinearLayout.LayoutParams srlp = (LinearLayout.LayoutParams) sRing.getLayoutParams();
            srlp.setMarginEnd(dp(6));
            heroTop.addView(sRing, srlp);
        }
        TextView openEntryBtn = glossBtn(fullUnlocked ? "Full Entry ▸" : "Details ▸",
                KALOS_BLUE, 0xff1d4ed8, KALOS_CYAN, () -> {
                    entrySummaryMode = true;
                    focusedZone = null;
                    requestRender();
                });
        PokeZTheme.applyFont(activity, openEntryBtn, 12f, true);
        openEntryBtn.setPadding(dp(10), dp(6), dp(10), dp(6));
        heroTop.addView(openEntryBtn);
        heroStage.addView(heroTop);

        LinearLayout typeRow = new LinearLayout(activity);
        typeRow.setGravity(Gravity.CENTER_VERTICAL);
        typeRow.setPadding(0, dp(4), 0, dp(2));
        typeRow.addView(richTypePill(t1));
        if (t2 != 255 && t2 != t1) {
            LinearLayout p2 = richTypePill(t2);
            LinearLayout.LayoutParams p2lp = new LinearLayout.LayoutParams(-2, -2);
            p2lp.setMarginStart(dp(6));
            typeRow.addView(p2, p2lp);
        }
        heroStage.addView(typeRow);

        boolean allowShiny = fullUnlocked;
        boolean effectiveShiny = allowShiny && shinyToggle;
        boolean hasFemale = sp.optBoolean("has_female", false);
        boolean hasSeparateFemale = hasFemale && sid != 678;
        boolean effectiveFemale = hasSeparateFemale && activeForm == 0 && femaleToggle;

        LinearLayout modelClickWrap = new LinearLayout(activity);
        modelClickWrap.setOrientation(LinearLayout.VERTICAL);
        modelClickWrap.setGravity(Gravity.CENTER);
        final ImageView model3dIv = PokeZSprites.pokemonModelView(
                activity, sid, activeForm, effectiveFemale, effectiveShiny, 142, yawDeg, tint);
        modelClickWrap.addView(model3dIv);
        TextView tapHint = txt(fullUnlocked ? "Tap 3D model for Full Entry" : "Tap 3D model for Seen Entry",
                11f, 0xbb93c5fd, true);
        tapHint.setGravity(Gravity.CENTER);
        tapHint.setPadding(0, dp(2), 0, dp(4));
        modelClickWrap.addView(tapHint);
        modelClickWrap.setOnClickListener(v -> {
            entrySummaryMode = true;
            focusedZone = null;
            requestRender();
        });
        int renderPx = Math.max(148, Math.min(196, dp(144)));
        startModelAnim(model3dIv, sid, activeForm, effectiveFemale, effectiveShiny, renderPx);
        heroStage.addView(modelClickWrap, wide
                ? new LinearLayout.LayoutParams(-1, 0, 1f)
                : new LinearLayout.LayoutParams(-1, -2));

        LinearLayout btnStrip = new LinearLayout(activity);
        btnStrip.setGravity(Gravity.CENTER_VERTICAL);
        TextView cryBtn = glossBtn("Play Cry", 0xff1e3a8a, 0xff142654, KALOS_CYAN, () -> {
            PokeZSprites.playPokemonCry(activity, sid, activeForm);
            model3dIv.animate().scaleX(1.08f).scaleY(1.08f).setDuration(110)
                    .withEndAction(() -> model3dIv.animate().scaleX(1.0f).scaleY(1.0f).setDuration(140).start())
                    .start();
        });
        cryBtn.setPadding(dp(9), dp(7), dp(9), dp(7));
        PokeZTheme.setLeftIcon(activity, cryBtn, PokeZTheme.ICON_CRY, 16, 6);
        btnStrip.addView(cryBtn, new LinearLayout.LayoutParams(0, -2, 1.05f));

        if (allowShiny) {
            TextView shinyBtn = glossBtn(shinyToggle ? "Shiny: ON" : "Shiny",
                    shinyToggle ? 0xffd97706 : 0xff1e3a8a,
                    shinyToggle ? 0xff92400e : 0xff142654,
                    shinyToggle ? KALOS_GOLD : 0xff60a5fa, () -> {
                        shinyToggle = !shinyToggle;
                        populateDetail(host, sid);
                    });
            shinyBtn.setPadding(dp(9), dp(7), dp(9), dp(7));
            PokeZTheme.setLeftIcon(activity, shinyBtn, PokeZTheme.ICON_SHINY, 16, 6);
            LinearLayout.LayoutParams sblp = new LinearLayout.LayoutParams(0, -2, 1f);
            sblp.setMarginStart(dp(5));
            btnStrip.addView(shinyBtn, sblp);
        }

        String formLabel;
        int formBgTop = 0xff1e293b;
        int formBgBot = 0xff0f172a;
        int formStroke = STROKE_SUB;
        if (formCount > 1 && hasSeparateFemale) {
            if (activeForm == 0 && femaleToggle) {
                formLabel = "♀ Base";
                formBgTop = 0xffbe185d;
                formBgBot = 0xff831843;
                formStroke = 0xfff472b6;
            } else if (activeForm == 0) {
                formLabel = "♂ Base";
            } else {
                formLabel = "Forme " + (activeForm + 1) + "/" + formCount;
            }
        } else if (hasSeparateFemale) {
            formLabel = femaleToggle ? "♀ Female" : "♂ Male";
            if (femaleToggle) {
                formBgTop = 0xffbe185d;
                formBgBot = 0xff831843;
                formStroke = 0xfff472b6;
            }
        } else if (sid == 678 && formCount > 1) {
            formLabel = activeForm == 0 ? "♂ Male" : "♀ Female";
            if (activeForm > 0) {
                formBgTop = 0xffbe185d;
                formBgBot = 0xff831843;
                formStroke = 0xfff472b6;
            }
        } else {
            formLabel = formCount > 1 ? ("Forme " + (activeForm + 1) + "/" + formCount) : "Forme";
        }
        TextView formBtn = glossBtn(formLabel, formBgTop, formBgBot, formStroke, () -> {
            if (formCount > 1 && hasSeparateFemale) {
                if (activeForm == 0 && !femaleToggle) {
                    femaleToggle = true;
                } else {
                    femaleToggle = false;
                    formIdx = (activeForm + 1) % formCount;
                }
                populateDetail(host, sid);
            } else if (hasSeparateFemale) {
                femaleToggle = !femaleToggle;
                populateDetail(host, sid);
            } else if (formCount > 1) {
                formIdx = (activeForm + 1) % formCount;
                populateDetail(host, sid);
            }
        });
        formBtn.setPadding(dp(9), dp(7), dp(9), dp(7));
        PokeZTheme.setLeftIcon(activity, formBtn, PokeZTheme.ICON_SWAP, 15, 5);
        LinearLayout.LayoutParams fblp = new LinearLayout.LayoutParams(0, -2, 1f);
        fblp.setMarginStart(dp(5));
        btnStrip.addView(formBtn, fblp);
        heroStage.addView(btnStrip);

        // Col 2 Bottom: Base Stats Card (Locked for Seen-only in gated X-Menu)
        LinearLayout statsCard = cardPanel(10);
        LinearLayout.LayoutParams scp = new LinearLayout.LayoutParams(-1, -2);
        scp.topMargin = dp(8);
        if (fullUnlocked) {
            JSONArray stats = sp.optJSONArray("stats");
            if (stats != null && stats.length() == 6) {
                String[] sNames = {"HP", "Attack", "Defense", "Speed", "Sp. Atk", "Sp. Def"};
                int[] barTop = {0xff4ade80, 0xfffb923c, 0xfffacc15, 0xffc084fc, 0xff38bdf8, 0xff34d399};
                int[] barBot = {0xff16a34a, 0xffea580c, 0xffca8a04, 0xff9333ea, 0xff0284c7, 0xff059669};
                int[] order = {0, 1, 2, 4, 5, 3};
                int bst = 0;
                for (int i = 0; i < 6; i++) bst += stats.optInt(i);

                LinearLayout statsHdr = new LinearLayout(activity);
                statsHdr.setGravity(Gravity.CENTER_VERTICAL);
                statsHdr.addView(txt("Base Stats", 13f, KALOS_CYAN, true), new LinearLayout.LayoutParams(0, -2, 1f));
                statsHdr.addView(txt("BST " + bst, 12.5f, 0xffffffff, true));
                statsCard.addView(statsHdr);

                for (int idx : order) {
                    int val = stats.optInt(idx);
                    LinearLayout sr = new LinearLayout(activity);
                    sr.setGravity(Gravity.CENTER_VERTICAL);
                    sr.setPadding(0, dp(3), 0, dp(2));
                    TextView sl = txt(sNames[idx], 12f, 0xffcbd5e1, true);
                    sr.addView(sl, new LinearLayout.LayoutParams(dp(64), -2));
                    sr.addView(PokeZTheme.statBarView(activity, val, 180, barTop[idx], barBot[idx], 8),
                            new LinearLayout.LayoutParams(0, dp(8), 1f));
                    TextView sv = txt(String.valueOf(val), 12f, 0xffffffff, true);
                    sv.setGravity(Gravity.END);
                    sr.addView(sv, new LinearLayout.LayoutParams(dp(34), -2));
                    statsCard.addView(sr);
                }
            }
        } else {
            LinearLayout statsHdr = new LinearLayout(activity);
            statsHdr.setGravity(Gravity.CENTER_VERTICAL);
            statsHdr.addView(txt("Base Stats · Seen Only", 11.5f, SEEN_AMBER, true),
                    new LinearLayout.LayoutParams(0, -2, 1f));
            statsHdr.addView(txt("Locked", 10.5f, 0xff94a3b8, true));
            statsCard.addView(statsHdr);
            TextView lockMsg = txt("Catch " + name + " to register full Pokédex Base Stats.",
                    11.5f, 0xff94a3b8, false);
            lockMsg.setPadding(0, dp(8), 0, dp(8));
            statsCard.addView(lockMsg);
        }

        // Col 3 Top: Pokédex Lore Card (Locked for Seen-only in gated X-Menu)
        LinearLayout loreCard = cardPanel(12);
        LinearLayout loreHdr = new LinearLayout(activity);
        loreHdr.setGravity(Gravity.CENTER_VERTICAL);
        loreHdr.addView(txt("Pokédex Lore", 12.5f, fullUnlocked ? KALOS_CYAN : SEEN_AMBER, true),
                new LinearLayout.LayoutParams(0, -2, 1f));
        if (fullUnlocked && !category.isEmpty()) {
            TextView catTv = txt(category, 12f, 0xffffffff, true);
            catTv.setGravity(Gravity.END);
            loreHdr.addView(catTv);
        } else if (!fullUnlocked) {
            loreHdr.addView(badge("SEEN ONLY", SEEN_AMBER));
        }
        loreCard.addView(loreHdr);

        if (fullUnlocked) {
            StringBuilder metaSb = new StringBuilder();
            int hCm = sp.optInt("height_cm", 0);
            int wHg = sp.optInt("weight_hg", 0);
            if (hCm > 0 || wHg > 0) {
                metaSb.append(String.format(Locale.US, "Height: %.1f m · Weight: %.1f kg", hCm / 100.0, wHg / 10.0));
            }
            JSONArray abl = sp.optJSONArray("abl");
            if (abl != null && abl.length() > 0) {
                int a1 = abl.optInt(0);
                int a2 = abl.length() > 1 ? abl.optInt(1) : 0;
                String abList = (a2 > 0 && a2 != a1) ? (abilityName(a1) + " / " + abilityName(a2)) : abilityName(a1);
                if (metaSb.length() > 0) metaSb.append(" · ");
                metaSb.append("Abilities: ").append(abList);
            }
            if (metaSb.length() > 0) {
                TextView metaTv = txt(metaSb.toString(), 12.5f, 0xffbae6fd, false);
                metaTv.setPadding(0, dp(4), 0, 0);
                loreCard.addView(metaTv);
            }

            if (!flavor.isEmpty()) {
                TextView flTv = txt(flavor, 14f, 0xfff1f5f9, false);
                flTv.setLineSpacing(dp(3), 1.0f);
                flTv.setPadding(0, dp(6), 0, 0);
                loreCard.addView(flTv);
            } else {
                TextView flTv = txt(String.format(Locale.ROOT,
                        "Catch Rate: %d · Egg Hatch: %d cycles", sp.optInt("catch_rate", 45), sp.optInt("hatch", 20)),
                        13f, 0xffcbd5e1, false);
                flTv.setPadding(0, dp(6), 0, 0);
                loreCard.addView(flTv);
            }
        } else {
            TextView flTv = txt(
                    "Unregistered Data — Catch " + name + " to unlock its Kalos Pokédex lore, height, weight, and abilities.",
                    13.5f, 0xffcbd5e1, false);
            flTv.setLineSpacing(dp(3), 1.0f);
            flTv.setPadding(0, dp(6), 0, 0);
            loreCard.addView(flTv);
        }

        // Col 3 Bottom: Kalos Habitat Map Card (always shown for Recorded species so players can hunt them!)
        JSONArray zIds = sp.optJSONArray("zones");
        List<String> pinLocs = new ArrayList<>();
        if (zIds != null) {
            for (int i = 0; i < zIds.length(); i++) {
                JSONObject z = zoneById.get(zIds.optInt(i));
                if (z != null) pinLocs.add(z.optString("loc", "Zone #" + z.optInt("id")));
            }
        }
        LinearLayout habCard = cardPanel(10);
        LinearLayout.LayoutParams hcp = wide
                ? new LinearLayout.LayoutParams(-1, 0, 1f)
                : new LinearLayout.LayoutParams(-1, dp(220));
        hcp.topMargin = dp(8);

        LinearLayout habHdr = new LinearLayout(activity);
        habHdr.setGravity(Gravity.CENTER_VERTICAL);
        habHdr.addView(txt("Habitat: Kalos", 12f, KALOS_CYAN, true), new LinearLayout.LayoutParams(0, -2, 1f));
        habHdr.addView(badge(pinLocs.size() + (pinLocs.size() == 1 ? " Zone" : " Zones"), 0xff1e3a8a));
        habCard.addView(habHdr);

        PokeZTheme.KalosHabitatMapView habMap = new PokeZTheme.KalosHabitatMapView(activity);
        habMap.setZones(pinLocs);
        LinearLayout.LayoutParams hmlp = wide
                ? new LinearLayout.LayoutParams(-1, 0, 1f)
                : new LinearLayout.LayoutParams(-1, dp(190));
        hmlp.topMargin = dp(6);
        habCard.addView(habMap, hmlp);

        if (wide) {
            LinearLayout split2 = new LinearLayout(activity);
            split2.setOrientation(LinearLayout.HORIZONTAL);

            LinearLayout col2 = new LinearLayout(activity);
            col2.setOrientation(LinearLayout.VERTICAL);
            col2.addView(heroStage, new LinearLayout.LayoutParams(-1, 0, 1.12f));
            col2.addView(statsCard, scp);
            split2.addView(col2, new LinearLayout.LayoutParams(0, -1, 0.98f));

            LinearLayout col3 = new LinearLayout(activity);
            col3.setOrientation(LinearLayout.VERTICAL);
            col3.addView(loreCard);
            col3.addView(habCard, hcp);

            LinearLayout.LayoutParams c3lp = new LinearLayout.LayoutParams(0, -1, 1.06f);
            c3lp.setMarginStart(dp(10));
            split2.addView(col3, c3lp);
            host.addView(split2, new LinearLayout.LayoutParams(-1, 0, 1f));
        } else {
            host.addView(heroStage);
            host.addView(statsCard, scp);
            LinearLayout.LayoutParams lcp = new LinearLayout.LayoutParams(-1, -2);
            lcp.topMargin = dp(8);
            host.addView(loreCard, lcp);
            host.addView(habCard, hcp);
        }
        PokeZTheme.applyTreeFont(activity, host);
        PokeZTheme.makeClickablesInteractive(host);
    }

    private void renderEntrySummary(LinearLayout host, boolean wide, List<JSONObject> navPool) {
        int sid = selectedSpeciesId;
        JSONObject sp = speciesById.get(sid);
        if (sp == null || navPool.isEmpty()) {
            entrySummaryMode = false;
            requestRender();
            return;
        }

        boolean fullUnlocked = !progressionGated || isCaught(sid);
        String name = sp.optString("name", "#" + sid);
        String category = sp.optString("category", "");
        String flavor = sp.optString("flavor", "");
        int t1 = sp.optInt("t1", 0);
        int t2 = sp.optInt("t2", 255);
        int tint = (t1 >= 0 && t1 < TYPE_COLORS.length) ? TYPE_COLORS[t1] : KALOS_CYAN;
        int formCount = Math.max(1, sp.optInt("form_count", 1));
        final int activeForm = formIdx % formCount;

        int curPos = 0;
        for (int i = 0; i < navPool.size(); i++) {
            if (navPool.get(i).optInt("id") == sid) {
                curPos = i;
                break;
            }
        }
        final int prevSid = navPool.get((curPos + navPool.size() - 1) % navPool.size()).optInt("id", sid);
        final int nextSid = navPool.get((curPos + 1) % navPool.size()).optInt("id", sid);

        // Top Bar
        LinearLayout topHdr = new LinearLayout(activity);
        topHdr.setGravity(Gravity.CENTER_VERTICAL);
        topHdr.setPadding(0, 0, 0, dp(8));

        TextView backDexBtn = pillBtn("← Pokédex", 0xff1e293b, STROKE_SUB, () -> {
            entrySummaryMode = false;
            requestRender();
        });
        topHdr.addView(backDexBtn);

        TextView idNameTv = txt("  " + formatDexHeroTitle(sp) + " ", 19, 0xffffffff, true);
        idNameTv.setSingleLine(true);
        idNameTv.setEllipsize(TextUtils.TruncateAt.END);
        topHdr.addView(idNameTv);

        if (isCaught(sid)) {
            ImageView ballIv = PokeZSprites.pokeballIconView(activity, 4, 20);
            LinearLayout.LayoutParams blp = (LinearLayout.LayoutParams) ballIv.getLayoutParams();
            blp.setMarginEnd(dp(6));
            topHdr.addView(ballIv, blp);
        } else if (isRecorded(sid)) {
            View ring = PokeZTheme.iconView(activity, PokeZTheme.ICON_UNCAUGHT_RING, 18, SEEN_AMBER);
            LinearLayout.LayoutParams rlp = (LinearLayout.LayoutParams) ring.getLayoutParams();
            rlp.setMarginEnd(dp(6));
            topHdr.addView(ring, rlp);
        }

        topHdr.addView(richTypePill(t1));
        if (t2 != 255 && t2 != t1) {
            LinearLayout p2 = richTypePill(t2);
            LinearLayout.LayoutParams p2lp = new LinearLayout.LayoutParams(-2, -2);
            p2lp.setMarginStart(dp(6));
            topHdr.addView(p2, p2lp);
        }

        topHdr.addView(new View(activity), new LinearLayout.LayoutParams(dp(8), 1, 1f));

        TextView prevBtn = pillBtn("◀ " + formatDexNavNumber(speciesById.get(prevSid), prevSid),
                KALOS_NAVY, STROKE_SUB, () -> {
            selectedSpeciesId = prevSid;
            formIdx = 0;
            femaleToggle = false;
            focusedZone = null;
            requestRender();
        });
        TextView nextBtn = pillBtn(formatDexNavNumber(speciesById.get(nextSid), nextSid) + " ▶",
                KALOS_NAVY, STROKE_SUB, () -> {
            selectedSpeciesId = nextSid;
            formIdx = 0;
            femaleToggle = false;
            focusedZone = null;
            requestRender();
        });
        TextView bBackBtn = pillBtn("B: Back", 0xff1e293b, STROKE_SUB, () -> {
            entrySummaryMode = false;
            requestRender();
        });
        LinearLayout.LayoutParams nblp = new LinearLayout.LayoutParams(-2, -2);
        nblp.setMarginStart(dp(5));
        LinearLayout.LayoutParams bblp = new LinearLayout.LayoutParams(-2, -2);
        bblp.setMarginStart(dp(8));
        topHdr.addView(prevBtn);
        topHdr.addView(nextBtn, nblp);
        topHdr.addView(bBackBtn, bblp);
        host.addView(topHdr);

        LinearLayout split = new LinearLayout(activity);
        split.setOrientation(wide ? LinearLayout.HORIZONTAL : LinearLayout.VERTICAL);

        // LEFT COLUMN (40%)
        LinearLayout leftCol = new LinearLayout(activity);
        leftCol.setOrientation(LinearLayout.VERTICAL);

        boolean allowShiny = fullUnlocked;
        boolean effectiveShiny = allowShiny && shinyToggle;
        boolean hasFemale = sp.optBoolean("has_female", false);
        boolean hasSeparateFemale = hasFemale && sid != 678;
        boolean effectiveFemale = hasSeparateFemale && activeForm == 0 && femaleToggle;

        LinearLayout showcase = new LinearLayout(activity);
        showcase.setOrientation(LinearLayout.VERTICAL);
        showcase.setPadding(dp(8), dp(6), dp(8), dp(6));
        showcase.setBackground(PokeZTheme.summaryHeroBackdrop(activity, tint));

        LinearLayout modelStage = new LinearLayout(activity);
        modelStage.setOrientation(LinearLayout.VERTICAL);
        modelStage.setGravity(Gravity.CENTER);
        final ImageView hero3dIv = PokeZSprites.pokemonModelView(
                activity, sid, activeForm, effectiveFemale, effectiveShiny, 132, yawDeg, tint);
        modelStage.addView(hero3dIv);
        TextView rotLbl = txt("↻ Drag horizontally to rotate", 9f, 0xaa93c5fd, false);
        rotLbl.setGravity(Gravity.CENTER);
        modelStage.addView(rotLbl);

        final float[] downX = {0f};
        final int[] startYaw = {yawDeg};
        modelStage.setOnTouchListener((v, ev) -> {
            switch (ev.getActionMasked()) {
                case MotionEvent.ACTION_DOWN:
                    downX[0] = ev.getX();
                    startYaw[0] = yawDeg;
                    v.getParent().requestDisallowInterceptTouchEvent(true);
                    return true;
                case MotionEvent.ACTION_MOVE:
                    int deltaDeg = Math.round((ev.getX() - downX[0]) * 0.65f);
                    yawDeg = ((startYaw[0] + deltaDeg) % 360 + 360) % 360;
                    if (yawDeg > 180) yawDeg -= 360;
                    return true;
                case MotionEvent.ACTION_UP:
                case MotionEvent.ACTION_CANCEL:
                    v.getParent().requestDisallowInterceptTouchEvent(false);
                    return true;
            }
            return false;
        });
        int heroRenderPx = Math.max(140, Math.min(200, dp(132)));
        startModelAnim(hero3dIv, sid, activeForm, effectiveFemale, effectiveShiny, heroRenderPx);
        showcase.addView(modelStage, wide
                ? new LinearLayout.LayoutParams(-1, 0, 1f)
                : new LinearLayout.LayoutParams(-1, -2));

        LinearLayout ctrlRow = new LinearLayout(activity);
        ctrlRow.setGravity(Gravity.CENTER_VERTICAL);
        ctrlRow.setPadding(0, dp(4), 0, 0);
        TextView cryPill = glossBtn("Cry", 0xff1e3a8a, 0xff142654, KALOS_CYAN, () -> {
            PokeZSprites.playPokemonCry(activity, sid, activeForm);
            hero3dIv.animate().scaleX(1.08f).scaleY(1.08f).setDuration(110)
                    .withEndAction(() -> hero3dIv.animate().scaleX(1.0f).scaleY(1.0f).setDuration(140).start())
                    .start();
        });
        cryPill.setPadding(dp(9), dp(6), dp(9), dp(6));
        PokeZTheme.setLeftIcon(activity, cryPill, PokeZTheme.ICON_CRY, 16, 6);
        ctrlRow.addView(cryPill, new LinearLayout.LayoutParams(0, -2, 0.95f));

        if (allowShiny) {
            TextView shinyPill = glossBtn(shinyToggle ? "Shiny: ON" : "Shiny",
                    shinyToggle ? 0xffd97706 : 0xff1e3a8a,
                    shinyToggle ? 0xff92400e : 0xff142654,
                    shinyToggle ? KALOS_GOLD : 0xff60a5fa, () -> {
                        shinyToggle = !shinyToggle;
                        requestRender();
                    });
            shinyPill.setPadding(dp(9), dp(6), dp(9), dp(6));
            PokeZTheme.setLeftIcon(activity, shinyPill, PokeZTheme.ICON_SHINY, 16, 6);
            LinearLayout.LayoutParams splp = new LinearLayout.LayoutParams(0, -2, 1f);
            splp.setMarginStart(dp(5));
            ctrlRow.addView(shinyPill, splp);
        }

        int gr = sp.optInt("gender_ratio", 127);
        String midLabel;
        int midBgTop = 0xff1e293b;
        int midBgBot = 0xff0f172a;
        int midStroke = STROKE_SUB;
        if (formCount > 1 && hasSeparateFemale) {
            if (activeForm == 0 && femaleToggle) {
                midLabel = "♀ Base";
                midBgTop = 0xffbe185d;
                midBgBot = 0xff831843;
                midStroke = 0xfff472b6;
            } else if (activeForm == 0) {
                midLabel = "♂ Base";
            } else {
                midLabel = "Form " + (activeForm + 1) + "/" + formCount;
            }
        } else if (hasSeparateFemale) {
            midLabel = femaleToggle ? "♀ Female" : "♂ Male";
            if (femaleToggle) {
                midBgTop = 0xffbe185d;
                midBgBot = 0xff831843;
                midStroke = 0xfff472b6;
            }
        } else if (sid == 678 && formCount > 1) {
            midLabel = activeForm == 0 ? "♂ Male" : "♀ Female";
            if (activeForm > 0) {
                midBgTop = 0xffbe185d;
                midBgBot = 0xff831843;
                midStroke = 0xfff472b6;
            }
        } else if (formCount > 1) {
            midLabel = "Form " + (activeForm + 1) + "/" + formCount;
        } else {
            midLabel = gr == 255 ? "Genderless" : (gr == 0 ? "♂ Only" : (gr == 254 ? "♀ Only" : "♂ / ♀"));
        }
        TextView midPill = glossBtn(midLabel, midBgTop, midBgBot, midStroke, () -> {
            if (formCount > 1 && hasSeparateFemale) {
                if (activeForm == 0 && !femaleToggle) {
                    femaleToggle = true;
                } else {
                    femaleToggle = false;
                    formIdx = (activeForm + 1) % formCount;
                }
                requestRender();
            } else if (hasSeparateFemale) {
                femaleToggle = !femaleToggle;
                requestRender();
            } else if (formCount > 1) {
                formIdx = (activeForm + 1) % formCount;
                requestRender();
            }
        });
        if (formCount > 1 || hasSeparateFemale) {
            midPill.setPadding(dp(9), dp(6), dp(9), dp(6));
            PokeZTheme.setLeftIcon(activity, midPill, PokeZTheme.ICON_SWAP, 15, 5);
        }
        midPill.setPadding(dp(8), dp(6), dp(8), dp(6));
        LinearLayout.LayoutParams mplp = new LinearLayout.LayoutParams(0, -2, 1.05f);
        mplp.setMarginStart(dp(5));
        ctrlRow.addView(midPill, mplp);
        showcase.addView(ctrlRow);
        leftCol.addView(showcase, wide
                ? new LinearLayout.LayoutParams(-1, 0, 0.82f)
                : new LinearLayout.LayoutParams(-1, -2));

        // 2. Bio & Lore Card
        LinearLayout bioCard = cardPanel(11);
        LinearLayout.LayoutParams bcp = new LinearLayout.LayoutParams(-1, -2);
        bcp.topMargin = dp(7);
        if (fullUnlocked) {
            bioCard.addView(txt(!category.isEmpty() ? category : ("Pokédex #" + String.format(Locale.ROOT, "%03d", sid)),
                    14f, 0xffffffff, true));
            int hCm = sp.optInt("height_cm", 0);
            int wHg = sp.optInt("weight_hg", 0);
            if (hCm > 0 || wHg > 0) {
                bioCard.addView(txt(String.format(Locale.US, "Height: %.1f m      Weight: %.1f kg",
                        hCm / 100.0, wHg / 10.0), 11.5f, 0xffcbd5e1, false));
            }
            JSONArray abl = sp.optJSONArray("abl");
            if (abl != null && abl.length() >= 2) {
                int a1 = abl.optInt(0);
                int a2 = abl.optInt(1);
                int aH = abl.length() > 2 ? abl.optInt(2) : 0;
                String stdAbl = (a2 > 0 && a2 != a1) ? (abilityName(a1) + " · " + abilityName(a2)) : abilityName(a1);
                TextView abTv = txt("Abilities: " + stdAbl, 11.5f, 0xffe2e8f0, true);
                abTv.setPadding(0, dp(3), 0, 0);
                bioCard.addView(abTv);
                if (aH > 0 && aH != a1 && aH != a2) {
                    bioCard.addView(txt("Hidden: " + abilityName(aH), 11.5f, 0xff7dd3fc, true));
                }
            }
            if (!flavor.isEmpty()) {
                TextView flTv = txt(flavor, 12f, 0xffe2e8f0, false);
                flTv.setLineSpacing(dp(2), 1.0f);
                flTv.setPadding(0, dp(5), 0, 0);
                bioCard.addView(flTv);
            }
        } else {
            bioCard.addView(txt("Pokédex Entry Locked", 14f, SEEN_AMBER, true));
            TextView lockBio = txt("Catch " + name + " to unlock its Pokédex Lore, classification, height, weight, and abilities.",
                    12f, 0xffcbd5e1, false);
            lockBio.setPadding(0, dp(5), 0, 0);
            bioCard.addView(lockBio);
        }
        leftCol.addView(bioCard, bcp);

        // 3. Habitat Map Card (Always shown)
        JSONArray zIds = sp.optJSONArray("zones");
        List<String> pinLocs = new ArrayList<>();
        if (zIds != null) {
            for (int i = 0; i < zIds.length(); i++) {
                JSONObject z = zoneById.get(zIds.optInt(i));
                if (z != null) pinLocs.add(z.optString("loc", "Zone #" + z.optInt("id")));
            }
        }
        LinearLayout habCard = cardPanel(10);
        LinearLayout.LayoutParams hcp = wide
                ? new LinearLayout.LayoutParams(-1, 0, 1.18f)
                : new LinearLayout.LayoutParams(-1, -2);
        hcp.topMargin = dp(7);
        habCard.addView(txt("Habitat: Kalos", 12f, 0xffe2e8f0, true));
        final PokeZTheme.KalosHabitatMapView habMap = new PokeZTheme.KalosHabitatMapView(activity);
        habMap.setZones(pinLocs);
        habMap.setFocusedZone(focusedZone);
        LinearLayout.LayoutParams hmlp = wide
                ? new LinearLayout.LayoutParams(-1, 0, 1f)
                : new LinearLayout.LayoutParams(-1, dp(165));
        hmlp.topMargin = dp(5);
        habCard.addView(habMap, hmlp);
        leftCol.addView(habCard, hcp);

        // RIGHT COLUMN (60%)
        LinearLayout rightCol = new LinearLayout(activity);
        rightCol.setOrientation(LinearLayout.VERTICAL);

        // 1. BASE STATS Card
        LinearLayout statsCard = cardPanel(10);
        statsCard.addView(txt("BASE STATS", 11.5f, fullUnlocked ? KALOS_CYAN : SEEN_AMBER, true));
        if (fullUnlocked) {
            JSONArray baseStatsArr = sp.optJSONArray("stats");
            if (baseStatsArr != null && baseStatsArr.length() == 6) {
                int[] baseStats = new int[6];
                int maxBase = 60;
                int bst = 0;
                for (int i = 0; i < 6; i++) {
                    baseStats[i] = baseStatsArr.optInt(i);
                    bst += baseStats[i];
                    if (baseStats[i] > maxBase) maxBase = baseStats[i];
                }

                LinearLayout bsRow = new LinearLayout(activity);
                bsRow.setGravity(Gravity.CENTER_VERTICAL);
                bsRow.setPadding(0, dp(3), 0, 0);

                PokeZSprites.StatRadarView radar = new PokeZSprites.StatRadarView(activity);
                radar.setStats(baseStats, Math.max(110, maxBase + 20), tint);
                bsRow.addView(radar, new LinearLayout.LayoutParams(0, dp(164), 0.94f));

                LinearLayout barsCol = new LinearLayout(activity);
                barsCol.setOrientation(LinearLayout.VERTICAL);
                barsCol.setPadding(dp(8), 0, 0, 0);
                String[] sNames = {"HP", "Attack", "Defense", "Speed", "Sp. Atk", "Sp. Def"};
                int[] barTop = {0xff4ade80, 0xfffb923c, 0xfffacc15, 0xffc084fc, 0xff38bdf8, 0xff34d399};
                int[] barBot = {0xff16a34a, 0xffea580c, 0xffca8a04, 0xff9333ea, 0xff0284c7, 0xff059669};
                int[] order = {0, 1, 2, 4, 5, 3};
                for (int idx : order) {
                    int val = baseStats[idx];
                    LinearLayout sr = new LinearLayout(activity);
                    sr.setGravity(Gravity.CENTER_VERTICAL);
                    sr.setPadding(0, dp(2), 0, dp(2));
                    TextView sl = txt(sNames[idx] + ":", 10.5f, 0xffcbd5e1, false);
                    sr.addView(sl, new LinearLayout.LayoutParams(dp(56), -2));
                    sr.addView(PokeZTheme.statBarView(activity, val, 180, barTop[idx], barBot[idx], 7),
                            new LinearLayout.LayoutParams(0, dp(7), 1f));
                    TextView sv = txt(String.valueOf(val), 11f, 0xffffffff, true);
                    sv.setGravity(Gravity.END);
                    sr.addView(sv, new LinearLayout.LayoutParams(dp(30), -2));
                    barsCol.addView(sr);
                }
                TextView bstLine = txt(String.format(Locale.ROOT,
                        "BST: %d     Catch Rate: %d", bst, sp.optInt("catch_rate", 45)), 11.5f, 0xffffffff, true);
                bstLine.setPadding(0, dp(5), 0, 0);
                barsCol.addView(bstLine);
                bsRow.addView(barsCol, new LinearLayout.LayoutParams(0, -2, 1.06f));
                statsCard.addView(bsRow);
            }
        } else {
            TextView lockMsg = txt("Catch " + name + " to unlock Base Stats, Stat Radar Hexagon & Catch Rate.",
                    12f, 0xff94a3b8, false);
            lockMsg.setPadding(0, dp(10), 0, dp(10));
            statsCard.addView(lockMsg);
        }
        rightCol.addView(statsCard);

        // 2. EVOLUTION CHAIN Card
        LinearLayout evoCard = cardPanel(10);
        LinearLayout.LayoutParams ecp = new LinearLayout.LayoutParams(-1, -2);
        ecp.topMargin = dp(8);
        evoCard.addView(txt("EVOLUTION CHAIN", 11.5f, KALOS_CYAN, true));
        HorizontalScrollView evoScroll = new HorizontalScrollView(activity);
        evoScroll.setHorizontalScrollBarEnabled(false);
        evoScroll.addView(buildEvolutionTreeView(sid, fullUnlocked));
        LinearLayout.LayoutParams eslp = new LinearLayout.LayoutParams(-1, -2);
        eslp.topMargin = dp(5);
        evoCard.addView(evoScroll, eslp);
        rightCol.addView(evoCard, ecp);

        // 3. SPAWN LOCATIONS & RATES Card
        LinearLayout spawnCard = cardPanel(10);
        LinearLayout.LayoutParams swcp = wide
                ? new LinearLayout.LayoutParams(-1, 0, 1f)
                : new LinearLayout.LayoutParams(-1, -2);
        swcp.topMargin = dp(8);
        spawnCard.addView(txt(fullUnlocked ? "SPAWN LOCATIONS & RATES" : "KNOWN HABITATS (CATCH FOR EXACT RATES)",
                11.5f, KALOS_CYAN, true));

        List<SpawnRowData> spawnRows = new ArrayList<>();
        if (zIds != null) {
            for (int i = 0; i < zIds.length(); i++) {
                JSONObject z = zoneById.get(zIds.optInt(i));
                if (z == null) continue;
                String loc = z.optString("loc", "Zone #" + z.optInt("id"));
                JSONArray slots = z.optJSONArray("slots");
                Map<String, int[]> grouped = new LinkedHashMap<>();
                Map<String, Integer> methodSlotIdx = new LinkedHashMap<>();
                if (slots != null) {
                    for (int j = 0; j < slots.length(); j++) {
                        JSONObject sl = slots.optJSONObject(j);
                        if (sl == null) continue;
                        String method = sl.optString("method", "Grass");
                        int pos = methodSlotIdx.containsKey(method) ? methodSlotIdx.get(method) : 0;
                        methodSlotIdx.put(method, pos + 1);
                        if (sl.optInt("sp") != sid) continue;
                        int w = xySlotWeight(method, pos);
                        int[] cur = grouped.get(method);
                        if (cur == null) {
                            grouped.put(method, new int[]{w, sl.optInt("min"), sl.optInt("max")});
                        } else {
                            cur[0] += w;
                            cur[1] = Math.min(cur[1], sl.optInt("min"));
                            cur[2] = Math.max(cur[2], sl.optInt("max"));
                        }
                    }
                }
                for (Map.Entry<String, int[]> me : grouped.entrySet()) {
                    int[] mv = me.getValue();
                    spawnRows.add(new SpawnRowData(loc, me.getKey(), mv[1], mv[2], Math.min(100, mv[0])));
                }
            }
        }

        LinearLayout tableBox = new LinearLayout(activity);
        tableBox.setOrientation(LinearLayout.VERTICAL);
        tableBox.setClipToOutline(true);
        tableBox.setBackground(PokeZTheme.glassPanel(activity, 0xbb091529, 0xbb060f1e, 0x4438bdf8, 1, 8));

        LinearLayout hdrRow = new LinearLayout(activity);
        hdrRow.setGravity(Gravity.CENTER_VERTICAL);
        hdrRow.setBackgroundColor(0xcc0e2240);
        hdrRow.setPadding(dp(10), dp(6), dp(10), dp(6));
        hdrRow.addView(txt("Location", 11.5f, 0xff93c5fd, true), new LinearLayout.LayoutParams(0, -2, 1.15f));
        hdrRow.addView(txt("Method", 11.5f, 0xff93c5fd, true), new LinearLayout.LayoutParams(0, -2, 1.35f));
        hdrRow.addView(txt("Lv.", 11.5f, 0xff93c5fd, true), new LinearLayout.LayoutParams(dp(56), -2));
        TextView chHdr = txt("Chance", 11.5f, 0xff93c5fd, true);
        chHdr.setGravity(Gravity.END);
        hdrRow.addView(chHdr, new LinearLayout.LayoutParams(dp(56), -2));
        tableBox.addView(hdrRow);

        View hdrDivider = new View(activity);
        hdrDivider.setBackgroundColor(0x5538bdf8);
        tableBox.addView(hdrDivider, new LinearLayout.LayoutParams(-1, Math.max(1, dp(1))));

        ScrollView spScroll = new ScrollView(activity);
        LinearLayout spList = new LinearLayout(activity);
        spList.setOrientation(LinearLayout.VERTICAL);

        if (!spawnRows.isEmpty()) {
            final List<LinearLayout> rowViews = new ArrayList<>();
            for (int rIdx = 0; rIdx < spawnRows.size(); rIdx++) {
                final SpawnRowData srData = spawnRows.get(rIdx);
                final int rowBgDefault = (rIdx % 2 == 1) ? 0x1a1e3a5f : 0x00000000;
                final LinearLayout sRow = new LinearLayout(activity);
                sRow.setOrientation(LinearLayout.HORIZONTAL);
                sRow.setGravity(Gravity.CENTER_VERTICAL);
                sRow.setPadding(dp(10), dp(6), dp(10), dp(6));
                boolean isFoc = focusedZone != null && focusedZone.equalsIgnoreCase(srData.loc);
                sRow.setBackgroundColor(isFoc ? 0xbb163a70 : rowBgDefault);

                TextView locTv = txt(srData.loc, 11.5f, 0xffffffff, true);
                locTv.setSingleLine(true);
                locTv.setEllipsize(TextUtils.TruncateAt.END);
                sRow.addView(locTv, new LinearLayout.LayoutParams(0, -2, 1.15f));

                LinearLayout methCell = new LinearLayout(activity);
                methCell.setGravity(Gravity.CENTER_VERTICAL);
                int habIc = PokeZTheme.ICON_GRASS;
                String fm = srData.method.toLowerCase(Locale.ROOT);
                if (fm.contains("flower")) habIc = PokeZTheme.ICON_FLOWERS;
                else if (fm.contains("surf") || fm.contains("rod")) habIc = PokeZTheme.ICON_WATER;
                else if (fm.contains("rock") || fm.contains("cave")) habIc = PokeZTheme.ICON_CAVE;
                View hIv = PokeZTheme.iconView(activity, habIc, 14, 0);
                LinearLayout.LayoutParams hilp = (LinearLayout.LayoutParams) hIv.getLayoutParams();
                hilp.setMarginEnd(dp(5));
                methCell.addView(hIv, hilp);
                TextView mTv = txt(srData.method, 11.5f, 0xffe2e8f0, false);
                mTv.setSingleLine(true);
                mTv.setEllipsize(TextUtils.TruncateAt.END);
                methCell.addView(mTv);
                sRow.addView(methCell, new LinearLayout.LayoutParams(0, -2, 1.35f));

                String lvStr = !fullUnlocked ? "—"
                        : (srData.minLv == srData.maxLv ? ("Lv. " + srData.minLv) : ("Lv. " + srData.minLv + "-" + srData.maxLv));
                sRow.addView(txt(lvStr, 11.5f, 0xffcbd5e1, false), new LinearLayout.LayoutParams(dp(56), -2));

                if (fullUnlocked) {
                    boolean highRate = srData.chancePct >= 50;
                    TextView chPill = txt(srData.chancePct + "%", 10.5f, 0xffffffff, true);
                    chPill.setGravity(Gravity.CENTER);
                    chPill.setPadding(dp(7), dp(2), dp(7), dp(2));
                    chPill.setBackground(PokeZTheme.glossButton(activity,
                            highRate ? 0xff22c55e : 0xff06b6d4,
                            highRate ? 0xff15803d : 0xff0284c7,
                            highRate ? 0xff86efac : 0xff7dd3fc, 8));
                    sRow.addView(chPill, new LinearLayout.LayoutParams(dp(56), -2));
                } else {
                    TextView chDash = txt("—", 11.5f, 0xff64748b, false);
                    chDash.setGravity(Gravity.END);
                    sRow.addView(chDash, new LinearLayout.LayoutParams(dp(56), -2));
                }

                rowViews.add(sRow);
                sRow.setTag(srData.loc);
                sRow.setOnClickListener(v -> {
                    focusedZone = srData.loc;
                    habMap.setFocusedZone(srData.loc);
                    for (int ri = 0; ri < rowViews.size(); ri++) {
                        LinearLayout rv = rowViews.get(ri);
                        boolean hit = srData.loc.equals(rv.getTag());
                        rv.setBackgroundColor(hit ? 0xbb163a70 : ((ri % 2 == 1) ? 0x1a1e3a5f : 0x00000000));
                    }
                });

                spList.addView(sRow, new LinearLayout.LayoutParams(-1, -2));
                if (rIdx + 1 < spawnRows.size()) {
                    View rowDiv = new View(activity);
                    rowDiv.setBackgroundColor(0x2e38bdf8);
                    spList.addView(rowDiv, new LinearLayout.LayoutParams(-1, Math.max(1, dp(1))));
                }
            }
        } else {
            LinearLayout emptyRow = new LinearLayout(activity);
            emptyRow.setOrientation(LinearLayout.HORIZONTAL);
            emptyRow.setGravity(Gravity.CENTER_VERTICAL);
            emptyRow.setPadding(dp(10), dp(10), dp(10), dp(10));
            emptyRow.addView(txt("—", 11.5f, 0xff64748b, true), new LinearLayout.LayoutParams(0, -2, 1.15f));
            emptyRow.addView(txt("No wild encounter data (Starter, Gift, Fossil, Trade, or Evolution)",
                    11f, 0xff94a3b8, false), new LinearLayout.LayoutParams(0, -2, 1.35f));
            emptyRow.addView(txt("—", 11.5f, 0xff64748b, false), new LinearLayout.LayoutParams(dp(56), -2));
            TextView chDash = txt("—", 11.5f, 0xff64748b, false);
            chDash.setGravity(Gravity.END);
            emptyRow.addView(chDash, new LinearLayout.LayoutParams(dp(56), -2));
            spList.addView(emptyRow, new LinearLayout.LayoutParams(-1, -2));
        }

        spScroll.addView(spList);
        tableBox.addView(spScroll, wide
                ? new LinearLayout.LayoutParams(-1, 0, 1f)
                : new LinearLayout.LayoutParams(-1, dp(150)));
        LinearLayout.LayoutParams tblp = wide
                ? new LinearLayout.LayoutParams(-1, 0, 1f)
                : new LinearLayout.LayoutParams(-1, -2);
        tblp.topMargin = dp(6);
        spawnCard.addView(tableBox, tblp);
        rightCol.addView(spawnCard, swcp);

        if (wide) {
            split.addView(leftCol, new LinearLayout.LayoutParams(0, -1, 0.86f));
            LinearLayout.LayoutParams rclp = new LinearLayout.LayoutParams(0, -1, 1.24f);
            rclp.setMarginStart(dp(12));
            split.addView(rightCol, rclp);
        } else {
            split.addView(leftCol, new LinearLayout.LayoutParams(-1, -2));
            LinearLayout.LayoutParams rclp = new LinearLayout.LayoutParams(-1, -2);
            rclp.topMargin = dp(10);
            split.addView(rightCol, rclp);
        }
        host.addView(split, wide
                ? new LinearLayout.LayoutParams(-1, 0, 1f)
                : new LinearLayout.LayoutParams(-1, -2));
        PokeZTheme.applyTreeFont(activity, host);
        PokeZTheme.makeClickablesInteractive(host);
    }

    private LinearLayout buildEvolutionNode(int sid, boolean isCurrent) {
        boolean known = !progressionGated || isRecorded(sid);
        if (!known) {
            LinearLayout hiddenNode = new LinearLayout(activity);
            hiddenNode.setOrientation(LinearLayout.VERTICAL);
            hiddenNode.setGravity(Gravity.CENTER_HORIZONTAL);
            hiddenNode.setPadding(dp(10), dp(8), dp(10), dp(8));
            hiddenNode.setBackground(PokeZTheme.glassPanel(activity,
                    0xff0d1729, 0xff091120, STROKE_SUB, 1, 10));
            View qIc = PokeZTheme.iconView(activity, PokeZTheme.ICON_UNCAUGHT_RING, 34, 0xff475569);
            hiddenNode.addView(qIc);
            TextView qNm = txt("???", 11f, 0xff64748b, true);
            qNm.setGravity(Gravity.CENTER);
            qNm.setPadding(0, dp(4), 0, 0);
            hiddenNode.addView(qNm);
            return hiddenNode;
        }

        JSONObject spObj = speciesById.get(sid);
        int t1 = spObj != null ? spObj.optInt("t1", 0) : 0;
        int tint = (t1 >= 0 && t1 < TYPE_COLORS.length) ? TYPE_COLORS[t1] : KALOS_BLUE;

        LinearLayout node = new LinearLayout(activity);
        node.setOrientation(LinearLayout.VERTICAL);
        node.setGravity(Gravity.CENTER_HORIZONTAL);
        node.setPadding(dp(8), dp(6), dp(8), dp(6));
        node.setBackground(PokeZTheme.glassPanel(
                activity,
                isCurrent ? 0xff224982 : PokeZTheme.BG_CARD_TOP,
                isCurrent ? 0xff132b54 : PokeZTheme.BG_CARD_BOT,
                isCurrent ? KALOS_CYAN : STROKE_SUB, isCurrent ? 2 : 1, 10));
        node.addView(PokeZSprites.pokemonIconView(activity, sid, 42, tint));

        TextView nm = txt(speciesName(sid), 11f, 0xffffffff, true);
        nm.setGravity(Gravity.CENTER);
        nm.setMaxWidth(dp(88));
        nm.setSingleLine(true);
        nm.setEllipsize(TextUtils.TruncateAt.END);
        node.addView(nm);
        if (isCurrent) {
            node.addView(txt("Current", 9f, KALOS_CYAN, true));
        }
        node.setOnClickListener(v -> {
            if (selectedSpeciesId != sid) {
                selectedSpeciesId = sid;
                formIdx = 0;
                femaleToggle = false;
                focusedZone = null;
                requestRender();
            }
        });
        return node;
    }

    private LinearLayout buildEvolutionTreeView(int currentSpeciesId, boolean fullUnlocked) {
        int root = currentSpeciesId;
        Set<Integer> guard = new HashSet<>();
        while (guard.add(root)) {
            List<PreEvoEdge> pre = preEvosById.get(root);
            if (pre == null || pre.isEmpty()) break;
            root = pre.get(0).fromSpecies;
        }

        LinearLayout tree = new LinearLayout(activity);
        tree.setOrientation(LinearLayout.HORIZONTAL);
        tree.setGravity(Gravity.CENTER_VERTICAL);
        tree.addView(buildEvolutionNode(root, root == currentSpeciesId));

        JSONObject rootObj = speciesById.get(root);
        JSONArray stage2Evos = rootObj != null ? rootObj.optJSONArray("evos") : null;
        if (stage2Evos == null || stage2Evos.length() == 0) {
            tree.addView(txt("   Does not evolve", 11.5f, 0xff94a3b8, false));
            return tree;
        }

        LinearLayout s2Col = new LinearLayout(activity);
        s2Col.setOrientation(LinearLayout.VERTICAL);
        for (int i = 0; i < stage2Evos.length(); i++) {
            JSONObject e2 = stage2Evos.optJSONObject(i);
            if (e2 == null) continue;
            int s2Id = e2.optInt("sp");
            String trig2 = fullUnlocked ? describeEvolution(e2.optInt("m"), e2.optInt("a"), itemNames) : "???";

            LinearLayout branch = new LinearLayout(activity);
            branch.setOrientation(LinearLayout.HORIZONTAL);
            branch.setGravity(Gravity.CENTER_VERTICAL);
            if (i > 0) branch.setPadding(0, dp(6), 0, 0);

            TextView trigPill = badge("→ " + trig2, 0xff1e3a8a);
            trigPill.setTextSize(9.5f);
            branch.addView(trigPill);
            branch.addView(buildEvolutionNode(s2Id, s2Id == currentSpeciesId));

            JSONObject s2Obj = speciesById.get(s2Id);
            JSONArray s3Evos = s2Obj != null ? s2Obj.optJSONArray("evos") : null;
            if (s3Evos != null && s3Evos.length() > 0) {
                LinearLayout s3Col = new LinearLayout(activity);
                s3Col.setOrientation(LinearLayout.VERTICAL);
                for (int j = 0; j < s3Evos.length(); j++) {
                    JSONObject e3 = s3Evos.optJSONObject(j);
                    if (e3 == null) continue;
                    int s3Id = e3.optInt("sp");
                    String trig3 = fullUnlocked ? describeEvolution(e3.optInt("m"), e3.optInt("a"), itemNames) : "???";

                    LinearLayout b3 = new LinearLayout(activity);
                    b3.setOrientation(LinearLayout.HORIZONTAL);
                    b3.setGravity(Gravity.CENTER_VERTICAL);
                    if (j > 0) b3.setPadding(0, dp(5), 0, 0);

                    TextView trig3Pill = badge("→ " + trig3, 0xff0f3b57);
                    trig3Pill.setTextSize(9.5f);
                    b3.addView(trig3Pill);
                    b3.addView(buildEvolutionNode(s3Id, s3Id == currentSpeciesId));
                    s3Col.addView(b3);
                }
                LinearLayout.LayoutParams s3lp = new LinearLayout.LayoutParams(-2, -2);
                s3lp.setMarginStart(dp(6));
                branch.addView(s3Col, s3lp);
            }
            s2Col.addView(branch);
        }
        LinearLayout.LayoutParams s2lp = new LinearLayout.LayoutParams(-2, -2);
        s2lp.setMarginStart(dp(6));
        tree.addView(s2Col, s2lp);
        return tree;
    }
}
