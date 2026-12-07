package io.github.zakuro.android;

import android.app.Activity;
import android.app.AlertDialog;
import android.graphics.Typeface;
import android.graphics.drawable.GradientDrawable;
import android.os.Handler;
import android.os.Looper;
import android.text.Editable;
import android.text.TextUtils;
import android.text.TextWatcher;
import android.util.SparseArray;
import android.view.Gravity;
import android.view.KeyEvent;
import android.view.View;
import android.view.Window;
import android.view.WindowManager;
import android.widget.AdapterView;
import android.widget.ArrayAdapter;
import android.widget.EditText;
import android.widget.HorizontalScrollView;
import android.widget.ImageView;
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
 * Unified Native Gen 6 / Fold-Adaptive Kalos Menu Hub (Milestones 5B-5D):
 * - Screen 03: Pokemon Party (2x3 Grid + Master-Detail Inspector + Quick Heal / Switch / Item)
 * - Screen 06: Pokemon Summary Sub-Menu (Pedestal Sprite + 6-Stat Radar Hexagon + Moves + Evos)
 * - Screen 04: Kalos Pokedex (Filterable List + Hero Sprite + Evolution + Where to Catch / Spawns)
 * - Screen 05: Bag & Inventory (5 Live Pouches w/ ROM Item Icons + Use / Give / Sort)
 * - Screen 07: PC Box Storage (31 Live Boxes + Party Dock + Swap / Move)
 * - Screen 09: Trainer Card & Save / Settings (Badges, Money, Play Time, Save, & low-priority 3DS PSS/Amie/ST buttons)
 */
final class PokeZMenuHub {
    private static final int BG_CANVAS = 0xff09111f;
    private static final int BG_PANEL = 0xff101c33;
    private static final int BG_CARD = 0xff162544;
    private static final int STROKE_SUB = 0xff28426e;
    private static final int KALOS_NAVY = 0xff18325a;
    private static final int KALOS_BLUE = 0xff2563eb;
    private static final int KALOS_CYAN = 0xff38bdf8;
    private static final int KALOS_GOLD = 0xffeab308;
    private static final int CAUGHT_GREEN = 0xff16a34a;
    private static final int SEEN_AMBER = 0xffd97706;

    private static final String[] TYPE_NAMES = {
        "Normal", "Fighting", "Flying", "Poison", "Ground", "Rock", "Bug", "Ghost", "Steel",
        "Fire", "Water", "Grass", "Electric", "Psychic", "Ice", "Dragon", "Dark", "Fairy"
    };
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
    private static final String[] GYM_LEADERS = {
        "Bug (Viola)", "Rock (Grant)", "Fight (Korrina)", "Grass (Ramos)",
        "Elec (Clemont)", "Fairy (Valerie)", "Psychic (Olympia)", "Ice (Wulfric)"
    };
    private static final String[] HM_NAMES = {
        "Fly", "Surf", "Cut", "Strength", "Rock Smash", "Waterfall", "Dig", "Flash", "Sweet Scent"
    };
    private static final int[] HM_IDS = {19, 57, 15, 70, 249, 127, 91, 148, 230};

    interface HubCallbacks {
        void onDismiss();
        void onOpenCompanion(int initialTab);
        void onOpenWardrobe();
        void onOpenSettings();
        void onClassic3dsAction(int uiActionCode);
    }

    private final Activity activity;
    private final Palette p;
    private final String titleId;
    private final HubCallbacks callbacks;
    private final Handler handler = new Handler(Looper.getMainLooper());

    private AlertDialog dialog;
    private LinearLayout navRow;
    private LinearLayout bodyHost;
    private TextView subtitleTv;

    private int activeTab; // 0=Party, 1=Pokédex, 2=Bag, 3=PC Box, 4=Trainer & Save
    private boolean dataLoading = true;
    private JSONObject dexRoot;
    private JSONObject saveSummary;
    private JSONObject liveHudObj;
    private JSONObject liveBagObj;
    private JSONObject livePcBoxObj;

    private final SparseArray<JSONObject> speciesById = new SparseArray<>();
    private final SparseArray<JSONObject> moveById = new SparseArray<>();
    private final SparseArray<JSONObject> zoneById = new SparseArray<>();
    private final SparseArray<List<PreEvoEdge>> preEvosById = new SparseArray<>();
    private final List<JSONObject> allSpecies = new ArrayList<>();
    private final List<String> abilityNames = new ArrayList<>();
    private final List<String> itemNames = new ArrayList<>();
    private final Set<Integer> caughtSet = new HashSet<>();
    private final Set<Integer> seenSet = new HashSet<>();

    // Screen state
    private int selectedPartyIdx = 0;
    private int partySwapSourceIdx = -1;
    private boolean partySummaryMode = false;
    private int summarySubTab = 0; // 0=Stats/Moves, 1=Learnset/Info

    private int selectedDexSpeciesId = 653;
    private int dexFilterMode = 0; // 0=All, 1=Caught, 2=Seen, 3=Missing
    private int dexTypeFilter = -1;
    private String dexQuery = "";

    private int bagPocket = 1; // 0=Items, 1=Medicine, 2=Balls, 3=TMs/HMs, 4=Berries, 5=Key Items
    private int bagSelectedItemId = -1;
    private int bagTargetPartyIdx = 0;

    private int pcBoxIdx = 0;
    private int pcSelectedSlot = -1;
    private String pcQuery = "";

    private boolean destroyed = false;

    private static final class PreEvoEdge {
        final int fromSpecies;
        final int method;
        final int arg;
        PreEvoEdge(int fromSpecies, int method, int arg) {
            this.fromSpecies = fromSpecies;
            this.method = method;
            this.arg = arg;
        }
    }

    static void show(Activity activity, Palette p, String titleId, int initialTab, HubCallbacks callbacks) {
        new PokeZMenuHub(activity, p, titleId, initialTab, callbacks).open();
    }

    private PokeZMenuHub(Activity activity, Palette p, String titleId, int initialTab, HubCallbacks callbacks) {
        this.activity = activity;
        this.p = p;
        this.titleId = titleId == null ? "" : titleId.toUpperCase(Locale.ROOT);
        this.activeTab = Math.max(0, Math.min(4, initialTab));
        this.callbacks = callbacks;
    }

    private int dp(float v) {
        return Math.round(v * activity.getResources().getDisplayMetrics().density);
    }

    private boolean isWideFold() {
        return activity.getResources().getDisplayMetrics().widthPixels >= dp(600);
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
        tv.setPadding(dp(6), dp(2), dp(6), dp(2));
        tv.setBackground(boxBg(color, 0, 0, 5));
        LinearLayout.LayoutParams lp = new LinearLayout.LayoutParams(-2, -2);
        lp.setMarginEnd(dp(4));
        tv.setLayoutParams(lp);
        return tv;
    }

    private TextView typeBadge(int typeId) {
        int color = (typeId >= 0 && typeId < TYPE_COLORS.length) ? TYPE_COLORS[typeId] : 0xff64748b;
        String label = (typeId >= 0 && typeId < TYPE_SHORT.length) ? TYPE_SHORT[typeId] : "???";
        return badge(label, color);
    }

    private TextView pillBtn(String s, int bg, int stroke, Runnable onClick) {
        TextView tv = txt(s, 11, 0xffffffff, true);
        tv.setGravity(Gravity.CENTER);
        tv.setPadding(dp(10), dp(7), dp(10), dp(7));
        tv.setBackground(boxBg(bg, stroke, 1, 8));
        if (onClick != null) tv.setOnClickListener(v -> onClick.run());
        return tv;
    }

    private LinearLayout cardPanel(int padDp) {
        LinearLayout l = new LinearLayout(activity);
        l.setOrientation(LinearLayout.VERTICAL);
        l.setBackground(boxBg(BG_PANEL, STROKE_SUB, 1, 12));
        l.setPadding(dp(padDp), dp(padDp), dp(padDp), dp(padDp));
        return l;
    }

    private void open() {
        LinearLayout root = new LinearLayout(activity);
        root.setOrientation(LinearLayout.VERTICAL);
        root.setBackgroundColor(BG_CANVAS);
        root.setPadding(dp(12), dp(10), dp(12), dp(10));

        // Header bar
        LinearLayout hdr = new LinearLayout(activity);
        hdr.setGravity(Gravity.CENTER_VERTICAL);
        hdr.setPadding(0, 0, 0, dp(8));

        LinearLayout titleCol = new LinearLayout(activity);
        titleCol.setOrientation(LinearLayout.VERTICAL);
        titleCol.addView(txt("POKÉMON Z · KALOS HUB", 15, 0xffffffff, true));
        subtitleTv = txt("Loading live RAM & ROM data…", 10, 0xff93c5fd, false);
        titleCol.addView(subtitleTv);
        hdr.addView(titleCol, new LinearLayout.LayoutParams(0, -2, 1f));

        TextView radarQuick = pillBtn("Map / Radar", KALOS_NAVY, KALOS_CYAN, () -> {
            dismissWithoutCallback();
            callbacks.onOpenCompanion(1);
        });
        LinearLayout.LayoutParams rqp = new LinearLayout.LayoutParams(-2, -2);
        rqp.setMarginEnd(dp(6));
        hdr.addView(radarQuick, rqp);

        TextView closeBtn = pillBtn("✕ Close", 0xff7f1d1d, 0xfff87171, () -> {
            if (dialog != null) dialog.dismiss();
        });
        hdr.addView(closeBtn);
        root.addView(hdr);

        // Top Navigation Tabs
        HorizontalScrollView navScroll = new HorizontalScrollView(activity);
        navScroll.setHorizontalScrollBarEnabled(false);
        navRow = new LinearLayout(activity);
        navRow.setOrientation(LinearLayout.HORIZONTAL);
        String[] tabNames = {"Party", "Pokédex", "Bag", "PC Box", "Trainer & Save"};
        for (int i = 0; i < tabNames.length; i++) {
            final int idx = i;
            TextView tab = txt(tabNames[i], 12, 0xffffffff, true);
            tab.setGravity(Gravity.CENTER);
            tab.setPadding(dp(14), dp(8), dp(14), dp(8));
            tab.setOnClickListener(v -> {
                if (activeTab == idx && partySummaryMode) {
                    partySummaryMode = false;
                }
                activeTab = idx;
                partySwapSourceIdx = -1;
                if (idx == 2) {
                    PokeZCompanion.nativeRequestLiveBag();
                    pollBagAsync(0);
                } else if (idx == 3) {
                    PokeZCompanion.nativeRequestPcBox(pcBoxIdx);
                    pollPcAsync(0);
                }
                styleNavTabs();
                renderTab();
            });
            LinearLayout.LayoutParams tlp = new LinearLayout.LayoutParams(-2, -2);
            tlp.setMarginEnd(dp(6));
            navRow.addView(tab, tlp);
        }
        navScroll.addView(navRow);
        LinearLayout.LayoutParams nsp = new LinearLayout.LayoutParams(-1, -2);
        nsp.bottomMargin = dp(8);
        root.addView(navScroll, nsp);

        // Main Scroll Container
        ScrollView mainScroll = new ScrollView(activity);
        mainScroll.setVerticalScrollBarEnabled(false);
        bodyHost = new LinearLayout(activity);
        bodyHost.setOrientation(LinearLayout.VERTICAL);
        mainScroll.addView(bodyHost, new LinearLayout.LayoutParams(-1, -2));
        root.addView(mainScroll, new LinearLayout.LayoutParams(-1, 0, 1f));

        dialog = new AlertDialog.Builder(activity, android.R.style.Theme_Black_NoTitleBar_Fullscreen)
                .setView(root)
                .create();
        dialog.setOnDismissListener(d -> {
            destroyed = true;
            callbacks.onDismiss();
        });
        dialog.setOnKeyListener((d, code, ev) -> {
            if (code == KeyEvent.KEYCODE_BUTTON_B && ev.getAction() == KeyEvent.ACTION_UP) {
                if (partySummaryMode) {
                    partySummaryMode = false;
                    renderTab();
                } else {
                    d.dismiss();
                }
                return true;
            }
            if ((code == KeyEvent.KEYCODE_BUTTON_L1 || code == KeyEvent.KEYCODE_BUTTON_R1)
                    && ev.getAction() == KeyEvent.ACTION_UP) {
                int step = code == KeyEvent.KEYCODE_BUTTON_L1 ? -1 : 1;
                activeTab = (activeTab + step + 5) % 5;
                partySummaryMode = false;
                partySwapSourceIdx = -1;
                if (activeTab == 2) {
                    PokeZCompanion.nativeRequestLiveBag();
                    pollBagAsync(0);
                } else if (activeTab == 3) {
                    PokeZCompanion.nativeRequestPcBox(pcBoxIdx);
                    pollPcAsync(0);
                }
                styleNavTabs();
                renderTab();
                return true;
            }
            return false;
        });
        dialog.show();
        Window w = dialog.getWindow();
        if (w != null) {
            w.setLayout(WindowManager.LayoutParams.MATCH_PARENT, WindowManager.LayoutParams.MATCH_PARENT);
            w.clearFlags(WindowManager.LayoutParams.FLAG_NOT_FOCUSABLE
                    | WindowManager.LayoutParams.FLAG_ALT_FOCUSABLE_IM);
            w.setSoftInputMode(WindowManager.LayoutParams.SOFT_INPUT_ADJUST_PAN);
        }

        styleNavTabs();
        loadDataAsync();
    }

    private void dismissWithoutCallback() {
        if (dialog != null) {
            dialog.setOnDismissListener(null);
            dialog.dismiss();
        }
        destroyed = true;
    }

    private void styleNavTabs() {
        for (int i = 0; i < navRow.getChildCount(); i++) {
            TextView tv = (TextView) navRow.getChildAt(i);
            boolean sel = (i == activeTab);
            tv.setBackground(boxBg(sel ? KALOS_BLUE : BG_PANEL, sel ? KALOS_CYAN : STROKE_SUB, 1, 9));
            tv.setTextColor(sel ? 0xffffffff : 0xff94a3b8);
        }
    }

    private void loadDataAsync() {
        new Thread(() -> {
            JSONObject live = null;
            try {
                live = new JSONObject(PokeZCompanion.nativeLiveHudJson());
            } catch (Exception ignored) {
            }

            File cacheFile = new File(activity.getFilesDir(), "companion/" + titleId + "/dex_cache.json");
            JSONObject dex = null;
            if (cacheFile.isFile()) {
                try {
                    byte[] raw = SaveManager.readFileBytes(cacheFile);
                    dex = new JSONObject(new String(raw, StandardCharsets.UTF_8));
                } catch (Exception ignored) {
                }
            }

            JSONObject sav = null;
            File mainSav = SaveManager.findMainSaveFile(activity, titleId);
            if (mainSav.isFile()) {
                try {
                    String sJson = PokeZCompanion.nativeInspectSaveJson(mainSav.getAbsolutePath());
                    if (sJson != null && !sJson.isEmpty()) sav = new JSONObject(sJson);
                } catch (Exception ignored) {
                }
            }

            PokeZCompanion.nativeRequestLiveBag();
            PokeZCompanion.nativeRequestPcBox(pcBoxIdx);

            final JSONObject fLive = live;
            final JSONObject fDex = dex;
            final JSONObject fSav = sav;
            handler.postDelayed(() -> {
                if (destroyed) return;
                JSONObject bag = null;
                JSONObject pc = null;
                try {
                    bag = new JSONObject(PokeZCompanion.nativeLiveBagJson());
                } catch (Exception ignored) {
                }
                try {
                    pc = new JSONObject(PokeZCompanion.nativeLivePcBoxJson());
                } catch (Exception ignored) {
                }
                applyLoadedData(fLive, fDex, fSav, bag, pc);
            }, 90L);
        }, "pokez-hub-load").start();
    }

    private void applyLoadedData(JSONObject live, JSONObject dex, JSONObject sav, JSONObject bag, JSONObject pc) {
        dataLoading = false;
        liveHudObj = live;
        dexRoot = dex;
        saveSummary = sav;
        liveBagObj = bag;
        livePcBoxObj = pc;

        speciesById.clear();
        moveById.clear();
        zoneById.clear();
        preEvosById.clear();
        allSpecies.clear();
        abilityNames.clear();
        itemNames.clear();
        caughtSet.clear();
        seenSet.clear();

        if (dex != null) {
            JSONArray ablArr = dex.optJSONArray("abilities");
            if (ablArr != null) for (int i = 0; i < ablArr.length(); i++) abilityNames.add(ablArr.optString(i, ""));
            JSONArray itemArr = dex.optJSONArray("items");
            if (itemArr != null) for (int i = 0; i < itemArr.length(); i++) itemNames.add(itemArr.optString(i, ""));
            JSONArray mvArr = dex.optJSONArray("moves");
            if (mvArr != null) {
                for (int i = 0; i < mvArr.length(); i++) {
                    JSONObject m = mvArr.optJSONObject(i);
                    if (m != null) moveById.put(m.optInt("id"), m);
                }
            }
            JSONArray znArr = dex.optJSONArray("zones");
            if (znArr != null) {
                for (int i = 0; i < znArr.length(); i++) {
                    JSONObject z = znArr.optJSONObject(i);
                    if (z != null) zoneById.put(z.optInt("id"), z);
                }
            }
            JSONArray spArr = dex.optJSONArray("species");
            if (spArr != null) {
                for (int i = 0; i < spArr.length(); i++) {
                    JSONObject s = spArr.optJSONObject(i);
                    if (s == null) continue;
                    int sid = s.optInt("id");
                    speciesById.put(sid, s);
                    allSpecies.add(s);
                    JSONArray evos = s.optJSONArray("evos");
                    if (evos != null) {
                        for (int j = 0; j < evos.length(); j++) {
                            JSONObject e = evos.optJSONObject(j);
                            if (e == null) continue;
                            int target = e.optInt("sp");
                            List<PreEvoEdge> list = preEvosById.get(target);
                            if (list == null) {
                                list = new ArrayList<>();
                                preEvosById.put(target, list);
                            }
                            list.add(new PreEvoEdge(sid, e.optInt("m"), e.optInt("a")));
                        }
                    }
                }
            }
        }
        if (sav != null) {
            JSONArray ca = sav.optJSONArray("caught_ids");
            if (ca != null) for (int i = 0; i < ca.length(); i++) caughtSet.add(ca.optInt(i));
            JSONArray sa = sav.optJSONArray("seen_ids");
            if (sa != null) for (int i = 0; i < sa.length(); i++) seenSet.add(sa.optInt(i));
        }

        JSONArray party = live != null ? live.optJSONArray("party") : null;
        if (party != null && party.length() > 0) {
            JSONObject first = party.optJSONObject(0);
            if (first != null && first.optInt("species") > 0 && speciesById.get(first.optInt("species")) != null) {
                selectedDexSpeciesId = first.optInt("species");
            }
        }

        updateSubtitle();
        renderTab();
    }

    private void updateSubtitle() {
        if (subtitleTv == null) return;
        String loc = "Kalos";
        int zid = liveHudObj != null ? liveHudObj.optInt("zone_id", -1) : -1;
        JSONObject z = zid >= 0 ? zoneById.get(zid) : null;
        if (z != null && !z.optString("loc").isEmpty()) loc = z.optString("loc");
        int badges = liveHudObj != null ? liveHudObj.optInt("badges", 0) : 0;
        int money = liveHudObj != null ? liveHudObj.optInt("money", 0) : 0;
        String tName = liveHudObj != null ? liveHudObj.optString("trainer_name", "") : "";
        StringBuilder sb = new StringBuilder();
        if (!tName.isEmpty()) sb.append(tName).append(" · ");
        sb.append(loc).append(" · ").append(badges).append(" Badges");
        if (money > 0) sb.append(" · ₽").append(String.format(Locale.US, "%,d", money));
        if (!caughtSet.isEmpty()) sb.append(" · ").append(caughtSet.size()).append(" Caught");
        subtitleTv.setText(sb.toString());
    }

    private void refreshLiveHudLater(long delayMs) {
        handler.postDelayed(() -> {
            if (destroyed) return;
            try {
                liveHudObj = new JSONObject(PokeZCompanion.nativeLiveHudJson());
            } catch (Exception ignored) {
            }
            try {
                liveBagObj = new JSONObject(PokeZCompanion.nativeLiveBagJson());
            } catch (Exception ignored) {
            }
            updateSubtitle();
            renderTab();
        }, delayMs);
    }

    private void pollBagAsync(int attempt) {
        handler.postDelayed(() -> {
            if (destroyed) return;
            try {
                JSONObject b = new JSONObject(PokeZCompanion.nativeLiveBagJson());
                liveBagObj = b;
                if (activeTab == 2) renderTab();
                if (!b.optBoolean("valid") && attempt < 5) pollBagAsync(attempt + 1);
            } catch (Exception ignored) {
            }
        }, 70L);
    }

    private void pollPcAsync(int attempt) {
        handler.postDelayed(() -> {
            if (destroyed) return;
            try {
                JSONObject pc = new JSONObject(PokeZCompanion.nativeLivePcBoxJson());
                livePcBoxObj = pc;
                if (activeTab == 3) renderTab();
                JSONArray slots = pc.optJSONArray("slots");
                if ((slots == null || slots.length() == 0) && attempt < 5) pollPcAsync(attempt + 1);
            } catch (Exception ignored) {
            }
        }, 70L);
    }

    private String speciesName(int id) {
        JSONObject s = speciesById.get(id);
        return s != null ? s.optString("name", "#" + id) : ("#" + id);
    }

    private String itemName(int id) {
        if (id <= 0) return "None";
        if (id < itemNames.size()) {
            String n = itemNames.get(id);
            if (n != null && !n.isEmpty()) return n;
        }
        return "Item #" + id;
    }

    private String abilityName(int id) {
        if (id > 0 && id < abilityNames.size()) {
            String n = abilityNames.get(id);
            if (n != null && !n.isEmpty()) return n;
        }
        return "Ability #" + id;
    }

    private String describeEvolution(int method, int arg) {
        String item = itemName(arg);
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

    private String buildCompactEvoHint(int speciesId) {
        JSONObject sp = speciesById.get(speciesId);
        if (sp == null) return "";
        StringBuilder sb = new StringBuilder();
        List<PreEvoEdge> pre = preEvosById.get(speciesId);
        if (pre != null && !pre.isEmpty()) {
            PreEvoEdge e = pre.get(0);
            sb.append("From ").append(speciesName(e.fromSpecies))
              .append(" (").append(describeEvolution(e.method, e.arg)).append(")");
        }
        JSONArray evos = sp.optJSONArray("evos");
        if (evos != null && evos.length() > 0) {
            if (sb.length() > 0) sb.append(" · ");
            sb.append("Next: ");
            for (int i = 0; i < evos.length(); i++) {
                JSONObject e = evos.optJSONObject(i);
                if (e == null) continue;
                if (i > 0) sb.append(" / ");
                sb.append(speciesName(e.optInt("sp")))
                  .append(" (").append(describeEvolution(e.optInt("m"), e.optInt("a"))).append(")");
            }
        }
        return sb.toString();
    }

    private int[] computeStats6(JSONObject mon, JSONObject spObj) {
        int lv = Math.max(1, mon.optInt("level", 1));
        JSONArray bs = spObj != null ? spObj.optJSONArray("stats") : null;
        JSONArray ivs = mon.optJSONArray("ivs");
        JSONArray evs = mon.optJSONArray("evs");
        int nature = mon.optInt("nature", 0);
        int plusStat = nature / 5 + 1;
        int minusStat = nature % 5 + 1;

        int[] out = new int[6];
        out[0] = Math.max(1, mon.optInt("hp_max", 1));
        for (int s = 1; s <= 5; s++) {
            int base = (bs != null && s < bs.length()) ? bs.optInt(s, 50) : 50;
            int iv = (ivs != null && s < ivs.length()) ? ivs.optInt(s, 15) : 15;
            int ev = (evs != null && s < evs.length()) ? evs.optInt(s, 0) : 0;
            int raw = ((2 * base + iv + (ev / 4)) * lv) / 100 + 5;
            // PK6 stats array order: [HP(0), ATK(1), DEF(2), SPE(3), SPA(4), SPD(5)]
            // Gen 6 nature table index order: ATK(1), DEF(2), SPE(3), SPA(4), SPD(5) wait:
            // Wait: 0=Atk,1=Def,2=Spe,3=SpA,4=SpD in Gen 6 -> s-1 matches!
            int statIdx = s;
            if (plusStat != minusStat) {
                if (statIdx == plusStat) raw = (raw * 110) / 100;
                else if (statIdx == minusStat) raw = (raw * 90) / 100;
            }
            out[s] = raw;
        }
        return out;
    }

    private LinearLayout makeHpBar(int hp, int hpMax, int heightDp) {
        LinearLayout bar = new LinearLayout(activity);
        bar.setOrientation(LinearLayout.HORIZONTAL);
        bar.setBackground(boxBg(0xff090f1d, 0xff334155, 1, 3));
        float pct = hpMax > 0 ? Math.max(0f, Math.min(1f, hp / (float) hpMax)) : 0f;
        int color = hp == 0 ? 0xffef4444 : (pct > 0.5f ? 0xff22c55e : (pct > 0.2f ? 0xffeab308 : 0xffef4444));
        View fill = new View(activity);
        fill.setBackgroundColor(color);
        bar.addView(fill, new LinearLayout.LayoutParams(0, dp(heightDp), Math.max(0.001f, pct)));
        View empty = new View(activity);
        bar.addView(empty, new LinearLayout.LayoutParams(0, dp(heightDp), Math.max(0.001f, 1f - pct)));
        return bar;
    }

    private void renderTab() {
        bodyHost.removeAllViews();
        if (dataLoading) {
            bodyHost.addView(txt("Loading live Kalos data…", 14, 0xff94a3b8, false));
            return;
        }
        switch (activeTab) {
            case 0:
                if (partySummaryMode) renderPartySummaryScreen06();
                else renderPartyScreen03();
                break;
            case 1:
                renderPokedexScreen04();
                break;
            case 2:
                renderBagScreen05();
                break;
            case 3:
                renderPcBoxScreen07();
                break;
            default:
                renderTrainerAndSaveScreen09();
                break;
        }
    }

    // =========================================================================
    // SCREEN 03: POKÉMON PARTY (2x3 Grid + Master-Detail Inspector)
    // =========================================================================
    private void renderPartyScreen03() {
        JSONArray party = liveHudObj != null ? liveHudObj.optJSONArray("party") : null;
        if (party == null || party.length() == 0) {
            LinearLayout c = cardPanel(14);
            c.addView(txt("No Active Party Loaded Yet", 15, 0xffffffff, true));
            c.addView(txt("Enter the overworld or load a save file to manage your 6 party slots here.", 12, 0xff94a3b8, false));
            bodyHost.addView(c);
            return;
        }
        if (selectedPartyIdx >= party.length()) selectedPartyIdx = 0;

        boolean wide = isWideFold();
        LinearLayout outer = new LinearLayout(activity);
        outer.setOrientation(wide ? LinearLayout.HORIZONTAL : LinearLayout.VERTICAL);

        // Left: 2x3 Party Grid
        LinearLayout gridPane = new LinearLayout(activity);
        gridPane.setOrientation(LinearLayout.VERTICAL);
        int cols = wide ? 2 : (activity.getResources().getDisplayMetrics().widthPixels >= dp(460) ? 3 : 2);
        int rows = (party.length() + cols - 1) / cols;
        for (int r = 0; r < rows; r++) {
            LinearLayout row = new LinearLayout(activity);
            row.setOrientation(LinearLayout.HORIZONTAL);
            if (r > 0) row.setPadding(0, dp(6), 0, 0);
            for (int c = 0; c < cols; c++) {
                int idx = r * cols + c;
                if (idx < party.length()) {
                    JSONObject mon = party.optJSONObject(idx);
                    final int fIdx = idx;
                    boolean sel = idx == selectedPartyIdx;
                    boolean isSwapSrc = idx == partySwapSourceIdx;
                    boolean isEgg = mon != null && mon.optBoolean("is_egg");
                    int sp = mon != null ? mon.optInt("species") : 0;
                    int hp = mon != null ? mon.optInt("hp") : 0;
                    int hpMax = mon != null ? Math.max(1, mon.optInt("hp_max", 1)) : 1;
                    boolean shiny = mon != null && mon.optBoolean("is_shiny");
                    JSONObject spObj = speciesById.get(sp);
                    int t1 = spObj != null ? spObj.optInt("t1", 0) : 0;
                    int tint = (t1 >= 0 && t1 < TYPE_COLORS.length) ? TYPE_COLORS[t1] : KALOS_BLUE;

                    LinearLayout card = new LinearLayout(activity);
                    card.setOrientation(LinearLayout.VERTICAL);
                    card.setPadding(dp(9), dp(8), dp(9), dp(8));
                    int border = isSwapSrc ? KALOS_GOLD : (sel ? KALOS_CYAN : (hp == 0 && !isEgg ? 0xffef4444 : STROKE_SUB));
                    int bg = sel ? 0xff1b3358 : BG_PANEL;
                    card.setBackground(boxBg(bg, border, (sel || isSwapSrc) ? 2 : 1, 11));
                    card.setOnClickListener(v -> {
                        if (partySwapSourceIdx >= 0 && partySwapSourceIdx != fIdx) {
                            int src = partySwapSourceIdx;
                            partySwapSourceIdx = -1;
                            selectedPartyIdx = fIdx;
                            PokeZCompanion.nativeSwapPartySlots(src, fIdx);
                            Toast.makeText(activity, "Swapping party slots…", Toast.LENGTH_SHORT).show();
                            refreshLiveHudLater(110L);
                        } else {
                            selectedPartyIdx = fIdx;
                            renderTab();
                        }
                    });

                    LinearLayout topRow = new LinearLayout(activity);
                    topRow.setGravity(Gravity.CENTER_VERTICAL);
                    topRow.addView(PokeZSprites.pokemonIconView(activity, isEgg ? 0 : sp, 44, tint));

                    LinearLayout infoCol = new LinearLayout(activity);
                    infoCol.setOrientation(LinearLayout.VERTICAL);
                    infoCol.setPadding(dp(7), 0, 0, 0);
                    String dispName = isEgg ? "Pokémon Egg" : (shiny ? "★ " : "") + speciesName(sp);
                    TextView nTv = txt(dispName, 12, 0xffffffff, true);
                    nTv.setSingleLine(true);
                    nTv.setEllipsize(TextUtils.TruncateAt.END);
                    infoCol.addView(nTv);

                    String sub = isEgg
                            ? (mon.optInt("egg_steps") + " steps left")
                            : ("Lv." + mon.optInt("level") + " · " + hp + "/" + hpMax);
                    infoCol.addView(txt(sub, 10, hp == 0 && !isEgg ? 0xfffca5a5 : 0xffcbd5e1, false));

                    int held = mon != null ? mon.optInt("held_item") : 0;
                    if (!isEgg && held > 0) {
                        infoCol.addView(txt("Item: " + itemName(held), 9, KALOS_GOLD, false));
                    }
                    topRow.addView(infoCol, new LinearLayout.LayoutParams(0, -2, 1f));
                    card.addView(topRow);

                    if (!isEgg) {
                        LinearLayout hlpWrap = new LinearLayout(activity);
                        hlpWrap.setPadding(0, dp(5), 0, 0);
                        hlpWrap.addView(makeHpBar(hp, hpMax, 5), new LinearLayout.LayoutParams(-1, -2));
                        card.addView(hlpWrap);
                    }

                    LinearLayout.LayoutParams clp = new LinearLayout.LayoutParams(0, -2, 1f);
                    if (c > 0) clp.setMarginStart(dp(6));
                    row.addView(card, clp);
                } else {
                    LinearLayout.LayoutParams elp = new LinearLayout.LayoutParams(0, 1, 1f);
                    if (c > 0) elp.setMarginStart(dp(6));
                    row.addView(new View(activity), elp);
                }
            }
            gridPane.addView(row);
        }

        // HM Freedom Quick Strip under Party Grid
        LinearLayout hmCard = cardPanel(8);
        hmCard.setPadding(dp(9), dp(7), dp(9), dp(7));
        LinearLayout.LayoutParams hcp = new LinearLayout.LayoutParams(-1, -2);
        hcp.topMargin = dp(8);
        hmCard.addView(txt("Quick HM Freedom Field Moves", 10, 0xff93c5fd, true));
        HorizontalScrollView hmScroll = new HorizontalScrollView(activity);
        hmScroll.setHorizontalScrollBarEnabled(false);
        LinearLayout hmRow = new LinearLayout(activity);
        hmRow.setPadding(0, dp(5), 0, 0);
        for (int i = 0; i < HM_NAMES.length; i++) {
            final int hmId = HM_IDS[i];
            final String hmLabel = HM_NAMES[i];
            TextView btn = pillBtn(hmLabel, KALOS_NAVY, 0xff3b82f6, () -> {
                PokeZCompanion.nativeUseFieldMove(hmId);
                dismissWithoutCallback();
                callbacks.onDismiss();
                if (hmId == 19) PokeZCompanion.nativeUiAction(41);
            });
            LinearLayout.LayoutParams blp = new LinearLayout.LayoutParams(-2, -2);
            blp.setMarginEnd(dp(5));
            hmRow.addView(btn, blp);
        }
        hmScroll.addView(hmRow);
        hmCard.addView(hmScroll);
        gridPane.addView(hmCard, hcp);

        if (wide) {
            outer.addView(gridPane, new LinearLayout.LayoutParams(0, -2, 1.35f));
        } else {
            outer.addView(gridPane, new LinearLayout.LayoutParams(-1, -2));
        }

        // Right/Bottom Master-Detail Inspector
        JSONObject selMon = party.optJSONObject(selectedPartyIdx);
        LinearLayout detailPane = cardPanel(11);
        if (selMon != null) {
            boolean isEgg = selMon.optBoolean("is_egg");
            int sp = selMon.optInt("species");
            JSONObject spObj = speciesById.get(sp);
            int t1 = spObj != null ? spObj.optInt("t1", 0) : 0;
            int tint = (t1 >= 0 && t1 < TYPE_COLORS.length) ? TYPE_COLORS[t1] : KALOS_BLUE;

            LinearLayout dh = new LinearLayout(activity);
            dh.setGravity(Gravity.CENTER_VERTICAL);
            dh.addView(PokeZSprites.pokemonIconView(activity, isEgg ? 0 : sp, 58, tint));
            LinearLayout dhc = new LinearLayout(activity);
            dhc.setOrientation(LinearLayout.VERTICAL);
            dhc.setPadding(dp(8), 0, 0, 0);
            String title = isEgg ? "Pokémon Egg" : ((selMon.optBoolean("is_shiny") ? "★ " : "") + speciesName(sp) + "  Lv." + selMon.optInt("level"));
            dhc.addView(txt(title, 15, 0xffffffff, true));
            if (!isEgg && spObj != null) {
                LinearLayout tr = new LinearLayout(activity);
                tr.setPadding(0, dp(2), 0, dp(2));
                tr.addView(typeBadge(t1));
                int t2 = spObj.optInt("t2", 255);
                if (t2 != 255 && t2 != t1) tr.addView(typeBadge(t2));
                dhc.addView(tr);
                int nat = selMon.optInt("nature", 0);
                String natName = (nat >= 0 && nat < NATURES.length) ? NATURES[nat] : "Docile";
                dhc.addView(txt(natName + " · " + abilityName(selMon.optInt("ability"))
                        + " · Held: " + itemName(selMon.optInt("held_item")), 10, 0xffcbd5e1, false));
            }
            dh.addView(dhc, new LinearLayout.LayoutParams(0, -2, 1f));
            detailPane.addView(dh);

            if (!isEgg) {
                String evoHint = buildCompactEvoHint(sp);
                if (!evoHint.isEmpty()) {
                    TextView evoTv = txt(evoHint, 10, KALOS_CYAN, true);
                    evoTv.setPadding(0, dp(5), 0, dp(2));
                    detailPane.addView(evoTv);
                }

                JSONArray moves = selMon.optJSONArray("moves");
                if (moves != null) {
                    LinearLayout mBox = new LinearLayout(activity);
                    mBox.setOrientation(LinearLayout.VERTICAL);
                    mBox.setPadding(0, dp(6), 0, dp(6));
                    for (int r = 0; r < 2; r++) {
                        LinearLayout mr = new LinearLayout(activity);
                        if (r > 0) mr.setPadding(0, dp(4), 0, 0);
                        for (int c = 0; c < 2; c++) {
                            int midx = r * 2 + c;
                            int mvId = midx < moves.length() ? moves.optInt(midx) : 0;
                            JSONObject mvMeta = mvId > 0 ? moveById.get(mvId) : null;
                            String mName = mvMeta != null ? mvMeta.optString("name", "#" + mvId) : (mvId > 0 ? "#" + mvId : "—");
                            int mType = mvMeta != null ? mvMeta.optInt("t", 0) : 0;
                            int tc = (mvMeta != null && mType >= 0 && mType < TYPE_COLORS.length) ? TYPE_COLORS[mType] : 0xff334155;
                            TextView chip = txt(mName, 10, 0xfff8fafc, true);
                            chip.setPadding(dp(7), dp(5), dp(7), dp(5));
                            chip.setSingleLine(true);
                            chip.setEllipsize(TextUtils.TruncateAt.END);
                            chip.setBackground(boxBg(BG_CARD, tc, 1, 7));
                            LinearLayout.LayoutParams mlp = new LinearLayout.LayoutParams(0, -2, 1f);
                            if (c > 0) mlp.setMarginStart(dp(4));
                            mr.addView(chip, mlp);
                        }
                        mBox.addView(mr);
                    }
                    detailPane.addView(mBox);
                }

                LinearLayout aRow1 = new LinearLayout(activity);
                TextView sumBtn = pillBtn("Summary / Stats", KALOS_BLUE, KALOS_CYAN, () -> {
                    partySummaryMode = true;
                    summarySubTab = 0;
                    renderTab();
                });
                TextView swapBtn = pillBtn(partySwapSourceIdx == selectedPartyIdx ? "Tap Target Slot…" : "Switch Order",
                        partySwapSourceIdx == selectedPartyIdx ? SEEN_AMBER : KALOS_NAVY,
                        partySwapSourceIdx == selectedPartyIdx ? KALOS_GOLD : 0xff3b82f6, () -> {
                            partySwapSourceIdx = (partySwapSourceIdx == selectedPartyIdx) ? -1 : selectedPartyIdx;
                            renderTab();
                        });
                aRow1.addView(sumBtn, new LinearLayout.LayoutParams(0, -2, 1f));
                LinearLayout.LayoutParams swlp = new LinearLayout.LayoutParams(0, -2, 1f);
                swlp.setMarginStart(dp(6));
                aRow1.addView(swapBtn, swlp);
                detailPane.addView(aRow1);

                LinearLayout aRow2 = new LinearLayout(activity);
                aRow2.setPadding(0, dp(6), 0, 0);
                TextView healBtn = pillBtn("Quick Heal", CAUGHT_GREEN, 0xff4ade80, () -> {
                    PokeZCompanion.nativeQuickHealParty(selectedPartyIdx);
                    refreshLiveHudLater(120L);
                });
                TextView itemBtn = pillBtn("Give / Take Item", 0xffb45309, KALOS_GOLD, () -> showGiveItemPicker(selectedPartyIdx, selMon.optInt("held_item")));
                aRow2.addView(healBtn, new LinearLayout.LayoutParams(0, -2, 1f));
                LinearLayout.LayoutParams ilp = new LinearLayout.LayoutParams(0, -2, 1f);
                ilp.setMarginStart(dp(6));
                aRow2.addView(itemBtn, ilp);
                detailPane.addView(aRow2);

                TextView openDexBtn = pillBtn("View in Pokédex & Habitats", 0xff1e293b, STROKE_SUB, () -> {
                    selectedDexSpeciesId = sp;
                    activeTab = 1;
                    styleNavTabs();
                    renderTab();
                });
                LinearLayout.LayoutParams dlp = new LinearLayout.LayoutParams(-1, -2);
                dlp.topMargin = dp(6);
                detailPane.addView(openDexBtn, dlp);
            }
        }
        LinearLayout.LayoutParams dplp = wide
                ? new LinearLayout.LayoutParams(0, -2, 1f)
                : new LinearLayout.LayoutParams(-1, -2);
        if (wide) dplp.setMarginStart(dp(10));
        else dplp.topMargin = dp(8);
        outer.addView(detailPane, dplp);
        bodyHost.addView(outer);
    }

    private void showGiveItemPicker(int partySlot, int curHeldItem) {
        LinearLayout box = new LinearLayout(activity);
        box.setOrientation(LinearLayout.VERTICAL);
        box.setBackgroundColor(BG_PANEL);
        box.setPadding(dp(12), dp(12), dp(12), dp(12));
        box.addView(txt("Give or Take Held Item", 15, 0xffffffff, true));

        ScrollView sc = new ScrollView(activity);
        LinearLayout list = new LinearLayout(activity);
        list.setOrientation(LinearLayout.VERTICAL);
        sc.addView(list);
        box.addView(sc, new LinearLayout.LayoutParams(-1, dp(320)));

        final AlertDialog picker = new AlertDialog.Builder(activity).setView(box).create();
        if (curHeldItem > 0) {
            TextView takeBtn = pillBtn("Take Held Item Back (" + itemName(curHeldItem) + ")", 0xff7f1d1d, 0xfff87171, () -> {
                PokeZCompanion.nativeSetPartyHeldItem(partySlot, 0);
                picker.dismiss();
                refreshLiveHudLater(120L);
            });
            LinearLayout.LayoutParams tlp = new LinearLayout.LayoutParams(-1, -2);
            tlp.bottomMargin = dp(8);
            list.addView(takeBtn, tlp);
        }

        String[] keys = {"items", "berries", "medicine"};
        for (String k : keys) {
            JSONArray arr = liveBagObj != null ? liveBagObj.optJSONArray(k) : null;
            if (arr == null) continue;
            for (int i = 0; i < arr.length(); i++) {
                JSONObject it = arr.optJSONObject(i);
                if (it == null) continue;
                int id = it.optInt("id");
                int qty = it.optInt("qty");
                if (id <= 0 || qty <= 0) continue;
                LinearLayout row = new LinearLayout(activity);
                row.setGravity(Gravity.CENTER_VERTICAL);
                row.setPadding(dp(8), dp(6), dp(8), dp(6));
                row.setBackground(boxBg(BG_CARD, STROKE_SUB, 1, 8));
                row.addView(PokeZSprites.itemIconView(activity, id, 28));
                row.addView(txt(" " + itemName(id) + " ×" + qty, 12, 0xffffffff, false),
                        new LinearLayout.LayoutParams(0, -2, 1f));
                row.setOnClickListener(v -> {
                    PokeZCompanion.nativeSetPartyHeldItem(partySlot, id);
                    picker.dismiss();
                    refreshLiveHudLater(120L);
                });
                LinearLayout.LayoutParams rlp = new LinearLayout.LayoutParams(-1, -2);
                rlp.bottomMargin = dp(4);
                list.addView(row, rlp);
            }
        }
        if (list.getChildCount() == 0) {
            list.addView(txt("Bag pouches still loading — open Bag tab once first.", 12, 0xff94a3b8, false));
        }
        picker.show();
    }

    // =========================================================================
    // SCREEN 06: POKÉMON SUMMARY (Sprite Pedestal + 6-Stat Radar Hexagon + Moves)
    // =========================================================================
    private void renderPartySummaryScreen06() {
        JSONArray party = liveHudObj != null ? liveHudObj.optJSONArray("party") : null;
        if (party == null || selectedPartyIdx >= party.length()) {
            partySummaryMode = false;
            renderPartyScreen03();
            return;
        }
        JSONObject mon = party.optJSONObject(selectedPartyIdx);
        if (mon == null) {
            partySummaryMode = false;
            renderPartyScreen03();
            return;
        }

        // Top Sub-header with prev/next mon + Back to Party
        LinearLayout sHdr = new LinearLayout(activity);
        sHdr.setGravity(Gravity.CENTER_VERTICAL);
        sHdr.setPadding(0, 0, 0, dp(8));
        sHdr.addView(pillBtn("◀ Party", 0xff334155, 0xff64748b, () -> {
            partySummaryMode = false;
            renderTab();
        }));
        sHdr.addView(new View(activity), new LinearLayout.LayoutParams(dp(8), 1, 1f));
        TextView prevMon = pillBtn("◀ Prev", KALOS_NAVY, STROKE_SUB, () -> {
            selectedPartyIdx = (selectedPartyIdx + party.length() - 1) % party.length();
            renderTab();
        });
        TextView nextMon = pillBtn("Next ▶", KALOS_NAVY, STROKE_SUB, () -> {
            selectedPartyIdx = (selectedPartyIdx + 1) % party.length();
            renderTab();
        });
        LinearLayout.LayoutParams nlp = new LinearLayout.LayoutParams(-2, -2);
        nlp.setMarginStart(dp(6));
        sHdr.addView(prevMon);
        sHdr.addView(nextMon, nlp);
        bodyHost.addView(sHdr);

        int sp = mon.optInt("species");
        JSONObject spObj = speciesById.get(sp);
        int t1 = spObj != null ? spObj.optInt("t1", 0) : 0;
        int tint = (t1 >= 0 && t1 < TYPE_COLORS.length) ? TYPE_COLORS[t1] : KALOS_CYAN;

        boolean wide = isWideFold();
        LinearLayout split = new LinearLayout(activity);
        split.setOrientation(wide ? LinearLayout.HORIZONTAL : LinearLayout.VERTICAL);

        // Left: Large Sprite Pedestal + Metadata + Evolution Chain
        LinearLayout left = cardPanel(12);
        LinearLayout heroBox = new LinearLayout(activity);
        heroBox.setOrientation(LinearLayout.VERTICAL);
        heroBox.setGravity(Gravity.CENTER_HORIZONTAL);
        heroBox.setPadding(dp(12), dp(14), dp(12), dp(10));
        heroBox.setBackground(boxBg(0xff0b152a, tint, 2, 14));
        heroBox.addView(txt(((mon.optBoolean("is_shiny") ? "★ " : "") + speciesName(sp) + "  Lv." + mon.optInt("level")),
                16, 0xffffffff, true));
        heroBox.addView(PokeZSprites.pokemonIconView(activity, sp, 108, tint));
        LinearLayout tRow = new LinearLayout(activity);
        tRow.setGravity(Gravity.CENTER);
        tRow.setPadding(0, dp(4), 0, dp(2));
        tRow.addView(typeBadge(t1));
        int t2 = spObj != null ? spObj.optInt("t2", 255) : 255;
        if (t2 != 255 && t2 != t1) tRow.addView(typeBadge(t2));
        heroBox.addView(tRow);
        left.addView(heroBox);

        int nat = mon.optInt("nature", 0);
        String natName = (nat >= 0 && nat < NATURES.length) ? NATURES[nat] : "Docile";
        left.addView(txt("Nature: " + natName + " · Ability: " + abilityName(mon.optInt("ability")), 11, 0xffe2e8f0, true));
        left.addView(txt("Held Item: " + itemName(mon.optInt("held_item"))
                + " · EXP: " + String.format(Locale.US, "%,d", mon.optInt("exp")), 11, KALOS_GOLD, false));
        String evoHint = buildCompactEvoHint(sp);
        if (!evoHint.isEmpty()) {
            TextView ev = txt("Evolution: " + evoHint, 11, KALOS_CYAN, true);
            ev.setPadding(0, dp(6), 0, 0);
            left.addView(ev);
        }

        // Right: 6-Stat Radar Hexagon + Current Moveset
        LinearLayout right = cardPanel(12);
        int[] liveStats = computeStats6(mon, spObj);
        int maxS = 40;
        for (int v : liveStats) if (v > maxS) maxS = v;

        right.addView(txt("Live Stats Hexagon (HP / Atk / Def / Spe / SpD / SpA)", 11, KALOS_CYAN, true));
        PokeZSprites.StatRadarView radar = new PokeZSprites.StatRadarView(activity);
        radar.setStats(liveStats, Math.max(80, maxS + 15), tint);
        right.addView(radar, new LinearLayout.LayoutParams(-1, dp(190)));

        JSONArray ivs = mon.optJSONArray("ivs");
        JSONArray evs = mon.optJSONArray("evs");
        if (ivs != null && evs != null) {
            right.addView(txt(String.format(Locale.ROOT,
                    "IVs: %d/%d/%d/%d/%d/%d   EVs: %d/%d/%d/%d/%d/%d",
                    ivs.optInt(0), ivs.optInt(1), ivs.optInt(2), ivs.optInt(4), ivs.optInt(5), ivs.optInt(3),
                    evs.optInt(0), evs.optInt(1), evs.optInt(2), evs.optInt(4), evs.optInt(5), evs.optInt(3)),
                    10, 0xff94a3b8, false));
        }

        JSONArray moves = mon.optJSONArray("moves");
        if (moves != null) {
            TextView mh = txt("Current Moveset", 12, 0xffffffff, true);
            mh.setPadding(0, dp(8), 0, dp(4));
            right.addView(mh);
            for (int i = 0; i < 4; i++) {
                int mvId = i < moves.length() ? moves.optInt(i) : 0;
                if (mvId <= 0) continue;
                JSONObject mv = moveById.get(mvId);
                String mvName = mv != null ? mv.optString("name", "#" + mvId) : ("#" + mvId);
                int mt = mv != null ? mv.optInt("t", 0) : 0;
                int cat = mv != null ? mv.optInt("cat", 1) : 1;
                String catStr = cat == 1 ? "PHY" : (cat == 2 ? "SPC" : "STA");
                LinearLayout mr = new LinearLayout(activity);
                mr.setGravity(Gravity.CENTER_VERTICAL);
                mr.setPadding(dp(8), dp(5), dp(8), dp(5));
                mr.setBackground(boxBg(BG_CARD, STROKE_SUB, 1, 7));
                mr.addView(typeBadge(mt));
                mr.addView(txt(mvName, 11, 0xffffffff, true), new LinearLayout.LayoutParams(0, -2, 1f));
                if (mv != null) {
                    mr.addView(txt(String.format(Locale.ROOT, "%s %d/%d PP %d",
                            catStr, mv.optInt("pwr"), mv.optInt("acc"), mv.optInt("pp")),
                            10, 0xffcbd5e1, false));
                }
                LinearLayout.LayoutParams mlp = new LinearLayout.LayoutParams(-1, -2);
                mlp.bottomMargin = dp(4);
                right.addView(mr, mlp);
            }
        }

        if (wide) {
            split.addView(left, new LinearLayout.LayoutParams(0, -2, 1f));
            LinearLayout.LayoutParams rlp = new LinearLayout.LayoutParams(0, -2, 1.15f);
            rlp.setMarginStart(dp(10));
            split.addView(right, rlp);
        } else {
            split.addView(left, new LinearLayout.LayoutParams(-1, -2));
            LinearLayout.LayoutParams rlp = new LinearLayout.LayoutParams(-1, -2);
            rlp.topMargin = dp(8);
            split.addView(right, rlp);
        }
        bodyHost.addView(split);
    }

    // =========================================================================
    // SCREEN 04: KALOS POKÉDEX (Sprite + Evolutions + Where to Catch / Spawns)
    // =========================================================================
    private void renderPokedexScreen04() {
        if (dexRoot == null || allSpecies.isEmpty()) {
            LinearLayout c = cardPanel(14);
            c.addView(txt("ROM Pokédex Not Extracted Yet", 15, 0xffffffff, true));
            c.addView(txt("Boot Pokémon X/Y once to extract species, evolutions & spawn habitats.", 12, 0xff94a3b8, false));
            bodyHost.addView(c);
            return;
        }
        if (speciesById.get(selectedDexSpeciesId) == null) {
            selectedDexSpeciesId = allSpecies.get(0).optInt("id", 1);
        }

        // Top Filter & Search Bar
        LinearLayout topBar = new LinearLayout(activity);
        topBar.setGravity(Gravity.CENTER_VERTICAL);
        topBar.setPadding(0, 0, 0, dp(8));

        String[] fLabels = {"All", "Caught", "Seen", "Missing"};
        for (int i = 0; i < fLabels.length; i++) {
            final int fi = i;
            TextView fb = pillBtn(fLabels[i], dexFilterMode == i ? KALOS_BLUE : BG_PANEL,
                    dexFilterMode == i ? KALOS_CYAN : STROKE_SUB, () -> {
                        dexFilterMode = fi;
                        renderTab();
                    });
            fb.setPadding(dp(8), dp(6), dp(8), dp(6));
            LinearLayout.LayoutParams flp = new LinearLayout.LayoutParams(-2, -2);
            flp.setMarginEnd(dp(4));
            topBar.addView(fb, flp);
        }

        EditText search = new EditText(activity);
        search.setHint("Search # or name…");
        search.setText(dexQuery);
        search.setTextColor(0xffffffff);
        search.setHintTextColor(0xff64748b);
        search.setSingleLine(true);
        search.setFocusable(true);
        search.setFocusableInTouchMode(true);
        search.setBackground(boxBg(BG_PANEL, STROKE_SUB, 1, 8));
        search.setPadding(dp(8), dp(5), dp(8), dp(5));
        topBar.addView(search, new LinearLayout.LayoutParams(0, -2, 1f));

        Spinner typeSpin = new Spinner(activity);
        List<String> tOpts = new ArrayList<>();
        tOpts.add("All Types");
        for (String t : TYPE_NAMES) tOpts.add(t);
        ArrayAdapter<String> tAd = new ArrayAdapter<>(activity, android.R.layout.simple_spinner_dropdown_item, tOpts);
        typeSpin.setAdapter(tAd);
        typeSpin.setSelection(dexTypeFilter + 1, false);
        topBar.addView(typeSpin, new LinearLayout.LayoutParams(-2, -2));
        bodyHost.addView(topBar);

        boolean wide = isWideFold();
        LinearLayout columns = new LinearLayout(activity);
        columns.setOrientation(wide ? LinearLayout.HORIZONTAL : LinearLayout.VERTICAL);

        // Left: Species List
        LinearLayout listWrap = cardPanel(8);
        ScrollView listScroll = new ScrollView(activity);
        LinearLayout listCol = new LinearLayout(activity);
        listCol.setOrientation(LinearLayout.VERTICAL);
        listScroll.addView(listCol);
        listWrap.addView(listScroll, new LinearLayout.LayoutParams(-1, wide ? dp(440) : dp(190)));

        // Right/Center: Selected Species Detail Pane
        LinearLayout detailHost = new LinearLayout(activity);
        detailHost.setOrientation(LinearLayout.VERTICAL);

        Runnable populateList = () -> {
            listCol.removeAllViews();
            String q = dexQuery.trim().toLowerCase(Locale.ROOT);
            int count = 0;
            for (JSONObject s : allSpecies) {
                int sid = s.optInt("id");
                String nm = s.optString("name", "#" + sid);
                int t1 = s.optInt("t1", 0);
                int t2 = s.optInt("t2", 255);
                if (dexTypeFilter >= 0 && t1 != dexTypeFilter && t2 != dexTypeFilter) continue;
                boolean caught = caughtSet.contains(sid);
                boolean seen = seenSet.contains(sid);
                if (dexFilterMode == 1 && !caught) continue;
                if (dexFilterMode == 2 && !seen) continue;
                if (dexFilterMode == 3 && caught) continue;
                if (!q.isEmpty() && !nm.toLowerCase(Locale.ROOT).contains(q) && !String.valueOf(sid).equals(q)) continue;

                boolean sel = sid == selectedDexSpeciesId;
                LinearLayout row = new LinearLayout(activity);
                row.setGravity(Gravity.CENTER_VERTICAL);
                row.setPadding(dp(7), dp(5), dp(7), dp(5));
                row.setBackground(boxBg(sel ? KALOS_NAVY : BG_CARD, sel ? KALOS_CYAN : 0xff1e293b, 1, 7));
                int tc = (t1 >= 0 && t1 < TYPE_COLORS.length) ? TYPE_COLORS[t1] : KALOS_BLUE;
                row.addView(PokeZSprites.pokemonIconView(activity, sid, 28, tc));
                TextView rTv = txt(String.format(Locale.ROOT, " #%03d %s", sid, nm), 11, 0xffffffff, sel);
                rTv.setSingleLine(true);
                rTv.setEllipsize(TextUtils.TruncateAt.END);
                row.addView(rTv, new LinearLayout.LayoutParams(0, -2, 1f));
                if (caught) row.addView(badge("C", CAUGHT_GREEN));
                else if (seen) row.addView(badge("S", SEEN_AMBER));
                row.setOnClickListener(v -> {
                    selectedDexSpeciesId = sid;
                    populatePokedexDetail(detailHost, sid);
                });
                LinearLayout.LayoutParams rlp = new LinearLayout.LayoutParams(-1, -2);
                rlp.bottomMargin = dp(4);
                listCol.addView(row, rlp);
                if (++count >= 120) break;
            }
            if (count == 0) {
                listCol.addView(txt("No species match filters.", 12, 0xff94a3b8, false));
            }
        };

        search.addTextChangedListener(new TextWatcher() {
            @Override public void beforeTextChanged(CharSequence s, int start, int count, int after) {}
            @Override public void onTextChanged(CharSequence s, int start, int before, int count) {
                dexQuery = s.toString();
                populateList.run();
            }
            @Override public void afterTextChanged(Editable s) {}
        });
        typeSpin.setOnItemSelectedListener(new AdapterView.OnItemSelectedListener() {
            @Override public void onItemSelected(AdapterView<?> parent, View view, int pos, long id) {
                int next = pos - 1;
                if (next != dexTypeFilter) {
                    dexTypeFilter = next;
                    populateList.run();
                }
            }
            @Override public void onNothingSelected(AdapterView<?> parent) {}
        });

        populateList.run();
        populatePokedexDetail(detailHost, selectedDexSpeciesId);

        if (wide) {
            columns.addView(listWrap, new LinearLayout.LayoutParams(dp(230), -2));
            LinearLayout.LayoutParams dhp = new LinearLayout.LayoutParams(0, -2, 1f);
            dhp.setMarginStart(dp(10));
            columns.addView(detailHost, dhp);
        } else {
            columns.addView(listWrap, new LinearLayout.LayoutParams(-1, -2));
            LinearLayout.LayoutParams dhp = new LinearLayout.LayoutParams(-1, -2);
            dhp.topMargin = dp(8);
            columns.addView(detailHost, dhp);
        }
        bodyHost.addView(columns);
    }

    private void populatePokedexDetail(LinearLayout host, int sid) {
        host.removeAllViews();
        JSONObject sp = speciesById.get(sid);
        if (sp == null) return;

        String name = sp.optString("name", "#" + sid);
        int t1 = sp.optInt("t1", 0);
        int t2 = sp.optInt("t2", 255);
        int tint = (t1 >= 0 && t1 < TYPE_COLORS.length) ? TYPE_COLORS[t1] : KALOS_CYAN;

        // Top half: Large centered Sprite Hero + Evolution Chain
        LinearLayout heroCard = cardPanel(12);
        heroCard.setGravity(Gravity.CENTER_HORIZONTAL);
        LinearLayout heroSplit = new LinearLayout(activity);
        heroSplit.setOrientation(isWideFold() ? LinearLayout.HORIZONTAL : LinearLayout.VERTICAL);
        heroSplit.setGravity(Gravity.CENTER_VERTICAL);

        LinearLayout spritePedestal = new LinearLayout(activity);
        spritePedestal.setOrientation(LinearLayout.VERTICAL);
        spritePedestal.setGravity(Gravity.CENTER);
        spritePedestal.setPadding(dp(16), dp(14), dp(16), dp(14));
        spritePedestal.setBackground(boxBg(0xff0b152a, tint, 2, 14));
        spritePedestal.addView(PokeZSprites.pokemonIconView(activity, sid, 110, tint));
        spritePedestal.addView(txt(String.format(Locale.ROOT, "#%03d %s", sid, name), 16, 0xffffffff, true));
        LinearLayout tr = new LinearLayout(activity);
        tr.setGravity(Gravity.CENTER);
        tr.setPadding(0, dp(4), 0, 0);
        tr.addView(typeBadge(t1));
        if (t2 != 255 && t2 != t1) tr.addView(typeBadge(t2));
        if (caughtSet.contains(sid)) tr.addView(badge("CAUGHT", CAUGHT_GREEN));
        else if (seenSet.contains(sid)) tr.addView(badge("SEEN", SEEN_AMBER));
        else tr.addView(badge("UNSEEN", 0xff475569));
        spritePedestal.addView(tr);

        LinearLayout metaCol = new LinearLayout(activity);
        metaCol.setOrientation(LinearLayout.VERTICAL);
        metaCol.setPadding(dp(10), dp(6), 0, dp(4));

        JSONArray abl = sp.optJSONArray("abl");
        StringBuilder abText = new StringBuilder("Abilities: ");
        if (abl != null) {
            for (int i = 0; i < abl.length(); i++) {
                if (i > 0) abText.append(" / ");
                abText.append(abilityName(abl.optInt(i)));
                if (i == 2) abText.append(" (HA)");
            }
        }
        metaCol.addView(txt(abText.toString(), 11, 0xffe2e8f0, false));
        int hatch = sp.optInt("hatch", 20);
        int cr = sp.optInt("catch_rate", 45);
        metaCol.addView(txt(String.format(Locale.ROOT, "Catch Rate: %d · Hatch: %d cycles (%d steps)", cr, hatch, hatch * 256),
                11, 0xff94a3b8, false));

        // Base stats bars
        JSONArray stats = sp.optJSONArray("stats");
        if (stats != null && stats.length() == 6) {
            String[] sNames = {"HP", "ATK", "DEF", "SPE", "SPA", "SPD"};
            int[] order = {0, 1, 2, 4, 5, 3};
            int bst = 0;
            for (int i = 0; i < 6; i++) bst += stats.optInt(i);
            TextView bstTv = txt("Base Stats (BST " + bst + ")", 12, KALOS_CYAN, true);
            bstTv.setPadding(0, dp(6), 0, dp(2));
            metaCol.addView(bstTv);
            for (int idx : order) {
                int val = stats.optInt(idx);
                LinearLayout sr = new LinearLayout(activity);
                sr.setGravity(Gravity.CENTER_VERTICAL);
                TextView sl = txt(String.format(Locale.ROOT, "%-3s %3d", sNames[idx], val), 10, 0xffe2e8f0, false);
                sl.setTypeface(Typeface.MONOSPACE);
                sr.addView(sl, new LinearLayout.LayoutParams(dp(58), -2));
                ProgressBar bar = new ProgressBar(activity, null, android.R.attr.progressBarStyleHorizontal);
                bar.setMax(180);
                bar.setProgress(Math.min(180, val));
                sr.addView(bar, new LinearLayout.LayoutParams(0, dp(8), 1f));
                metaCol.addView(sr);
            }
        }

        heroSplit.addView(spritePedestal, new LinearLayout.LayoutParams(isWideFold() ? dp(200) : -1, -2));
        heroSplit.addView(metaCol, new LinearLayout.LayoutParams(isWideFold() ? 0 : -1, -2, isWideFold() ? 1f : 0f));
        heroCard.addView(heroSplit);
        host.addView(heroCard);

        // Evolution Requirements Card (pre-evos & forward evos, tappable)
        List<PreEvoEdge> preEvos = preEvosById.get(sid);
        JSONArray evos = sp.optJSONArray("evos");
        LinearLayout evoCard = cardPanel(10);
        LinearLayout.LayoutParams ecp = new LinearLayout.LayoutParams(-1, -2);
        ecp.topMargin = dp(8);
        evoCard.addView(txt("Evolution Chain & Requirements", 12, KALOS_CYAN, true));
        boolean anyEvo = false;
        if (preEvos != null) {
            for (PreEvoEdge pe : preEvos) {
                anyEvo = true;
                LinearLayout er = new LinearLayout(activity);
                er.setGravity(Gravity.CENTER_VERTICAL);
                er.setPadding(0, dp(4), 0, dp(4));
                er.addView(PokeZSprites.pokemonIconView(activity, pe.fromSpecies, 26, KALOS_BLUE));
                er.addView(txt(" From " + speciesName(pe.fromSpecies) + " (" + describeEvolution(pe.method, pe.arg) + ")",
                        11, 0xffe2e8f0, false));
                er.setOnClickListener(v -> {
                    selectedDexSpeciesId = pe.fromSpecies;
                    populatePokedexDetail(host, pe.fromSpecies);
                });
                evoCard.addView(er);
            }
        }
        if (evos != null) {
            for (int i = 0; i < evos.length(); i++) {
                JSONObject e = evos.optJSONObject(i);
                if (e == null) continue;
                anyEvo = true;
                final int tid = e.optInt("sp");
                LinearLayout er = new LinearLayout(activity);
                er.setGravity(Gravity.CENTER_VERTICAL);
                er.setPadding(0, dp(4), 0, dp(4));
                er.addView(PokeZSprites.pokemonIconView(activity, tid, 26, KALOS_GOLD));
                er.addView(txt(" → Evolves to " + speciesName(tid) + " (" + describeEvolution(e.optInt("m"), e.optInt("a")) + ")",
                        11, KALOS_GOLD, true));
                er.setOnClickListener(v -> {
                    selectedDexSpeciesId = tid;
                    populatePokedexDetail(host, tid);
                });
                evoCard.addView(er);
            }
        }
        if (!anyEvo) {
            evoCard.addView(txt("Does not evolve.", 11, 0xff94a3b8, false));
        }
        host.addView(evoCard, ecp);

        // Where to Catch & How It Spawns (Habitat Locations + Methods + Levels)
        JSONArray zIds = sp.optJSONArray("zones");
        LinearLayout habCard = cardPanel(10);
        LinearLayout.LayoutParams hcp = new LinearLayout.LayoutParams(-1, -2);
        hcp.topMargin = dp(8);
        habCard.addView(txt("Where to Catch & How It Spawns (" + (zIds != null ? zIds.length() : 0) + " Kalos Zones)", 12, KALOS_CYAN, true));
        if (zIds != null && zIds.length() > 0) {
            for (int i = 0; i < zIds.length(); i++) {
                JSONObject z = zoneById.get(zIds.optInt(i));
                if (z == null) continue;
                String loc = z.optString("loc", "Zone #" + z.optInt("id"));
                JSONArray slots = z.optJSONArray("slots");
                StringBuilder methods = new StringBuilder();
                if (slots != null) {
                    for (int j = 0; j < slots.length(); j++) {
                        JSONObject sl = slots.optJSONObject(j);
                        if (sl != null && sl.optInt("sp") == sid) {
                            if (methods.length() > 0) methods.append(" · ");
                            methods.append(sl.optString("method"))
                                   .append(" Lv.").append(sl.optInt("min"));
                            if (sl.optInt("max") != sl.optInt("min")) methods.append("-").append(sl.optInt("max"));
                        }
                    }
                }
                TextView zRow = txt("• " + loc + ": " + methods, 11, 0xffe2e8f0, false);
                zRow.setPadding(0, dp(3), 0, dp(3));
                habCard.addView(zRow);
            }
        } else {
            habCard.addView(txt("Not found in wild grass/water tables (Starter, Gift, Fossil, Event, or Evolution only).",
                    11, 0xff94a3b8, false));
        }
        host.addView(habCard, hcp);

        // Type Defenses Card
        try {
            JSONObject mu = new JSONObject(PokeZCompanion.nativeTypeMatchupJson(t1, t2 == 255 ? -1 : t2, 0, false));
            LinearLayout muCard = cardPanel(10);
            LinearLayout.LayoutParams mcp = new LinearLayout.LayoutParams(-1, -2);
            mcp.topMargin = dp(8);
            muCard.addView(txt("Defensive Type Matchups", 12, KALOS_CYAN, true));
            addMatchupLine(muCard, "4× Weak", mu.optJSONArray("quad_weak"), 0xffef4444);
            addMatchupLine(muCard, "2× Weak", mu.optJSONArray("weak"), 0xfff97316);
            addMatchupLine(muCard, "½× Resist", mu.optJSONArray("resist"), CAUGHT_GREEN);
            addMatchupLine(muCard, "¼× Resist", mu.optJSONArray("quad_resist"), 0xff10b981);
            addMatchupLine(muCard, "0× Immune", mu.optJSONArray("immune"), 0xff94a3b8);
            host.addView(muCard, mcp);
        } catch (Exception ignored) {
        }
    }

    private void addMatchupLine(LinearLayout parent, String label, JSONArray arr, int color) {
        if (arr == null || arr.length() == 0) return;
        LinearLayout r = new LinearLayout(activity);
        r.setGravity(Gravity.CENTER_VERTICAL);
        r.setPadding(0, dp(3), 0, dp(2));
        TextView lt = txt(label + " ", 10, color, true);
        r.addView(lt, new LinearLayout.LayoutParams(dp(68), -2));
        LinearLayout wrap = new LinearLayout(activity);
        for (int i = 0; i < arr.length(); i++) {
            JSONObject e = arr.optJSONObject(i);
            if (e != null && wrap.getChildCount() < 6) wrap.addView(typeBadge(e.optInt("type_id")));
        }
        r.addView(wrap);
        parent.addView(r);
    }

    // =========================================================================
    // SCREEN 05: BAG & INVENTORY (5 Live Pouches + Item Icons + Use / Give / Sort)
    // =========================================================================
    private void renderBagScreen05() {
        String[] pNames = {"Items", "Medicine", "Poké Balls", "TMs & HMs", "Berries", "Key Items"};
        HorizontalScrollView pScroll = new HorizontalScrollView(activity);
        pScroll.setHorizontalScrollBarEnabled(false);
        LinearLayout pRow = new LinearLayout(activity);
        for (int i = 0; i < pNames.length; i++) {
            final int pi = i;
            TextView tb = pillBtn(pNames[i], bagPocket == i ? KALOS_BLUE : BG_PANEL,
                    bagPocket == i ? KALOS_CYAN : STROKE_SUB, () -> {
                        bagPocket = pi;
                        bagSelectedItemId = -1;
                        renderTab();
                    });
            LinearLayout.LayoutParams lp = new LinearLayout.LayoutParams(-2, -2);
            lp.setMarginEnd(dp(5));
            pRow.addView(tb, lp);
        }
        pScroll.addView(pRow);
        LinearLayout.LayoutParams psp = new LinearLayout.LayoutParams(-1, -2);
        psp.bottomMargin = dp(8);
        bodyHost.addView(pScroll, psp);

        if (liveBagObj == null || !liveBagObj.optBoolean("valid")) {
            LinearLayout c = cardPanel(14);
            c.addView(txt("Live Bag Not Ready", 15, 0xffffffff, true));
            c.addView(txt("Waiting for Bag RAM snapshot… tap Refresh below or open after entering the overworld.", 12, 0xff94a3b8, false));
            TextView refBtn = pillBtn("Refresh Live Bag", KALOS_BLUE, KALOS_CYAN, () -> {
                PokeZCompanion.nativeRequestLiveBag();
                pollBagAsync(0);
            });
            c.addView(refBtn);
            bodyHost.addView(c);
            return;
        }

        // Gather current pocket items
        List<JSONObject> shownItems = new ArrayList<>();
        String jsonKey = bagPocket == 0 ? "items"
                : bagPocket == 1 ? "medicine"
                : bagPocket == 2 ? "items"
                : bagPocket == 3 ? "tmhm"
                : bagPocket == 4 ? "berries" : "key_items";
        int nativePouchCode = bagPocket == 2 ? 0 : (bagPocket >= 3 ? bagPocket - 1 : bagPocket);
        JSONArray rawArr = liveBagObj.optJSONArray(jsonKey);
        if (rawArr != null) {
            for (int i = 0; i < rawArr.length(); i++) {
                JSONObject it = rawArr.optJSONObject(i);
                if (it == null) continue;
                int id = it.optInt("id");
                boolean isBall = (id >= 1 && id <= 16) || id == 492 || id == 576;
                if (bagPocket == 2 && !isBall) continue;
                if (bagPocket == 0 && isBall) continue;
                shownItems.add(it);
            }
        }
        if (bagSelectedItemId <= 0 && !shownItems.isEmpty()) {
            bagSelectedItemId = shownItems.get(0).optInt("id");
        }

        boolean wide = isWideFold();
        LinearLayout outer = new LinearLayout(activity);
        outer.setOrientation(wide ? LinearLayout.HORIZONTAL : LinearLayout.VERTICAL);

        LinearLayout gridCard = cardPanel(8);
        ScrollView gScroll = new ScrollView(activity);
        LinearLayout gridCol = new LinearLayout(activity);
        gridCol.setOrientation(LinearLayout.VERTICAL);
        int cols = wide ? 3 : 2;
        if (shownItems.isEmpty()) {
            gridCol.addView(txt("This pocket is empty.", 12, 0xff94a3b8, false));
        } else {
            for (int r = 0; r < (shownItems.size() + cols - 1) / cols; r++) {
                LinearLayout row = new LinearLayout(activity);
                if (r > 0) row.setPadding(0, dp(5), 0, 0);
                for (int c = 0; c < cols; c++) {
                    int idx = r * cols + c;
                    if (idx < shownItems.size()) {
                        JSONObject it = shownItems.get(idx);
                        final int iid = it.optInt("id");
                        final int iqty = it.optInt("qty");
                        boolean sel = iid == bagSelectedItemId;
                        LinearLayout cell = new LinearLayout(activity);
                        cell.setGravity(Gravity.CENTER_VERTICAL);
                        cell.setPadding(dp(7), dp(6), dp(7), dp(6));
                        cell.setBackground(boxBg(sel ? KALOS_NAVY : BG_CARD, sel ? KALOS_CYAN : STROKE_SUB, sel ? 2 : 1, 8));
                        cell.addView(PokeZSprites.itemIconView(activity, iid, 28));
                        LinearLayout tcol = new LinearLayout(activity);
                        tcol.setOrientation(LinearLayout.VERTICAL);
                        tcol.setPadding(dp(5), 0, 0, 0);
                        TextView nm = txt(itemName(iid), 11, 0xffffffff, true);
                        nm.setSingleLine(true);
                        nm.setEllipsize(TextUtils.TruncateAt.END);
                        tcol.addView(nm);
                        tcol.addView(txt("×" + iqty, 10, KALOS_GOLD, false));
                        cell.addView(tcol, new LinearLayout.LayoutParams(0, -2, 1f));
                        cell.setOnClickListener(v -> {
                            bagSelectedItemId = iid;
                            renderTab();
                        });
                        LinearLayout.LayoutParams clp = new LinearLayout.LayoutParams(0, -2, 1f);
                        if (c > 0) clp.setMarginStart(dp(5));
                        row.addView(cell, clp);
                    } else {
                        LinearLayout.LayoutParams elp = new LinearLayout.LayoutParams(0, 1, 1f);
                        if (c > 0) elp.setMarginStart(dp(5));
                        row.addView(new View(activity), elp);
                    }
                }
                gridCol.addView(row);
            }
        }
        gScroll.addView(gridCol);
        gridCard.addView(gScroll, new LinearLayout.LayoutParams(-1, wide ? dp(400) : dp(210)));

        LinearLayout inspector = cardPanel(11);
        if (bagSelectedItemId > 0) {
            int qty = 0;
            for (JSONObject it : shownItems) if (it.optInt("id") == bagSelectedItemId) { qty = it.optInt("qty"); break; }
            LinearLayout ih = new LinearLayout(activity);
            ih.setGravity(Gravity.CENTER_VERTICAL);
            ih.addView(PokeZSprites.itemIconView(activity, bagSelectedItemId, 46));
            LinearLayout ihc = new LinearLayout(activity);
            ihc.setOrientation(LinearLayout.VERTICAL);
            ihc.setPadding(dp(8), 0, 0, 0);
            ihc.addView(txt(itemName(bagSelectedItemId), 15, 0xffffffff, true));
            ihc.addView(txt(pNames[bagPocket] + " · Owned ×" + qty, 11, KALOS_GOLD, false));
            ih.addView(ihc, new LinearLayout.LayoutParams(0, -2, 1f));
            inspector.addView(ih);

            // Party Target selector when usable item
            JSONArray party = liveHudObj != null ? liveHudObj.optJSONArray("party") : null;
            if (party != null && party.length() > 0 && (bagPocket == 1 || bagPocket == 4 || bagPocket == 0)) {
                if (bagTargetPartyIdx >= party.length()) bagTargetPartyIdx = 0;
                TextView tl = txt("Target Party Pokémon:", 10, 0xff93c5fd, true);
                tl.setPadding(0, dp(8), 0, dp(4));
                inspector.addView(tl);
                LinearLayout ptRow = new LinearLayout(activity);
                for (int i = 0; i < party.length(); i++) {
                    final int pi = i;
                    JSONObject pm = party.optJSONObject(i);
                    int partySp = pm != null ? pm.optInt("species") : 0;
                    boolean psel = i == bagTargetPartyIdx;
                    LinearLayout pchip = new LinearLayout(activity);
                    pchip.setOrientation(LinearLayout.VERTICAL);
                    pchip.setGravity(Gravity.CENTER);
                    pchip.setPadding(dp(4), dp(4), dp(4), dp(4));
                    pchip.setBackground(boxBg(psel ? KALOS_NAVY : BG_CARD, psel ? KALOS_CYAN : STROKE_SUB, psel ? 2 : 1, 7));
                    pchip.addView(PokeZSprites.pokemonIconView(activity, partySp, 26, KALOS_BLUE));
                    boolean pIsEgg = pm != null && pm.optBoolean("is_egg");
                    TextView pNameLbl = txt(pIsEgg ? "Egg" : speciesName(partySp), 8, 0xffffffff, true);
                    pNameLbl.setSingleLine(true);
                    pchip.addView(pNameLbl);
                    if (pm != null && !pIsEgg) {
                        pchip.addView(txt(pm.optInt("hp") + "/" + pm.optInt("hp_max"), 8, 0xffe2e8f0, false));
                    }
                    pchip.setOnClickListener(v -> {
                        bagTargetPartyIdx = pi;
                        renderTab();
                    });
                    LinearLayout.LayoutParams plp = new LinearLayout.LayoutParams(0, -2, 1f);
                    if (i > 0) plp.setMarginStart(dp(3));
                    ptRow.addView(pchip, plp);
                }
                inspector.addView(ptRow);
            }

            LinearLayout btnRow = new LinearLayout(activity);
            btnRow.setPadding(0, dp(10), 0, 0);
            if (bagPocket == 0 || bagPocket == 1 || bagPocket == 4) {
                TextView useBtn = pillBtn("USE", CAUGHT_GREEN, 0xff4ade80, () -> {
                    PokeZCompanion.nativeUseBagItem(nativePouchCode, bagSelectedItemId, bagTargetPartyIdx);
                    refreshLiveHudLater(120L);
                });
                btnRow.addView(useBtn, new LinearLayout.LayoutParams(0, -2, 1f));

                TextView giveBtn = pillBtn("GIVE HELD", 0xffb45309, KALOS_GOLD, () -> {
                    PokeZCompanion.nativeSetPartyHeldItem(bagTargetPartyIdx, bagSelectedItemId);
                    refreshLiveHudLater(120L);
                });
                LinearLayout.LayoutParams glp = new LinearLayout.LayoutParams(0, -2, 1f);
                glp.setMarginStart(dp(5));
                btnRow.addView(giveBtn, glp);
            } else {
                TextView b3ds = pillBtn("Open 3DS Bag", KALOS_BLUE, KALOS_CYAN, () -> {
                    dismissWithoutCallback();
                    callbacks.onClassic3dsAction(42);
                });
                btnRow.addView(b3ds, new LinearLayout.LayoutParams(-1, -2));
            }
            inspector.addView(btnRow);
        }

        if (wide) {
            outer.addView(gridCard, new LinearLayout.LayoutParams(0, -2, 1.3f));
            LinearLayout.LayoutParams ilp = new LinearLayout.LayoutParams(0, -2, 1f);
            ilp.setMarginStart(dp(10));
            outer.addView(inspector, ilp);
        } else {
            outer.addView(gridCard, new LinearLayout.LayoutParams(-1, -2));
            LinearLayout.LayoutParams ilp = new LinearLayout.LayoutParams(-1, -2);
            ilp.topMargin = dp(8);
            outer.addView(inspector, ilp);
        }
        bodyHost.addView(outer);
    }

    // =========================================================================
    // SCREEN 07: PC BOX STORAGE (Box Grid + Party Dock + Swap / Move)
    // =========================================================================
    private void renderPcBoxScreen07() {
        LinearLayout top = new LinearLayout(activity);
        top.setGravity(Gravity.CENTER_VERTICAL);
        top.setPadding(0, 0, 0, dp(8));
        top.addView(pillBtn("◀ Box", KALOS_NAVY, STROKE_SUB, () -> {
            pcBoxIdx = (pcBoxIdx + 30) % 31;
            pcSelectedSlot = -1;
            PokeZCompanion.nativeRequestPcBox(pcBoxIdx);
            pollPcAsync(0);
        }));
        TextView bTitle = txt(" Box " + (pcBoxIdx + 1) + " / 31 ", 14, 0xffffffff, true);
        bTitle.setGravity(Gravity.CENTER);
        top.addView(bTitle, new LinearLayout.LayoutParams(0, -2, 1f));
        top.addView(pillBtn("Box ▶", KALOS_NAVY, STROKE_SUB, () -> {
            pcBoxIdx = (pcBoxIdx + 1) % 31;
            pcSelectedSlot = -1;
            PokeZCompanion.nativeRequestPcBox(pcBoxIdx);
            pollPcAsync(0);
        }));
        bodyHost.addView(top);

        JSONArray slots = livePcBoxObj != null ? livePcBoxObj.optJSONArray("slots") : null;
        if (slots == null || slots.length() < 30) {
            LinearLayout c = cardPanel(14);
            c.addView(txt("PC Box RAM Not Ready", 14, 0xffffffff, true));
            c.addView(pillBtn("Refresh Box", KALOS_BLUE, KALOS_CYAN, () -> {
                PokeZCompanion.nativeRequestPcBox(pcBoxIdx);
                pollPcAsync(0);
            }));
            bodyHost.addView(c);
            return;
        }

        boolean wide = isWideFold();
        LinearLayout outer = new LinearLayout(activity);
        outer.setOrientation(wide ? LinearLayout.HORIZONTAL : LinearLayout.VERTICAL);

        // 5x6 Box Grid (6 columns)
        LinearLayout boxPanel = cardPanel(8);
        for (int r = 0; r < 5; r++) {
            LinearLayout row = new LinearLayout(activity);
            if (r > 0) row.setPadding(0, dp(4), 0, 0);
            for (int c = 0; c < 6; c++) {
                final int slotIdx = r * 6 + c;
                JSONObject mon = slots.optJSONObject(slotIdx);
                boolean sel = slotIdx == pcSelectedSlot;
                LinearLayout cell = new LinearLayout(activity);
                cell.setOrientation(LinearLayout.VERTICAL);
                cell.setGravity(Gravity.CENTER);
                cell.setPadding(dp(3), dp(4), dp(3), dp(4));
                cell.setBackground(boxBg(sel ? KALOS_NAVY : BG_CARD, sel ? KALOS_CYAN : STROKE_SUB, sel ? 2 : 1, 7));
                if (mon != null) {
                    int sp = mon.optInt("species");
                    cell.addView(PokeZSprites.pokemonIconView(activity, mon.optBoolean("is_egg") ? 0 : sp, 32, KALOS_BLUE));
                    cell.addView(txt(mon.optBoolean("is_egg") ? "Egg" : ("Lv" + mon.optInt("level")), 8, 0xffcbd5e1, true));
                } else {
                    View blank = new View(activity);
                    cell.addView(blank, new LinearLayout.LayoutParams(dp(32), dp(32)));
                    cell.addView(txt("·", 8, 0xff475569, false));
                }
                cell.setOnClickListener(v -> {
                    if (pcSelectedSlot >= 0 && pcSelectedSlot != slotIdx && mon == null) {
                        PokeZCompanion.nativePcMoveSlot(pcBoxIdx, pcSelectedSlot, pcBoxIdx, slotIdx);
                        pcSelectedSlot = -1;
                        PokeZCompanion.nativeRequestPcBox(pcBoxIdx);
                        pollPcAsync(0);
                    } else {
                        pcSelectedSlot = slotIdx;
                        renderTab();
                    }
                });
                LinearLayout.LayoutParams clp = new LinearLayout.LayoutParams(0, -2, 1f);
                if (c > 0) clp.setMarginStart(dp(4));
                row.addView(cell, clp);
            }
            boxPanel.addView(row);
        }

        // Bottom Party Dock inside PC Box view for quick 1-tap swap
        JSONArray party = liveHudObj != null ? liveHudObj.optJSONArray("party") : null;
        if (party != null && party.length() > 0) {
            TextView pdLbl = txt("Party Dock (select a Box Pokémon above, then tap a Party slot to swap):",
                    9, KALOS_CYAN, true);
            pdLbl.setPadding(0, dp(8), 0, dp(4));
            boxPanel.addView(pdLbl);
            LinearLayout pdRow = new LinearLayout(activity);
            for (int i = 0; i < 6; i++) {
                final int pIdx = i;
                JSONObject pm = i < party.length() ? party.optJSONObject(i) : null;
                LinearLayout pCell = new LinearLayout(activity);
                pCell.setOrientation(LinearLayout.VERTICAL);
                pCell.setGravity(Gravity.CENTER);
                pCell.setPadding(dp(3), dp(4), dp(3), dp(4));
                pCell.setBackground(boxBg(0xff102642, 0xff3b82f6, 1, 7));
                if (pm != null) {
                    int psp = pm.optInt("species");
                    pCell.addView(PokeZSprites.pokemonIconView(activity, pm.optBoolean("is_egg") ? 0 : psp, 30, KALOS_BLUE));
                    TextView pl = txt(speciesName(psp), 8, 0xffffffff, false);
                    pl.setSingleLine(true);
                    pl.setEllipsize(TextUtils.TruncateAt.END);
                    pCell.addView(pl);
                    pCell.setOnClickListener(v -> {
                        if (pcSelectedSlot >= 0) {
                            PokeZCompanion.nativePcSwapParty(pIdx, pcBoxIdx, pcSelectedSlot);
                            pcSelectedSlot = -1;
                            refreshLiveHudLater(140L);
                            PokeZCompanion.nativeRequestPcBox(pcBoxIdx);
                            pollPcAsync(1);
                        }
                    });
                } else {
                    pCell.addView(new View(activity), new LinearLayout.LayoutParams(dp(30), dp(30)));
                }
                LinearLayout.LayoutParams plp = new LinearLayout.LayoutParams(0, -2, 1f);
                if (i > 0) plp.setMarginStart(dp(4));
                pdRow.addView(pCell, plp);
            }
            boxPanel.addView(pdRow);
        }

        // Right Inspector for Selected Box Pokémon
        LinearLayout inspector = cardPanel(10);
        JSONObject selBoxMon = (pcSelectedSlot >= 0 && pcSelectedSlot < slots.length()) ? slots.optJSONObject(pcSelectedSlot) : null;
        if (selBoxMon != null) {
            int sp = selBoxMon.optInt("species");
            LinearLayout ih = new LinearLayout(activity);
            ih.setGravity(Gravity.CENTER_VERTICAL);
            ih.addView(PokeZSprites.pokemonIconView(activity, sp, 52, KALOS_CYAN));
            LinearLayout ic = new LinearLayout(activity);
            ic.setOrientation(LinearLayout.VERTICAL);
            ic.setPadding(dp(8), 0, 0, 0);
            ic.addView(txt(((selBoxMon.optBoolean("is_shiny") ? "★ " : "") + speciesName(sp)), 14, 0xffffffff, true));
            int nat = selBoxMon.optInt("nature", 0);
            String natName = (nat >= 0 && nat < NATURES.length) ? NATURES[nat] : "Docile";
            ic.addView(txt("Lv." + selBoxMon.optInt("level") + " · " + natName, 10, 0xffcbd5e1, false));
            ih.addView(ic, new LinearLayout.LayoutParams(0, -2, 1f));
            inspector.addView(ih);

            String evoHint = buildCompactEvoHint(sp);
            if (!evoHint.isEmpty()) inspector.addView(txt(evoHint, 10, KALOS_CYAN, true));

            JSONArray ivs = selBoxMon.optJSONArray("ivs");
            if (ivs != null && ivs.length() == 6) {
                inspector.addView(txt(String.format(Locale.ROOT, "IVs: %d/%d/%d/%d/%d/%d",
                        ivs.optInt(0), ivs.optInt(1), ivs.optInt(2), ivs.optInt(4), ivs.optInt(5), ivs.optInt(3)),
                        10, 0xff94a3b8, false));
            }
            TextView hint = txt("Tap any Party slot below the Box Grid to swap this Pokémon into your party, or tap an empty Box slot to move it.",
                    10, 0xff93c5fd, false);
            hint.setPadding(0, dp(6), 0, 0);
            inspector.addView(hint);
        } else {
            inspector.addView(txt("PC Box Inspector", 13, 0xffffffff, true));
            inspector.addView(txt("Select any occupied Box slot to inspect IVs, Nature, Evolutions, or swap with your Party.",
                    11, 0xff94a3b8, false));
        }

        if (wide) {
            outer.addView(boxPanel, new LinearLayout.LayoutParams(0, -2, 1.4f));
            LinearLayout.LayoutParams ilp = new LinearLayout.LayoutParams(0, -2, 1f);
            ilp.setMarginStart(dp(10));
            outer.addView(inspector, ilp);
        } else {
            outer.addView(boxPanel, new LinearLayout.LayoutParams(-1, -2));
            LinearLayout.LayoutParams ilp = new LinearLayout.LayoutParams(-1, -2);
            ilp.topMargin = dp(8);
            outer.addView(inspector, ilp);
        }
        bodyHost.addView(outer);
    }

    // =========================================================================
    // SCREEN 09: TRAINER CARD, SAVE / SETTINGS & CLASSIC 3DS PSS/AMIE/TRAINING
    // =========================================================================
    private void renderTrainerAndSaveScreen09() {
        boolean wide = isWideFold();
        LinearLayout outer = new LinearLayout(activity);
        outer.setOrientation(wide ? LinearLayout.HORIZONTAL : LinearLayout.VERTICAL);

        // Left: Trainer Card & 8 Kalos Badges
        LinearLayout card = cardPanel(12);
        card.addView(txt("KALOS TRAINER CARD", 13, KALOS_CYAN, true));

        String name = liveHudObj != null ? liveHudObj.optString("trainer_name", "") : "";
        if (name.isEmpty() && saveSummary != null) name = saveSummary.optString("ot_name", "Trainer");
        if (name.isEmpty()) name = "Trainer";
        int tid = liveHudObj != null ? liveHudObj.optInt("trainer_tid", 0) : 0;
        if (tid == 0 && saveSummary != null) tid = saveSummary.optInt("tid", 0);
        int money = liveHudObj != null ? liveHudObj.optInt("money", 0) : 0;
        if (money == 0 && saveSummary != null) money = saveSummary.optInt("money", 0);

        card.addView(txt(name + "   (ID No. " + String.format(Locale.ROOT, "%05d", tid) + ")", 15, 0xffffffff, true));
        card.addView(txt("Money: ₽" + String.format(Locale.US, "%,d", money)
                + "   ·   Pokédex: " + caughtSet.size() + " Caught / " + seenSet.size() + " Seen", 11, KALOS_GOLD, false));
        if (saveSummary != null && saveSummary.has("played_hours")) {
            card.addView(txt(String.format(Locale.ROOT, "Save Play Time: %d:%02d",
                    saveSummary.optInt("played_hours"), saveSummary.optInt("played_minutes")),
                    10, 0xff94a3b8, false));
        }

        int badgeMask = liveHudObj != null ? liveHudObj.optInt("badge_mask", 0) : 0;
        int cap = liveHudObj != null ? liveHudObj.optInt("level_cap", 12) : 12;
        TextView bh = txt("Kalos Gym Badges Case (Hard Cap Lv." + cap + ")", 11, 0xffe2e8f0, true);
        bh.setPadding(0, dp(8), 0, dp(4));
        card.addView(bh);
        for (int r = 0; r < 2; r++) {
            LinearLayout bRow = new LinearLayout(activity);
            if (r > 0) bRow.setPadding(0, dp(4), 0, 0);
            for (int c = 0; c < 4; c++) {
                int idx = r * 4 + c;
                boolean won = (badgeMask & (1 << idx)) != 0;
                TextView cell = txt((won ? "★ " : "○ ") + GYM_LEADERS[idx], 9,
                        won ? 0xffffffff : 0xff64748b, won);
                cell.setGravity(Gravity.CENTER);
                cell.setPadding(dp(4), dp(6), dp(4), dp(6));
                cell.setBackground(boxBg(won ? 0xff1e3a8a : BG_CARD, won ? KALOS_GOLD : STROKE_SUB, 1, 7));
                LinearLayout.LayoutParams blp = new LinearLayout.LayoutParams(0, -2, 1f);
                if (c > 0) blp.setMarginStart(dp(4));
                bRow.addView(cell, blp);
            }
            card.addView(bRow);
        }

        TextView wardBtn = pillBtn("Trainer Wardrobe (Outfits)", KALOS_NAVY, KALOS_BLUE, () -> {
            dismissWithoutCallback();
            callbacks.onOpenWardrobe();
        });
        LinearLayout.LayoutParams wlp = new LinearLayout.LayoutParams(-1, -2);
        wlp.topMargin = dp(10);
        card.addView(wardBtn, wlp);

        // Right: Save & System Console + Individual Classic 3DS Feature Buttons
        LinearLayout sys = cardPanel(12);
        sys.addView(txt("SYSTEM & SAVE CONSOLE", 13, KALOS_CYAN, true));

        TextView saveBtn = pillBtn("💾 SAVE GAME (Open Classic 3DS Save)", KALOS_BLUE, KALOS_CYAN, () -> {
            dismissWithoutCallback();
            callbacks.onClassic3dsAction(51);
        });
        saveBtn.setTextSize(13);
        saveBtn.setPadding(dp(12), dp(12), dp(12), dp(12));
        LinearLayout.LayoutParams slp = new LinearLayout.LayoutParams(-1, -2);
        slp.topMargin = dp(8);
        sys.addView(saveBtn, slp);

        LinearLayout setRow = new LinearLayout(activity);
        setRow.setPadding(0, dp(8), 0, 0);
        TextView cfgBtn = pillBtn("Pokémon Z Settings", 0xff1e293b, 0xff64748b, () -> {
            dismissWithoutCallback();
            callbacks.onOpenSettings();
        });
        TextView gameOptBtn = pillBtn("3DS Game Options", KALOS_NAVY, STROKE_SUB, () -> {
            dismissWithoutCallback();
            callbacks.onClassic3dsAction(45);
        });
        setRow.addView(cfgBtn, new LinearLayout.LayoutParams(0, -2, 1f));
        LinearLayout.LayoutParams golp = new LinearLayout.LayoutParams(0, -2, 1f);
        golp.setMarginStart(dp(6));
        setRow.addView(gameOptBtn, golp);
        sys.addView(setRow);

        // Low-priority Individual Classic 3DS Buttons for PSS, Pokémon-Amie & Super Training
        TextView pssHdr = txt("Classic 3DS Bottom Features (Opens Native 3DS Screen)", 10, 0xff94a3b8, true);
        pssHdr.setPadding(0, dp(12), 0, dp(5));
        sys.addView(pssHdr);

        LinearLayout classicRow = new LinearLayout(activity);
        TextView pssBtn = pillBtn("PSS", 0xff9a6700, 0xfffacc15, () -> {
            dismissWithoutCallback();
            callbacks.onClassic3dsAction(48);
        });
        TextView amieBtn = pillBtn("Pokémon-Amie", 0xff9d174d, 0xfff472b6, () -> {
            dismissWithoutCallback();
            callbacks.onClassic3dsAction(49);
        });
        TextView stBtn = pillBtn("Super Training", 0xff0f766e, 0xff2dd4bf, () -> {
            dismissWithoutCallback();
            callbacks.onClassic3dsAction(50);
        });
        classicRow.addView(pssBtn, new LinearLayout.LayoutParams(0, -2, 1f));
        LinearLayout.LayoutParams amlp = new LinearLayout.LayoutParams(0, -2, 1f);
        amlp.setMarginStart(dp(5));
        classicRow.addView(amieBtn, amlp);
        LinearLayout.LayoutParams stlp = new LinearLayout.LayoutParams(0, -2, 1f);
        stlp.setMarginStart(dp(5));
        classicRow.addView(stBtn, stlp);
        sys.addView(classicRow);

        if (wide) {
            outer.addView(card, new LinearLayout.LayoutParams(0, -2, 1.1f));
            LinearLayout.LayoutParams syslp = new LinearLayout.LayoutParams(0, -2, 1f);
            syslp.setMarginStart(dp(10));
            outer.addView(sys, syslp);
        } else {
            outer.addView(card, new LinearLayout.LayoutParams(-1, -2));
            LinearLayout.LayoutParams syslp = new LinearLayout.LayoutParams(-1, -2);
            syslp.topMargin = dp(8);
            outer.addView(sys, syslp);
        }
        bodyHost.addView(outer);
    }
}
