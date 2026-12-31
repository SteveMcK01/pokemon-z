package io.github.zakuro.android;

import android.app.Activity;
import android.app.AlertDialog;
import android.app.Dialog;
import android.content.ClipData;
import android.content.Context;
import android.content.SharedPreferences;
import android.graphics.Bitmap;
import android.graphics.Outline;
import android.graphics.Typeface;
import android.graphics.drawable.GradientDrawable;
import android.os.Handler;
import android.os.Looper;
import android.text.Editable;
import android.text.TextUtils;
import android.text.TextWatcher;
import android.util.SparseArray;
import android.util.SparseIntArray;
import android.view.DragEvent;
import android.view.Gravity;
import android.view.KeyEvent;
import android.view.MotionEvent;
import android.view.View;
import android.view.ViewGroup;
import android.view.ViewOutlineProvider;
import android.view.Window;
import android.view.WindowManager;
import android.widget.AdapterView;
import android.widget.ArrayAdapter;
import android.widget.BaseAdapter;
import android.widget.EditText;
import android.widget.FrameLayout;
import android.widget.HorizontalScrollView;
import android.widget.ImageView;
import android.widget.LinearLayout;
import android.widget.ListView;
import android.widget.ProgressBar;
import android.widget.ScrollView;
import android.widget.Spinner;
import android.widget.TextView;
import android.widget.Toast;
import java.io.File;
import java.io.RandomAccessFile;
import java.nio.charset.StandardCharsets;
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
 * Unified Native Gen 6 / Fold-Adaptive Kalos Menu Hub (Milestones 5B-5D):
 * - Screen 03: Pokemon Party (2x3 Grid + Master-Detail Inspector + Quick Heal / Switch / Item)
 * - Screen 06: Pokemon Summary Sub-Menu (Pedestal Sprite + 6-Stat Radar Hexagon + Moves + Evos)
 * - Screen 04: Kalos Pokedex (Filterable List + Hero Sprite + Evolution + Where to Catch / Spawns)
 * - Screen 05: Bag & Inventory (5 Live Pouches w/ ROM Item Icons + Use / Give / Sort)
 * - Screen 07: PC Box Storage (31 Live Boxes + Party Dock + Swap / Move)
 * - Screen 08: Kalos Trainer Profile, Save & System Settings (Portrait, 8 Badges, Save, Live Options)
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
        "Viola", "Grant", "Korrina", "Ramos",
        "Clemont", "Valerie", "Olympia", "Wulfric"
    };
    private static final String[] GYM_BADGE_NAMES = {
        "Bug Badge", "Cliff Badge", "Rumble Badge", "Plant Badge",
        "Voltage Badge", "Fairy Badge", "Psychic Badge", "Iceberg Badge"
    };
    private static final String[] GYM_CITIES = {
        "Santalune City", "Cyllage City", "Shalour City", "Coumarine City",
        "Lumiose City", "Laverre City", "Anistar City", "Snowbelle City"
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
        void onOpenEmulatorSettings();
        void onOpenSaveFolder();
        void onPokeZConfigChanged();
        void onRestartGame();
        void onQuitToLibrary();
        void onClassic3dsAction(int uiActionCode);
    }

    private final Activity activity;
    private final Palette p;
    private final String titleId;
    private final HubCallbacks callbacks;
    private final Handler handler = new Handler(Looper.getMainLooper());

    private android.app.Dialog dialog;
    private ScrollView mainScroll;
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
    private JSONObject trainerFashionObj;

    private final SparseArray<JSONObject> speciesById = new SparseArray<>();
    private final SparseArray<JSONObject> moveById = new SparseArray<>();
    private final SparseIntArray tmItemToMoveId = new SparseIntArray();
    private final SparseIntArray tmItemToBit = new SparseIntArray();
    private final SparseArray<JSONObject> zoneById = new SparseArray<>();
    private final SparseArray<List<PokeZDexPanel.PreEvoEdge>> preEvosById = new SparseArray<>();
    private final List<JSONObject> allSpecies = new ArrayList<>();
    private final List<String> abilityNames = new ArrayList<>();
    private final List<String> itemNames = new ArrayList<>();
    private final List<String> itemDescs = new ArrayList<>();
    private final List<String> moveDescs = new ArrayList<>();
    private final Set<Integer> registeredItems = new HashSet<>();
    private final Set<Integer> caughtSet = new HashSet<>();
    private final Set<Integer> seenSet = new HashSet<>();

    // Screen state
    private int selectedPartyIdx = 0;
    private int partySwapSourceIdx = -1;
    private boolean partySummaryMode = false;
    private int summarySubTab = 0; // 0=Stats/Moves, 1=Learnset/Info

    private final PokeZDexPanel dexPanel;
    private Dialog tmMoveForgetDialog;

    private int bagPocket = 1; // 0=Items, 1=Medicine, 2=Balls, 3=TMs/HMs, 4=Berries, 5=Key Items
    private int bagSelectedItemId = -1;
    private int bagPartyActionMode = 0; // 0=normal Bag, 1=USE on Party, 2=GIVE held item, 3=TEACH TM/HM
    private int bagActionItemId = -1;
    private int bagActionPouchCode = 0;

    private int pcBoxIdx = 0;
    private int pcSelectedSlot = -1;
    private int pcSelectedPartyIdx = -1; // 0..5 when previewing a Party Dock slot
    private int pcSwapPartySourceIdx = -1; // 0..5 when SWAP WITH BOX is armed
    private String pcQuery = "";
    private boolean pcFilterOpen = false;
    private int pcFilterPreset = 0; // 0=All, 1=Shiny, 2=Eggs
    private int pcMoveSourceBox = -1;
    private int pcLastToastSeq = -1;
    private int pcMoveSourceSlot = -1;
    private int pcYawDeg = -22;

    private boolean hasGameConfig = false;
    private int currentGameConfigRaw = 2; // 32-bit Gen 6 ConfigSave6 bitfield (default talkSpeed=Fast)
    private int selectedBadgeIdx = -1;
    private TextView saveFolderValTv;
    private static volatile java.lang.ref.WeakReference<PokeZMenuHub> sActiveHub;

    static void refreshSaveFolder() {
        PokeZMenuHub hub = sActiveHub != null ? sActiveHub.get() : null;
        if (hub == null || hub.destroyed || hub.activity.isFinishing()) return;
        hub.activity.runOnUiThread(() -> {
            if (!hub.destroyed && hub.saveFolderValTv != null) {
                hub.saveFolderValTv.setText(SaveManager.describeShortFolder(hub.activity));
            }
        });
    }

    private interface InlineOptionHandler {
        void onTap(TextView valTv);
    }

    private int inspectorAnimGen = 0;
    private int summaryYawDeg = -22;
    private final AtomicBoolean inspectorFrameBusy = new AtomicBoolean(false);
    private Runnable inspectorAnimRunnable = null;

    private boolean destroyed = false;

    private PokeZMenuHub(Activity activity, Palette p, String titleId, int initialTab, HubCallbacks callbacks) {
        this.activity = activity;
        this.p = p;
        this.titleId = titleId == null ? "" : titleId.toUpperCase(Locale.ROOT);
        this.activeTab = Math.max(0, Math.min(4, initialTab));
        this.callbacks = callbacks;
        this.dexPanel = new PokeZDexPanel(activity, true, this::renderTab);
        loadRegisteredItems();
    }

    static void show(Activity activity, Palette p, String titleId, int initialTab, HubCallbacks callbacks) {
        new PokeZMenuHub(activity, p, titleId, initialTab, callbacks).open();
    }

    private void loadRegisteredItems() {
        registeredItems.clear();
        SharedPreferences prefs = activity.getSharedPreferences("pokez_bag_prefs", Context.MODE_PRIVATE);
        String raw = prefs.getString("registered_items", "");
        if (raw == null || raw.isEmpty()) return;
        for (String part : raw.split(",")) {
            try {
                int id = Integer.parseInt(part.trim());
                if (id > 0) registeredItems.add(id);
            } catch (NumberFormatException ignored) {
            }
        }
    }

    private void saveRegisteredItems() {
        StringBuilder sb = new StringBuilder();
        for (Integer id : registeredItems) {
            if (id == null || id <= 0) continue;
            if (sb.length() > 0) sb.append(',');
            sb.append(id);
        }
        activity.getSharedPreferences("pokez_bag_prefs", Context.MODE_PRIVATE)
                .edit()
                .putString("registered_items", sb.toString())
                .apply();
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

    private TextView typeBadge(int typeId) {
        int color = (typeId >= 0 && typeId < TYPE_COLORS.length) ? TYPE_COLORS[typeId] : 0xff64748b;
        String label = (typeId >= 0 && typeId < TYPE_SHORT.length) ? TYPE_SHORT[typeId] : "???";
        return badge(label, color);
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

    private TextView pillBtn(String s, int bg, int stroke, Runnable onClick) {
        TextView tv = txt(s, 12.5f, 0xffffffff, true);
        tv.setGravity(Gravity.CENTER);
        tv.setPadding(dp(10), dp(7), dp(10), dp(7));
        tv.setBackground(boxBg(bg, stroke, 1, 8));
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

    private void open() {
        LinearLayout root = new LinearLayout(activity);
        root.setOrientation(LinearLayout.VERTICAL);
        root.setBackground(PokeZTheme.kalosBackdrop(activity, 0xff0b172c, 0xff060e1c, 0xff38bdf8));
        root.setPadding(dp(10), dp(8), dp(10), dp(8));

        // Glossy Header bar
        LinearLayout hdr = new LinearLayout(activity);
        hdr.setGravity(Gravity.CENTER_VERTICAL);
        hdr.setBackground(PokeZTheme.glassPanel(activity, 0xff162b4d, 0xff0c182d, PokeZTheme.STROKE_SUBTLE, 1, 12));
        hdr.setPadding(dp(12), dp(8), dp(10), dp(8));
        LinearLayout.LayoutParams hlp = new LinearLayout.LayoutParams(-1, -2);
        hlp.bottomMargin = dp(8);

        View logoIv = PokeZTheme.iconView(activity, PokeZTheme.ICON_POKEBALL, 24, 0xffef4444);
        LinearLayout.LayoutParams llp = (LinearLayout.LayoutParams) logoIv.getLayoutParams();
        llp.setMarginEnd(dp(8));
        hdr.addView(logoIv, llp);

        LinearLayout titleCol = new LinearLayout(activity);
        titleCol.setOrientation(LinearLayout.VERTICAL);
        titleCol.addView(txt("POKÉMON Z · KALOS HUB", 15, 0xffffffff, true));
        subtitleTv = txt("Loading live RAM & ROM data…", 10, 0xff93c5fd, false);
        titleCol.addView(subtitleTv);
        hdr.addView(titleCol, new LinearLayout.LayoutParams(0, -2, 1f));

        TextView radarQuick = glossBtn("Map / Radar", 0xff1e3a8a, 0xff142654, KALOS_CYAN, () -> {
            dismissWithoutCallback();
            callbacks.onOpenCompanion(1);
        });
        radarQuick.setPadding(dp(12), dp(6), dp(12), dp(6));
        PokeZTheme.setLeftIcon(activity, radarQuick, PokeZTheme.ICON_RADAR, 16, 6);
        LinearLayout.LayoutParams rqp = new LinearLayout.LayoutParams(-2, -2);
        rqp.setMarginEnd(dp(6));
        hdr.addView(radarQuick, rqp);

        TextView closeBtn = glossBtn("✕ Close", 0xffdc2626, 0xff991b1b, 0xfff87171, () -> {
            if (dialog != null) dialog.dismiss();
        });
        hdr.addView(closeBtn);
        root.addView(hdr, hlp);

        // Top Navigation Tabs w/ Vector Icons
        HorizontalScrollView navScroll = new HorizontalScrollView(activity);
        navScroll.setHorizontalScrollBarEnabled(false);
        navRow = new LinearLayout(activity);
        navRow.setOrientation(LinearLayout.HORIZONTAL);
        String[] tabNames = {"Party", "Pokédex", "Bag", "PC Box", "Trainer & Save"};
        int[] tabIcons = {
            PokeZTheme.ICON_POKEBALL, PokeZTheme.ICON_POKEDEX, PokeZTheme.ICON_BAG,
            PokeZTheme.ICON_MEGA, PokeZTheme.ICON_TRAINER_CARD
        };
        for (int i = 0; i < tabNames.length; i++) {
            final int idx = i;
            LinearLayout tab = new LinearLayout(activity);
            tab.setOrientation(LinearLayout.HORIZONTAL);
            tab.setGravity(Gravity.CENTER);
            tab.setPadding(dp(12), dp(7), dp(14), dp(7));
            View tic = PokeZTheme.iconView(activity, tabIcons[i], 15, 0xffffffff);
            LinearLayout.LayoutParams tilp = (LinearLayout.LayoutParams) tic.getLayoutParams();
            tilp.setMarginEnd(dp(6));
            tab.addView(tic, tilp);
            tab.addView(txt(tabNames[i], 12, 0xffffffff, true));
            tab.setOnClickListener(v -> {
                PokeZSfx.playSelect();
                if (activeTab == idx && idx == 0 && partySummaryMode) {
                    partySummaryMode = false;
                } else if (activeTab == idx && idx == 1 && dexPanel.isEntrySummaryMode()) {
                    dexPanel.clearEntrySummaryMode();
                } else if (activeTab == idx && idx == 2 && bagPartyActionMode != 0) {
                    bagPartyActionMode = 0;
                }
                activeTab = idx;
                partySwapSourceIdx = -1;
                if (idx != 1) dexPanel.clearEntrySummaryMode();
                if (idx != 2) bagPartyActionMode = 0;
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

        // Main Scroll Container (fillViewport ensures split layouts fill full height cleanly)
        mainScroll = new ScrollView(activity);
        mainScroll.setVerticalScrollBarEnabled(false);
        mainScroll.setFillViewport(true);
        bodyHost = new LinearLayout(activity);
        bodyHost.setOrientation(LinearLayout.VERTICAL);
        mainScroll.addView(bodyHost, new ScrollView.LayoutParams(-1, -2));
        root.addView(mainScroll, new LinearLayout.LayoutParams(-1, 0, 1f));

        dialog = PokeZTheme.createFullscreenDialog(activity, root, PokeZTheme.BG_CANVAS);
        sActiveHub = new java.lang.ref.WeakReference<>(this);
        dialog.setOnDismissListener(d -> {
            PokeZMenuHub cur = sActiveHub != null ? sActiveHub.get() : null;
            if (cur == this) sActiveHub = null;
            saveFolderValTv = null;
            destroyed = true;
            stopInspectorAnim();
            callbacks.onDismiss();
        });
        dialog.setOnKeyListener((d, code, ev) -> {
            if (code == KeyEvent.KEYCODE_BUTTON_B && ev.getAction() == KeyEvent.ACTION_UP) {
                if (activeTab == 0 && partySummaryMode) {
                    partySummaryMode = false;
                    renderTab();
                } else if (activeTab == 1 && dexPanel.handleBack()) {
                    // Handled internally by PokeZDexPanel
                } else if (activeTab == 2 && bagPartyActionMode != 0) {
                    bagPartyActionMode = 0;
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
                dexPanel.clearEntrySummaryMode();
                bagPartyActionMode = 0;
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
        PokeZTheme.applyFullscreenWindow(dialog.getWindow(), PokeZTheme.BG_CANVAS);
        PokeZTheme.animateDialogEnter(root);
        Window w = dialog.getWindow();
        if (w != null) {
            w.clearFlags(WindowManager.LayoutParams.FLAG_NOT_FOCUSABLE
                    | WindowManager.LayoutParams.FLAG_ALT_FOCUSABLE_IM);
            w.setSoftInputMode(WindowManager.LayoutParams.SOFT_INPUT_ADJUST_PAN);
        }

        styleNavTabs();
        loadDataAsync();
    }

    private void dismissWithoutCallback() {
        stopInspectorAnim();
        dismissTmMoveForgetOverlay();
        if (dialog != null) {
            dialog.setOnDismissListener(null);
            dialog.dismiss();
        }
        destroyed = true;
    }

    private void stopInspectorAnim() {
        inspectorAnimGen++;
        if (inspectorAnimRunnable != null) {
            handler.removeCallbacks(inspectorAnimRunnable);
            inspectorAnimRunnable = null;
        }
        inspectorFrameBusy.set(false);
        if (dexPanel != null) dexPanel.stopAnimations();
    }

    private boolean isAnimModeActive(int mode) {
        switch (mode) {
            case 0: return activeTab == 0 && !partySummaryMode;
            case 1: return activeTab == 0 && partySummaryMode;
            case 4: return activeTab == 3;
            default: return false;
        }
    }

    private void startModelAnim(
            ImageView heroView, int species, int form, boolean female, boolean shiny, int renderPx, int mode) {
        stopInspectorAnim();
        if (destroyed || species <= 0) return;
        final int gen = inspectorAnimGen;
        final int[] tick = {0};
        inspectorAnimRunnable = new Runnable() {
            @Override
            public void run() {
                if (destroyed || gen != inspectorAnimGen || !isAnimModeActive(mode)) {
                    return;
                }
                final Runnable self = this;
                if (inspectorFrameBusy.compareAndSet(false, true)) {
                    final int t = tick[0]++;
                    final int yaw = mode == 1 ? summaryYawDeg : (mode == 4 ? pcYawDeg : -22);
                    PokeZSprites.postModelTask(() -> {
                        Bitmap bmp = PokeZSprites.pokemonModelBitmap(species, form, female, shiny, renderPx, yaw, t);
                        handler.post(() -> {
                            inspectorFrameBusy.set(false);
                            if (!destroyed && gen == inspectorAnimGen && isAnimModeActive(mode)) {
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
        handler.postDelayed(inspectorAnimRunnable, 120L);
    }

    private void styleNavTabs() {
        for (int i = 0; i < navRow.getChildCount(); i++) {
            LinearLayout tab = (LinearLayout) navRow.getChildAt(i);
            boolean sel = (i == activeTab);
            tab.setBackground(sel
                    ? PokeZTheme.glossButton(activity, 0xff3b82f6, 0xff1d4ed8, KALOS_CYAN, 10)
                    : PokeZTheme.glassPanel(activity, PokeZTheme.BG_CARD_TOP, PokeZTheme.BG_CARD_BOT, STROKE_SUB, 1, 10));
            TextView tv = (TextView) tab.getChildAt(1);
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
            boolean cfgValid = false;
            int savRawCfg = 2;
            File mainSav = SaveManager.findMainSaveFile(activity, titleId);
            if (mainSav.isFile()) {
                try {
                    String sJson = PokeZCompanion.nativeInspectSaveJson(mainSav.getAbsolutePath());
                    if (sJson != null && !sJson.isEmpty()) sav = new JSONObject(sJson);
                } catch (Exception ignored) {
                }
                if (mainSav.length() >= 0x16204L) {
                    try (RandomAccessFile raf = new RandomAccessFile(mainSav, "r")) {
                        byte[] buf4 = new byte[4];
                        raf.seek(0x16200L);
                        raf.readFully(buf4);
                        savRawCfg = (buf4[0] & 0xff)
                                | ((buf4[1] & 0xff) << 8)
                                | ((buf4[2] & 0xff) << 16)
                                | ((buf4[3] & 0xff) << 24);
                        cfgValid = true;
                    } catch (Exception ignored) {
                    }
                }
            }

            PokeZCompanion.nativeRequestLiveBag();
            PokeZCompanion.nativeRequestPcBox(pcBoxIdx);
            PokeZFashionDialog.nativeRequestLiveFashion();

            JSONObject savFashion = null;
            if (mainSav.isFile()) {
                try {
                    String fJson = PokeZFashionDialog.nativeInspectSaveFashion(mainSav.getAbsolutePath());
                    if (fJson != null && !fJson.isEmpty()) savFashion = new JSONObject(fJson);
                } catch (Exception ignored) {
                }
            }

            final JSONObject fLive = live;
            final JSONObject fDex = dex;
            final JSONObject fSav = sav;
            final JSONObject fSavFashion = savFashion;
            final boolean fCfgValid = cfgValid;
            final int fSavRawCfg = savRawCfg;
            handler.postDelayed(() -> {
                if (destroyed) return;
                if (fLive != null && fLive.optBoolean("config_valid", false)) {
                    hasGameConfig = true;
                    currentGameConfigRaw = fLive.optInt("config_raw", 2);
                } else if (fCfgValid) {
                    hasGameConfig = true;
                    currentGameConfigRaw = fSavRawCfg;
                }
                JSONObject bag = null;
                JSONObject pc = null;
                JSONObject liveFashion = null;
                try {
                    bag = new JSONObject(PokeZCompanion.nativeLiveBagJson());
                } catch (Exception ignored) {
                }
                try {
                    pc = new JSONObject(PokeZCompanion.nativeLivePcBoxJson());
                } catch (Exception ignored) {
                }
                try {
                    JSONObject cand = new JSONObject(PokeZFashionDialog.nativeLiveFashionJson());
                    if (cand.optBoolean("ok", false)) liveFashion = cand;
                } catch (Exception ignored) {
                }
                trainerFashionObj = liveFashion != null ? liveFashion : fSavFashion;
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
        syncRegisteredKeyItemsFromBag(bag);
        livePcBoxObj = pc;

        speciesById.clear();
        moveById.clear();
        tmItemToMoveId.clear();
        tmItemToBit.clear();
        zoneById.clear();
        preEvosById.clear();
        allSpecies.clear();
        abilityNames.clear();
        itemNames.clear();
        itemDescs.clear();
        moveDescs.clear();
        caughtSet.clear();
        seenSet.clear();

        if (dex != null) {
            JSONArray ablArr = dex.optJSONArray("abilities");
            if (ablArr != null) for (int i = 0; i < ablArr.length(); i++) abilityNames.add(ablArr.optString(i, ""));
            JSONArray itemArr = dex.optJSONArray("items");
            if (itemArr != null) for (int i = 0; i < itemArr.length(); i++) itemNames.add(itemArr.optString(i, ""));
            JSONArray descArr = dex.optJSONArray("item_descs");
            if (descArr != null) for (int i = 0; i < descArr.length(); i++) itemDescs.add(descArr.optString(i, ""));
            JSONArray mvDescArr = dex.optJSONArray("move_descs");
            if (mvDescArr != null) for (int i = 0; i < mvDescArr.length(); i++) moveDescs.add(mvDescArr.optString(i, ""));
            JSONArray mvArr = dex.optJSONArray("moves");
            if (mvArr != null) {
                for (int i = 0; i < mvArr.length(); i++) {
                    JSONObject m = mvArr.optJSONObject(i);
                    if (m != null) moveById.put(m.optInt("id"), m);
                }
            }
            JSONArray tmArr = dex.optJSONArray("tm_moves");
            if (tmArr != null) {
                for (int i = 0; i < tmArr.length(); i++) {
                    JSONArray row = tmArr.optJSONArray(i);
                    if (row != null && row.length() >= 3) {
                        int itemId = row.optInt(0, 0);
                        int mvId = row.optInt(1, 0);
                        int tmBit = row.optInt(2, -1);
                        if (itemId > 0 && mvId > 0 && tmBit >= 0) {
                            tmItemToMoveId.put(itemId, mvId);
                            tmItemToBit.put(itemId, tmBit);
                        }
                    }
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
        }
        if (sav != null) {
            JSONArray ca = sav.optJSONArray("caught_ids");
            if (ca != null) for (int i = 0; i < ca.length(); i++) caughtSet.add(ca.optInt(i));
            JSONArray sa = sav.optJSONArray("seen_ids");
            if (sa != null) for (int i = 0; i < sa.length(); i++) seenSet.add(sa.optInt(i));
        }
        if (live != null) {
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
        }

        JSONArray party = live != null ? live.optJSONArray("party") : null;
        if (party != null) {
            for (int i = 0; i < party.length(); i++) {
                JSONObject pm = party.optJSONObject(i);
                if (pm != null && !pm.optBoolean("is_egg")) {
                    int sp = pm.optInt("species");
                    if (sp > 0) {
                        caughtSet.add(sp);
                        seenSet.add(sp);
                    }
                }
            }
            if (party.length() > 0) {
                JSONObject first = party.optJSONObject(0);
                if (first != null && first.optInt("species") > 0 && speciesById.get(first.optInt("species")) != null) {
                    dexPanel.selectSpecies(first.optInt("species"), false);
                }
            }
        }

        dexPanel.setData(dex, allSpecies, speciesById, zoneById, preEvosById,
                abilityNames, itemNames, caughtSet, seenSet);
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
                syncRegisteredKeyItemsFromBag(liveBagObj);
            } catch (Exception ignored) {
            }
            updateSubtitle();
            renderTab();
        }, delayMs);
    }

    private void syncRegisteredKeyItemsFromBag(JSONObject bag) {
        if (bag == null || !bag.optBoolean("valid") || !bag.has("select_items")) return;
        JSONArray keyItems = bag.optJSONArray("key_items");
        if (keyItems != null) {
            for (int i = 0; i < keyItems.length(); i++) {
                JSONObject it = keyItems.optJSONObject(i);
                if (it != null) registeredItems.remove(it.optInt("id"));
            }
        }
        JSONArray sel = bag.optJSONArray("select_items");
        if (sel != null) {
            for (int i = 0; i < sel.length(); i++) {
                int sid = sel.optInt(i);
                if (sid > 0) registeredItems.add(sid);
            }
        }
        saveRegisteredItems();
    }

    private void pollBagAsync(int attempt) {
        handler.postDelayed(() -> {
            if (destroyed) return;
            try {
                JSONObject b = new JSONObject(PokeZCompanion.nativeLiveBagJson());
                liveBagObj = b;
                syncRegisteredKeyItemsFromBag(b);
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
                int toastSeq = pc.optInt("last_toast_seq", 0);
                if (pcLastToastSeq < 0) {
                    pcLastToastSeq = toastSeq;
                } else if (toastSeq > pcLastToastSeq) {
                    pcLastToastSeq = toastSeq;
                    String msg = pc.optString("last_toast", "");
                    if (!msg.isEmpty()) {
                        Toast.makeText(activity, msg, Toast.LENGTH_SHORT).show();
                    }
                }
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

    private String moveName(int id) {
        if (id <= 0) return "None";
        JSONObject m = moveById.get(id);
        return m != null ? m.optString("name", "Move #" + id) : ("Move #" + id);
    }

    private String bagItemDisplayName(int id) {
        int mvId = tmItemToMoveId.get(id, 0);
        if (mvId > 0) {
            return itemName(id) + " · " + moveName(mvId);
        }
        return itemName(id);
    }

    private static boolean tmMaskCanLearn(String tmMaskHex, int tmBit) {
        if (tmMaskHex == null || tmBit < 0 || (tmBit >> 3) * 2 + 1 >= tmMaskHex.length()) {
            return false;
        }
        int byteIdx = tmBit >> 3;
        int hi = Character.digit(tmMaskHex.charAt(byteIdx * 2), 16);
        int lo = Character.digit(tmMaskHex.charAt(byteIdx * 2 + 1), 16);
        if (hi < 0 || lo < 0) return false;
        int b = (hi << 4) | lo;
        return (b & (1 << (tmBit & 7))) != 0;
    }

    private String itemName(int id) {
        if (id <= 0) return "None";
        if (id < itemNames.size()) {
            String n = itemNames.get(id);
            if (n != null && !n.isEmpty()) return n;
        }
        return "Item #" + id;
    }

    private String itemDesc(int id) {
        if (id > 0 && id < itemDescs.size()) {
            String d = itemDescs.get(id);
            if (d != null && !d.isEmpty()) return d;
        }
        if (bagPocket == 2) return "A device used for catching wild Pokémon in battle.";
        if (bagPocket == 3) return "Teaches a compatible Pokémon a move or grants Field Move access.";
        if (bagPocket == 4) return "A Berry that can be held by a Pokémon or fed to restore health and status.";
        if (bagPocket == 5) return "An important Key Item kept safely in your Kalos Satchel.";
        if (bagPocket == 1) return "Medicine that restores HP, PP, or cures status conditions.";
        return "A useful item stored in your Kalos Satchel.";
    }

    private static boolean isPokeballId(int id) {
        return (id >= 1 && id <= 16) || (id >= 492 && id <= 500) || id == 576;
    }

    private static boolean isUsableKeyItem(int id) {
        return id == 431 || id == 442 || id == 445 || id == 446 || id == 447
                || id == 450 || id == 465 || id == 471 || id == 713 || id == 714;
    }

    private static int fieldMoveIdForItem(int itemId) {
        switch (itemId) {
            case 420: return 15;  // Cut
            case 421: return 19;  // Fly
            case 422: return 57;  // Surf
            case 423: return 70;  // Strength
            case 424: return 127; // Waterfall
            case 619: return 249; // Rock Smash
            case 356: return 91;  // Dig
            case 398: return 148; // Flash
            default: return 0;
        }
    }

    private String abilityName(int id) {
        if (id > 0 && id < abilityNames.size()) {
            String n = abilityNames.get(id);
            if (n != null && !n.isEmpty()) return n;
        }
        return "Ability #" + id;
    }

    private String buildCompactEvoHint(int speciesId) {
        JSONObject sp = speciesById.get(speciesId);
        if (sp == null) return "";
        StringBuilder sb = new StringBuilder();
        List<PokeZDexPanel.PreEvoEdge> pre = preEvosById.get(speciesId);
        if (pre != null && !pre.isEmpty()) {
            PokeZDexPanel.PreEvoEdge e = pre.get(0);
            sb.append("From ").append(speciesName(e.fromSpecies))
              .append(" (").append(PokeZDexPanel.describeEvolution(e.method, e.arg, itemNames)).append(")");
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
                  .append(" (").append(PokeZDexPanel.describeEvolution(e.optInt("m"), e.optInt("a"), itemNames)).append(")");
            }
        }
        return sb.toString();
    }

    static int[] computeStats6(JSONObject mon, JSONObject spObj) {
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
        return PokeZTheme.hpBarView(activity, hp, hpMax, heightDp);
    }

    private static int minExpForLevel(int growthRate, int level) {
        return PokeZTheme.minExpForLevel(growthRate, level);
    }

    private static float computeExpFraction(int level, int exp, int growthRate) {
        return PokeZTheme.computeExpFraction(level, exp, growthRate);
    }

    private void renderTab() {
        stopInspectorAnim();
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
                dexPanel.renderInto(bodyHost, isWideFold());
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
        PokeZTheme.applyTreeFont(activity, bodyHost);
        PokeZTheme.makeClickablesInteractive(bodyHost);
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

    private static int realPartySlot(JSONObject mon, int fallbackIdx) {
        if (mon == null) return Math.max(0, Math.min(5, fallbackIdx));
        int s = mon.optInt("slot", fallbackIdx + 1) - 1;
        return Math.max(0, Math.min(5, s));
    }

    // =========================================================================
    // SCREEN 03: POKÉMON PARTY (Large 2x3 6-Pill Grid + Clean Inspector — Sheet 1 #04)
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

        // Left: Large 6-Pill 2x3 Party Grid with 3D Idle Models + HP & Blue EXP Bars
        LinearLayout gridPane = new LinearLayout(activity);
        gridPane.setOrientation(LinearLayout.VERTICAL);
        int cols = wide ? 2 : (activity.getResources().getDisplayMetrics().widthPixels >= dp(460) ? 3 : 2);
        int rows = (6 + cols - 1) / cols;
        for (int r = 0; r < rows; r++) {
            LinearLayout row = new LinearLayout(activity);
            row.setOrientation(LinearLayout.HORIZONTAL);
            for (int c = 0; c < cols; c++) {
                int idx = r * cols + c;
                if (idx >= 6) {
                    LinearLayout.LayoutParams elp = new LinearLayout.LayoutParams(0, -1, 1f);
                    if (c > 0) elp.setMarginStart(dp(10));
                    row.addView(new View(activity), elp);
                } else if (idx < party.length()) {
                    JSONObject mon = party.optJSONObject(idx);
                    final JSONObject fMon = mon;
                    final int fIdx = idx;
                    boolean sel = idx == selectedPartyIdx;
                    boolean isSwapSrc = idx == partySwapSourceIdx;
                    boolean isEgg = mon != null && mon.optBoolean("is_egg");
                    int sp = mon != null ? mon.optInt("species") : 0;
                    int form = mon != null ? mon.optInt("form", 0) : 0;
                    int gender = mon != null ? mon.optInt("gender", 2) : 2;
                    int friendship = mon != null ? mon.optInt("friendship", 70) : 70;
                    int hp = mon != null ? mon.optInt("hp") : 0;
                    int hpMax = mon != null ? Math.max(1, mon.optInt("hp_max", 1)) : 1;
                    boolean shiny = mon != null && mon.optBoolean("is_shiny");
                    JSONObject spObj = speciesById.get(sp);
                    int t1 = spObj != null ? spObj.optInt("t1", 0) : 0;
                    int tint = (t1 >= 0 && t1 < TYPE_COLORS.length) ? TYPE_COLORS[t1] : KALOS_BLUE;

                    LinearLayout card = new LinearLayout(activity);
                    card.setOrientation(LinearLayout.HORIZONTAL);
                    card.setGravity(Gravity.CENTER_VERTICAL);
                    card.setPadding(dp(10), dp(10), dp(12), dp(10));
                    card.setMinimumHeight(dp(106));
                    int border = isSwapSrc ? KALOS_GOLD : (sel ? KALOS_CYAN : (hp == 0 && !isEgg ? 0xffef4444 : 0xff476da1));
                    card.setBackground(PokeZTheme.glassPanel(activity,
                            sel ? 0xff386ca4 : 0xff203c66,
                            sel ? 0xff214674 : 0xff142848,
                            border, (sel || isSwapSrc) ? 2 : 1, 14));
                    final int realSlot = realPartySlot(mon, fIdx);
                    card.setOnClickListener(v -> {
                        if (partySwapSourceIdx >= 0 && partySwapSourceIdx != fIdx) {
                            PokeZSfx.playDecide2();
                            int src = partySwapSourceIdx;
                            int srcSlot = realPartySlot(party.optJSONObject(src), src);
                            partySwapSourceIdx = -1;
                            selectedPartyIdx = fIdx;
                            PokeZCompanion.nativeSwapPartySlots(srcSlot, realSlot);
                            Toast.makeText(activity, "Swapping party slots…", Toast.LENGTH_SHORT).show();
                            refreshLiveHudLater(110L);
                        } else {
                            PokeZSfx.playSelect();
                            selectedPartyIdx = fIdx;
                            renderTab();
                        }
                    });

                    // Left: Large 3D Pokémon Idle Model (selected mon gently animates in-card)
                    ImageView modelIv = isEgg
                            ? PokeZSprites.pokemonIconView(activity, 0, 74, tint)
                            : PokeZSprites.pokemonModelView(activity, sp, form, gender == 1, shiny, 82, -22, tint);
                    card.addView(modelIv);
                    if (sel && !isEgg && sp > 0) {
                        int cardPx = Math.max(128, Math.min(200, dp(82)));
                        startModelAnim(modelIv, sp, form, gender == 1, shiny, cardPx, 0);
                    }

                    // Right: Identity + Level/Types + HP Bar + Blue EXP Bar directly underneath
                    LinearLayout infoCol = new LinearLayout(activity);
                    infoCol.setOrientation(LinearLayout.VERTICAL);
                    infoCol.setPadding(dp(10), 0, 0, 0);

                    LinearLayout nameLine = new LinearLayout(activity);
                    nameLine.setGravity(Gravity.CENTER_VERTICAL);
                    String dispName = isEgg ? "Pokémon Egg" : (shiny ? "★ " : "") + speciesName(sp);
                    TextView nTv = txt(dispName, 15.5f, 0xffffffff, true);
                    nTv.setSingleLine(true);
                    nTv.setEllipsize(TextUtils.TruncateAt.END);
                    nameLine.addView(nTv, new LinearLayout.LayoutParams(0, -2, 1f));
                    if (!isEgg && (gender == 0 || gender == 1)) {
                        TextView gTv = txt(gender == 0 ? "♂" : "♀", 15,
                                gender == 0 ? 0xff38bdf8 : 0xfff472b6, true);
                        gTv.setPadding(dp(5), 0, 0, 0);
                        nameLine.addView(gTv);
                    }
                    if (!isEgg && hp == 0) {
                        TextView fnt = badge("FNT", 0xffdc2626);
                        LinearLayout.LayoutParams flp = (LinearLayout.LayoutParams) fnt.getLayoutParams();
                        flp.setMarginStart(dp(5));
                        flp.setMarginEnd(0);
                        nameLine.addView(fnt, flp);
                    }
                    infoCol.addView(nameLine);

                    if (isEgg) {
                        infoCol.addView(txt(mon.optInt("egg_steps") + " steps left", 12, 0xffcbd5e1, false));
                    } else {
                        LinearLayout lvTypeRow = new LinearLayout(activity);
                        lvTypeRow.setGravity(Gravity.CENTER_VERTICAL);
                        lvTypeRow.setPadding(0, dp(4), 0, 0);
                        lvTypeRow.addView(txt("Lv. " + mon.optInt("level"), 12.5f, 0xffbae6fd, true),
                                new LinearLayout.LayoutParams(0, -2, 1f));
                        if (spObj != null) {
                            lvTypeRow.addView(typeBadge(t1));
                            int t2 = spObj.optInt("t2", 255);
                            if (t2 != 255 && t2 != t1) lvTypeRow.addView(typeBadge(t2));
                        }
                        infoCol.addView(lvTypeRow);

                        LinearLayout hpRow = new LinearLayout(activity);
                        hpRow.setGravity(Gravity.CENTER_VERTICAL);
                        hpRow.setPadding(0, dp(6), 0, 0);
                        hpRow.addView(txt("HP", 9.5f, 0xffcbd5e1, true), new LinearLayout.LayoutParams(dp(24), -2));
                        hpRow.addView(makeHpBar(hp, hpMax, 7), new LinearLayout.LayoutParams(0, dp(7), 1f));
                        TextView hpNum = txt(hp + "/" + hpMax, 10.5f, hp == 0 ? 0xfffca5a5 : 0xfff8fafc, true);
                        hpNum.setPadding(dp(7), 0, 0, 0);
                        hpRow.addView(hpNum);
                        infoCol.addView(hpRow);

                        LinearLayout expRow = new LinearLayout(activity);
                        expRow.setGravity(Gravity.CENTER_VERTICAL);
                        expRow.setPadding(0, dp(4), 0, 0);
                        expRow.addView(txt("EXP", 9f, KALOS_CYAN, true), new LinearLayout.LayoutParams(dp(24), -2));
                        int curLv = Math.max(1, mon != null ? mon.optInt("level", 1) : 1);
                        int growth = spObj != null ? spObj.optInt("exp_growth", 0) : 0;
                        float expFrac = computeExpFraction(curLv, mon != null ? mon.optInt("exp") : 0, growth);
                        expRow.addView(PokeZTheme.expBarView(activity, expFrac, 5), new LinearLayout.LayoutParams(0, dp(5), 1f));
                        infoCol.addView(expRow);

                        LinearLayout frRow = new LinearLayout(activity);
                        frRow.setGravity(Gravity.CENTER_VERTICAL);
                        frRow.setPadding(0, dp(4), 0, 0);
                        frRow.addView(txt("♥", 10f, 0xfff472b6, true), new LinearLayout.LayoutParams(dp(24), -2));
                        frRow.addView(PokeZTheme.friendshipBarView(activity, friendship, 5), new LinearLayout.LayoutParams(0, dp(5), 1f));
                        infoCol.addView(frRow);
                    }

                    int held = mon != null ? mon.optInt("held_item") : 0;
                    if (!isEgg && held > 0) {
                        LinearLayout hRow = new LinearLayout(activity);
                        hRow.setGravity(Gravity.CENTER_VERTICAL);
                        hRow.setPadding(0, dp(5), 0, 0);
                        hRow.addView(PokeZSprites.itemIconView(activity, held, 15));
                        TextView hTv = txt(" " + itemName(held), 10, KALOS_GOLD, false);
                        hTv.setSingleLine(true);
                        hTv.setEllipsize(TextUtils.TruncateAt.END);
                        hRow.addView(hTv);
                        infoCol.addView(hRow);
                    }

                    card.addView(infoCol, new LinearLayout.LayoutParams(0, -2, 1f));

                    LinearLayout.LayoutParams clp = new LinearLayout.LayoutParams(0, -1, 1f);
                    if (c > 0) clp.setMarginStart(dp(10));
                    row.addView(card, clp);
                } else {
                    LinearLayout emptyCard = new LinearLayout(activity);
                    emptyCard.setOrientation(LinearLayout.VERTICAL);
                    emptyCard.setGravity(Gravity.CENTER);
                    emptyCard.setMinimumHeight(dp(106));
                    emptyCard.setPadding(dp(10), dp(12), dp(10), dp(12));
                    emptyCard.setBackground(PokeZTheme.recessedSlot(activity, 14));
                    ImageView ball = PokeZTheme.emptyPartyPokeballView(activity, 52);
                    LinearLayout.LayoutParams rlp = (LinearLayout.LayoutParams) ball.getLayoutParams();
                    rlp.bottomMargin = dp(4);
                    emptyCard.addView(ball, rlp);
                    emptyCard.addView(txt("Empty Slot", 12, 0xff64748b, true));

                    LinearLayout.LayoutParams elp = new LinearLayout.LayoutParams(0, -1, 1f);
                    if (c > 0) elp.setMarginStart(dp(10));
                    row.addView(emptyCard, elp);
                }
            }
            LinearLayout.LayoutParams rlp = wide
                    ? new LinearLayout.LayoutParams(-1, 0, 1f)
                    : new LinearLayout.LayoutParams(-1, -2);
            if (r > 0) rlp.topMargin = dp(10);
            gridPane.addView(row, rlp);
        }

        if (wide) {
            outer.addView(gridPane, new LinearLayout.LayoutParams(0, -1, 1.55f));
        } else {
            outer.addView(gridPane, new LinearLayout.LayoutParams(-1, -2));
        }

        // Right/Bottom Live Party Inspector (Sheet 1 #04: Clean Header + Moves + Held Item + Large 2x2 Action Grid)
        JSONObject selMon = party.optJSONObject(selectedPartyIdx);
        LinearLayout detailPane = cardPanel(14);
        detailPane.setPadding(dp(15), dp(14), dp(15), dp(14));
        if (selMon != null) {
            boolean isEgg = selMon.optBoolean("is_egg");
            int sp = selMon.optInt("species");
            int gender = selMon.optInt("gender", 2);
            boolean shiny = selMon.optBoolean("is_shiny");
            int curLv = Math.max(1, selMon.optInt("level", 1));
            JSONObject spObj = speciesById.get(sp);
            int t1 = spObj != null ? spObj.optInt("t1", 0) : 0;

            // Selected Pokémon's Name Header + Types
            LinearLayout hdrRow = new LinearLayout(activity);
            hdrRow.setGravity(Gravity.CENTER_VERTICAL);
            String titleStr = isEgg ? "Pokémon Egg" : ((shiny ? "★ " : "") + speciesName(sp));
            TextView titleTv = txt(titleStr, 18, 0xffffffff, true);
            titleTv.setSingleLine(true);
            titleTv.setEllipsize(TextUtils.TruncateAt.END);
            hdrRow.addView(titleTv);
            if (!isEgg && (gender == 0 || gender == 1)) {
                TextView gTv = txt(gender == 0 ? " ♂" : " ♀", 16,
                        gender == 0 ? 0xff38bdf8 : 0xfff472b6, true);
                hdrRow.addView(gTv);
            }
            hdrRow.addView(new View(activity), new LinearLayout.LayoutParams(dp(6), 1, 1f));
            if (!isEgg && spObj != null) {
                hdrRow.addView(typeBadge(t1));
                int t2 = spObj.optInt("t2", 255);
                if (t2 != 255 && t2 != t1) hdrRow.addView(typeBadge(t2));
            }
            detailPane.addView(hdrRow);

            String subText = isEgg
                    ? selMon.optInt("egg_steps") + " steps remaining"
                    : ("Lv." + curLv
                            + "  ·  " + NATURES[Math.max(0, Math.min(NATURES.length - 1, selMon.optInt("nature", 0)))]
                            + "  ·  " + abilityName(selMon.optInt("ability")));
            TextView subTv = txt(subText, 12, 0xff93c5fd, false);
            subTv.setSingleLine(true);
            subTv.setEllipsize(TextUtils.TruncateAt.END);
            subTv.setPadding(0, dp(2), 0, dp(4));
            detailPane.addView(subTv);

            if (!isEgg) {
                // Spacious 4-Move Stack with HD Type Symbol Icons
                TextView mvHdr = txt("Moves", 13, 0xffcbd5e1, true);
                mvHdr.setPadding(0, dp(10), 0, dp(6));
                detailPane.addView(mvHdr);

                JSONArray moves = selMon.optJSONArray("moves");
                LinearLayout mBox = new LinearLayout(activity);
                mBox.setOrientation(LinearLayout.VERTICAL);
                for (int midx = 0; midx < 4; midx++) {
                    int mvId = (moves != null && midx < moves.length()) ? moves.optInt(midx) : 0;
                    JSONObject mvMeta = mvId > 0 ? moveById.get(mvId) : null;
                    String mName = mvMeta != null ? mvMeta.optString("name", "#" + mvId) : (mvId > 0 ? "#" + mvId : "—");
                    int mType = mvMeta != null ? mvMeta.optInt("t", 0) : 0;
                    int tc = (mvMeta != null && mType >= 0 && mType < TYPE_COLORS.length) ? TYPE_COLORS[mType] : 0xff334155;

                    LinearLayout rowMv = new LinearLayout(activity);
                    rowMv.setOrientation(LinearLayout.HORIZONTAL);
                    rowMv.setGravity(Gravity.CENTER_VERTICAL);
                    rowMv.setMinimumHeight(dp(46));
                    rowMv.setPadding(dp(11), dp(9), dp(12), dp(9));
                    rowMv.setBackground(PokeZTheme.glassPanel(
                            activity,
                            mvId > 0 ? blendArgb(0xff1b2b46, tc, 0.36f) : 0xff101c33,
                            mvId > 0 ? blendArgb(0xff111c30, tc, 0.22f) : 0xff0b1426,
                            tc, 1, 10));

                    if (mvId > 0 && mvMeta != null) {
                        ImageView tIcon = PokeZTheme.typeIconView(activity, mType, 26, tc);
                        LinearLayout.LayoutParams tilp = (LinearLayout.LayoutParams) tIcon.getLayoutParams();
                        tilp.setMarginEnd(dp(10));
                        rowMv.addView(tIcon, tilp);
                    } else {
                        View emptyDot = PokeZTheme.iconView(activity, PokeZTheme.ICON_UNCAUGHT_RING, 20, 0xff334155);
                        LinearLayout.LayoutParams edlp = (LinearLayout.LayoutParams) emptyDot.getLayoutParams();
                        edlp.setMarginEnd(dp(10));
                        rowMv.addView(emptyDot, edlp);
                    }

                    TextView mTv = txt(mName, 14.5f, mvId > 0 ? 0xffffffff : 0xff64748b, true);
                    mTv.setSingleLine(true);
                    mTv.setEllipsize(TextUtils.TruncateAt.END);
                    rowMv.addView(mTv, new LinearLayout.LayoutParams(0, -2, 1f));

                    if (mvMeta != null) {
                        TextView ppTv = txt("PP " + mvMeta.optInt("pp"), 12f, 0xffe2e8f0, true);
                        rowMv.addView(ppTv);
                    }

                    LinearLayout.LayoutParams rmlp = new LinearLayout.LayoutParams(-1, -2);
                    if (midx > 0) rmlp.topMargin = dp(7);
                    mBox.addView(rowMv, rmlp);
                }
                detailPane.addView(mBox);

                // Spacious Held Item Card
                TextView hiHdr = txt("Held Item", 13, 0xffcbd5e1, true);
                hiHdr.setPadding(0, dp(12), 0, dp(6));
                detailPane.addView(hiHdr);

                int heldId = selMon.optInt("held_item");
                LinearLayout heldCard = new LinearLayout(activity);
                heldCard.setOrientation(LinearLayout.HORIZONTAL);
                heldCard.setGravity(Gravity.CENTER_VERTICAL);
                heldCard.setPadding(dp(12), dp(11), dp(12), dp(11));
                heldCard.setBackground(PokeZTheme.glassPanel(activity, 0xff162744, 0xff0d182d,
                        heldId > 0 ? KALOS_GOLD : PokeZTheme.STROKE_SUBTLE, 1, 10));
                heldCard.setOnClickListener(v -> showGiveItemPicker(realPartySlot(selMon, selectedPartyIdx), heldId));
                if (heldId > 0) {
                    ImageView hiIv = PokeZSprites.itemIconView(activity, heldId, 26);
                    LinearLayout.LayoutParams hilp = (LinearLayout.LayoutParams) hiIv.getLayoutParams();
                    hilp.setMarginEnd(dp(10));
                    heldCard.addView(hiIv, hilp);
                }
                heldCard.addView(txt(heldId > 0 ? itemName(heldId) : "None  (Tap to equip)",
                        14, heldId > 0 ? KALOS_GOLD : 0xff64748b, heldId > 0),
                        new LinearLayout.LayoutParams(0, -2, 1f));
                detailPane.addView(heldCard);

                if (wide) {
                    detailPane.addView(new View(activity), new LinearLayout.LayoutParams(1, 0, 1f));
                }

                // Larger 2x2 Action Grid: SUMMARY | SWITCH / GIVE ITEM | VIEW IN DEX
                LinearLayout aRow1 = new LinearLayout(activity);
                aRow1.setPadding(0, dp(12), 0, 0);
                TextView sumBtn = glossBtn("SUMMARY", 0xff3b82f6, 0xff1d4ed8, KALOS_CYAN, () -> {
                    partySummaryMode = true;
                    summarySubTab = 0;
                    renderTab();
                });
                sumBtn.setTextSize(13.5f);
                sumBtn.setPadding(dp(10), dp(13), dp(10), dp(13));
                sumBtn.setMinHeight(dp(48));

                TextView swapBtn = glossBtn(partySwapSourceIdx == selectedPartyIdx ? "TAP SLOT…" : "SWITCH",
                        partySwapSourceIdx == selectedPartyIdx ? 0xfff59e0b : 0xff1e3a8a,
                        partySwapSourceIdx == selectedPartyIdx ? 0xffb45309 : 0xff142654,
                        partySwapSourceIdx == selectedPartyIdx ? KALOS_GOLD : 0xff60a5fa, () -> {
                            partySwapSourceIdx = (partySwapSourceIdx == selectedPartyIdx) ? -1 : selectedPartyIdx;
                            renderTab();
                        });
                swapBtn.setTextSize(13.5f);
                swapBtn.setPadding(dp(10), dp(13), dp(10), dp(13));
                swapBtn.setMinHeight(dp(48));

                aRow1.addView(sumBtn, new LinearLayout.LayoutParams(0, -2, 1f));
                LinearLayout.LayoutParams swlp = new LinearLayout.LayoutParams(0, -2, 1f);
                swlp.setMarginStart(dp(8));
                aRow1.addView(swapBtn, swlp);
                detailPane.addView(aRow1);

                LinearLayout aRow2 = new LinearLayout(activity);
                aRow2.setPadding(0, dp(8), 0, 0);
                TextView itemBtn = glossBtn("GIVE ITEM", 0xfff59e0b, 0xffb45309, KALOS_GOLD,
                        () -> showGiveItemPicker(realPartySlot(selMon, selectedPartyIdx), heldId));
                itemBtn.setTextSize(13.5f);
                itemBtn.setPadding(dp(10), dp(13), dp(10), dp(13));
                itemBtn.setMinHeight(dp(48));

                TextView dexBtn = glossBtn("VIEW IN DEX", 0xff0891b2, 0xff155e75, KALOS_CYAN, () -> {
                    dexPanel.selectSpecies(sp, false);
                    activeTab = 1;
                    styleNavTabs();
                    renderTab();
                });
                dexBtn.setTextSize(13.5f);
                dexBtn.setPadding(dp(10), dp(13), dp(10), dp(13));
                dexBtn.setMinHeight(dp(48));

                aRow2.addView(itemBtn, new LinearLayout.LayoutParams(0, -2, 1f));
                LinearLayout.LayoutParams ilp = new LinearLayout.LayoutParams(0, -2, 1f);
                ilp.setMarginStart(dp(8));
                aRow2.addView(dexBtn, ilp);
                detailPane.addView(aRow2);
            }
        }
        LinearLayout.LayoutParams dplp = wide
                ? new LinearLayout.LayoutParams(0, -1, 1f)
                : new LinearLayout.LayoutParams(-1, -2);
        if (wide) dplp.setMarginStart(dp(12));
        else dplp.topMargin = dp(10);
        outer.addView(detailPane, dplp);
        bodyHost.addView(outer, wide
                ? new LinearLayout.LayoutParams(-1, 0, 1f)
                : new LinearLayout.LayoutParams(-1, -2));
    }

    private void showGiveItemPicker(int partySlot, int curHeldItem) {
        LinearLayout box = new LinearLayout(activity);
        box.setOrientation(LinearLayout.VERTICAL);
        box.setBackground(PokeZTheme.glassPanel(activity, 0xf6132544, 0xfa091426, 0x9938bdf8, 1, 14));
        box.setPadding(dp(16), dp(14), dp(16), dp(14));
        TextView hdrTv = txt("Give or Take Held Item", 16, 0xffffffff, true);
        PokeZTheme.applyTextShadow(activity, hdrTv);
        box.addView(hdrTv);

        ScrollView sc = new ScrollView(activity);
        sc.setVerticalFadingEdgeEnabled(true);
        LinearLayout list = new LinearLayout(activity);
        list.setOrientation(LinearLayout.VERTICAL);
        sc.addView(list);
        LinearLayout.LayoutParams scLp = new LinearLayout.LayoutParams(-1, dp(320));
        scLp.topMargin = dp(10);
        box.addView(sc, scLp);

        final android.app.Dialog picker = new android.app.Dialog(activity);
        picker.requestWindowFeature(Window.FEATURE_NO_TITLE);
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
                row.setPadding(dp(10), dp(8), dp(10), dp(8));
                row.setBackground(PokeZTheme.glossButton(activity, 0xff182e52, 0xff11213d, 0x6638bdf8, 9));
                row.addView(PokeZSprites.itemIconView(activity, id, 28));
                row.addView(txt(" " + itemName(id) + " ×" + qty, 13.5f, 0xffffffff, true),
                        new LinearLayout.LayoutParams(0, -2, 1f));
                row.setOnClickListener(v -> {
                    PokeZCompanion.nativeSetPartyHeldItem(partySlot, id);
                    picker.dismiss();
                    refreshLiveHudLater(120L);
                });
                PokeZTheme.makeInteractive(row);
                LinearLayout.LayoutParams rlp = new LinearLayout.LayoutParams(-1, -2);
                rlp.bottomMargin = dp(6);
                list.addView(row, rlp);
            }
        }
        if (list.getChildCount() == 0) {
            list.addView(txt("Bag pouches still loading — open Bag tab once first.", 13, 0xff94a3b8, false));
        }

        TextView closeBtn = glossBtn("CANCEL", 0xff334155, 0xff1e293b, 0xff64748b, picker::dismiss);
        LinearLayout.LayoutParams clp = new LinearLayout.LayoutParams(-1, -2);
        clp.topMargin = dp(10);
        box.addView(closeBtn, clp);

        picker.setContentView(box);
        Window w = picker.getWindow();
        if (w != null) {
            w.setBackgroundDrawable(new android.graphics.drawable.ColorDrawable(0));
            int dlgW = Math.min(dp(460), Math.round(activity.getResources().getDisplayMetrics().widthPixels * 0.86f));
            w.setLayout(dlgW, ViewGroup.LayoutParams.WRAP_CONTENT);
        }
        picker.show();
        PokeZTheme.animateDialogEnter(box);
    }

    // =========================================================================
    // SCREEN 05/06: POKÉMON SUMMARY (2-Column Unified — 3D Showcase + Stats Hex & Moves)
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

        // Top Navigation Bar: Back to Party | Sub-Tabs | Prev / Next Party Member
        LinearLayout sHdr = new LinearLayout(activity);
        sHdr.setGravity(Gravity.CENTER_VERTICAL);
        sHdr.setPadding(0, 0, 0, dp(8));
        sHdr.addView(pillBtn("◀ Party", 0xff334155, 0xff64748b, () -> {
            partySummaryMode = false;
            renderTab();
        }));

        String[] subTitles = {"Stats & Moves", "Learnset & Info"};
        for (int i = 0; i < subTitles.length; i++) {
            final int si = i;
            boolean sSel = summarySubTab == i;
            TextView sb = glossBtn(subTitles[i],
                    sSel ? KALOS_BLUE : PokeZTheme.BG_CARD_TOP,
                    sSel ? 0xff1d4ed8 : PokeZTheme.BG_CARD_BOT,
                    sSel ? KALOS_CYAN : STROKE_SUB, () -> {
                        summarySubTab = si;
                        renderTab();
                    });
            sb.setPadding(dp(11), dp(6), dp(11), dp(6));
            LinearLayout.LayoutParams slp = new LinearLayout.LayoutParams(-2, -2);
            slp.setMarginStart(dp(6));
            sHdr.addView(sb, slp);
        }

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

        boolean isEgg = mon.optBoolean("is_egg");
        int sp = mon.optInt("species");
        int form = mon.optInt("form", 0);
        int gender = mon.optInt("gender", 2);
        boolean shiny = mon.optBoolean("is_shiny");
        int friendship = mon.optInt("friendship", 70);
        int tid = mon.optInt("tid", 0);
        String otName = mon.optString("ot_name", "");
        int ribbonCount = mon.optInt("ribbon_count", 0);
        JSONObject spObj = speciesById.get(sp);
        int t1 = spObj != null ? spObj.optInt("t1", 0) : 0;
        int tint = (t1 >= 0 && t1 < TYPE_COLORS.length) ? TYPE_COLORS[t1] : KALOS_CYAN;
        int curLv = Math.max(1, mon.optInt("level", 1));
        int curExp = mon.optInt("exp", 0);
        int growth = spObj != null ? spObj.optInt("exp_growth", 0) : 0;

        boolean wide = isWideFold();
        LinearLayout split = new LinearLayout(activity);
        split.setOrientation(wide ? LinearLayout.HORIZONTAL : LinearLayout.VERTICAL);

        // =====================================================================
        // LEFT COLUMN: Luminous Hero Showcase + Nature/OT/ID + Ribbon Case
        // =====================================================================
        LinearLayout left = new LinearLayout(activity);
        left.setOrientation(LinearLayout.VERTICAL);
        left.setPadding(dp(14), dp(12), dp(14), dp(12));
        left.setBackground(PokeZTheme.summaryHeroBackdrop(activity, tint));

        // Top Identity Header + Type Pills
        LinearLayout topHdr = new LinearLayout(activity);
        topHdr.setGravity(Gravity.TOP);

        LinearLayout nameCol = new LinearLayout(activity);
        nameCol.setOrientation(LinearLayout.VERTICAL);
        LinearLayout nameRow = new LinearLayout(activity);
        nameRow.setGravity(Gravity.CENTER_VERTICAL);
        String dispName = isEgg ? "Pokémon Egg" : ((shiny ? "★ " : "") + speciesName(sp));
        TextView nmTv = txt(dispName, 22, 0xffffffff, true);
        nmTv.setSingleLine(true);
        nmTv.setEllipsize(TextUtils.TruncateAt.END);
        nameRow.addView(nmTv);
        if (!isEgg && (gender == 0 || gender == 1)) {
            TextView gTv = txt(gender == 0 ? " ♂" : " ♀", 18,
                    gender == 0 ? 0xff38bdf8 : 0xfff472b6, true);
            nameRow.addView(gTv);
        }
        nameCol.addView(nameRow);
        nameCol.addView(txt(isEgg ? (mon.optInt("egg_steps") + " steps remaining") : ("Lv. " + curLv),
                14.5f, 0xffbae6fd, true));
        topHdr.addView(nameCol, new LinearLayout.LayoutParams(0, -2, 1f));

        if (!isEgg && spObj != null) {
            LinearLayout typesWrap = new LinearLayout(activity);
            typesWrap.setOrientation(LinearLayout.HORIZONTAL);
            typesWrap.setGravity(Gravity.CENTER_VERTICAL);
            typesWrap.addView(richTypePill(t1));
            int t2 = spObj.optInt("t2", 255);
            if (t2 != 255 && t2 != t1) {
                LinearLayout p2 = richTypePill(t2);
                LinearLayout.LayoutParams p2lp = new LinearLayout.LayoutParams(-2, -2);
                p2lp.setMarginStart(dp(6));
                typesWrap.addView(p2, p2lp);
            }
            topHdr.addView(typesWrap);
        }
        left.addView(topHdr);

        // Center Interactive 360° 3D Idle Model Pedestal
        LinearLayout stageBox = new LinearLayout(activity);
        stageBox.setOrientation(LinearLayout.VERTICAL);
        stageBox.setGravity(Gravity.CENTER);
        stageBox.setPadding(dp(8), dp(6), dp(8), dp(6));

        ImageView heroModelIv = isEgg
                ? PokeZSprites.pokemonIconView(activity, 0, 150, tint)
                : PokeZSprites.pokemonModelView(activity, sp, form, gender == 1, shiny, 200, summaryYawDeg, tint);
        stageBox.addView(heroModelIv);

        if (!isEgg && sp > 0) {
            TextView rotHint = txt("↻ Drag horizontally to rotate 3D model", 9.5f, 0xaa93c5fd, false);
            rotHint.setGravity(Gravity.CENTER);
            stageBox.addView(rotHint);

            final float[] downX = {0f};
            final int[] startYaw = {summaryYawDeg};
            stageBox.setOnTouchListener((v, ev) -> {
                switch (ev.getActionMasked()) {
                    case MotionEvent.ACTION_DOWN:
                        downX[0] = ev.getX();
                        startYaw[0] = summaryYawDeg;
                        v.getParent().requestDisallowInterceptTouchEvent(true);
                        return true;
                    case MotionEvent.ACTION_MOVE:
                        int deltaDeg = Math.round((ev.getX() - downX[0]) * 0.65f);
                        summaryYawDeg = ((startYaw[0] + deltaDeg) % 360 + 360) % 360;
                        if (summaryYawDeg > 180) summaryYawDeg -= 360;
                        return true;
                    case MotionEvent.ACTION_UP:
                    case MotionEvent.ACTION_CANCEL:
                        v.getParent().requestDisallowInterceptTouchEvent(false);
                        return true;
                }
                return false;
            });
            int renderPx = Math.max(180, Math.min(240, dp(200)));
            startModelAnim(heroModelIv, sp, form, gender == 1, shiny, renderPx, 1);
        }
        left.addView(stageBox, wide
                ? new LinearLayout.LayoutParams(-1, 0, 1f)
                : new LinearLayout.LayoutParams(-1, -2));

        // Bottom Frosted Info Card: Nature / Ability / OT / ID + EXP + Ribbon Case & Friendship
        LinearLayout infoCard = new LinearLayout(activity);
        infoCard.setOrientation(LinearLayout.HORIZONTAL);
        infoCard.setGravity(Gravity.CENTER_VERTICAL);
        infoCard.setPadding(dp(12), dp(10), dp(12), dp(10));
        infoCard.setBackground(PokeZTheme.glassPanel(activity, 0xdc0d1b33, 0xdc081326, 0x6638bdf8, 1, 12));

        LinearLayout metaCol = new LinearLayout(activity);
        metaCol.setOrientation(LinearLayout.VERTICAL);

        int nat = mon.optInt("nature", 0);
        String natName = (nat >= 0 && nat < NATURES.length) ? NATURES[nat] : "Docile";
        String otDisplay = (otName == null || otName.isEmpty()) ? "Trainer" : otName;
        String idDisplay = tid > 0 ? String.format(Locale.ROOT, "%05d", tid) : "—";

        int plusIdx = nat / 5;
        int minusIdx = nat % 5;
        String[] shortStats = {"Atk", "Def", "Spd", "SpA", "SpD"};
        LinearLayout natRow = new LinearLayout(activity);
        natRow.setGravity(Gravity.CENTER_VERTICAL);
        natRow.addView(txt("Nature: " + natName + "  ", 12.5f, 0xffffffff, true));
        if (nat >= 0 && nat < 25 && plusIdx != minusIdx) {
            natRow.addView(txt("↑" + shortStats[plusIdx], 11.5f, 0xfffb7185, true));
            natRow.addView(txt("  ↓" + shortStats[minusIdx], 11.5f, 0xff38bdf8, true));
        } else {
            natRow.addView(txt("(Neutral)", 11f, 0xff94a3b8, false));
        }
        metaCol.addView(natRow);
        metaCol.addView(txt("Ability: " + abilityName(mon.optInt("ability")), 12.5f, 0xffbae6fd, true));
        metaCol.addView(txt("OT/ID: " + otDisplay + " / " + idDisplay, 12f, 0xffcbd5e1, false));

        int heldId = mon.optInt("held_item");
        LinearLayout heldLine = new LinearLayout(activity);
        heldLine.setGravity(Gravity.CENTER_VERTICAL);
        heldLine.setPadding(0, dp(3), 0, 0);
        heldLine.addView(txt("Held: ", 11f, 0xff94a3b8, false));
        if (heldId > 0) {
            heldLine.addView(PokeZSprites.itemIconView(activity, heldId, 16));
            heldLine.addView(txt(" " + itemName(heldId), 11f, KALOS_GOLD, true));
        } else {
            heldLine.addView(txt("None", 11f, 0xff64748b, false));
        }
        metaCol.addView(heldLine);

        int toNext = curLv >= 100 ? 0 : Math.max(0, minExpForLevel(growth, curLv + 1) - curExp);
        TextView expTxt = txt(curLv >= 100
                ? String.format(Locale.US, "EXP: %,d (MAX)", curExp)
                : String.format(Locale.US, "EXP: %,d  ·  Next: %,d", curExp, toNext),
                10f, 0xff93c5fd, true);
        expTxt.setPadding(0, dp(5), 0, dp(2));
        metaCol.addView(expTxt);
        metaCol.addView(PokeZTheme.expBarView(activity, computeExpFraction(curLv, curExp, growth), 5),
                new LinearLayout.LayoutParams(-1, dp(5)));

        String evoHint = buildCompactEvoHint(sp);
        if (!evoHint.isEmpty()) {
            TextView ev = txt("Evo: " + evoHint, 10f, KALOS_CYAN, true);
            ev.setPadding(0, dp(4), 0, 0);
            metaCol.addView(ev);
        }
        infoCard.addView(metaCol, new LinearLayout.LayoutParams(0, -2, 1.35f));

        // Ribbon Case & Friendship mini-box
        LinearLayout ribbonBox = new LinearLayout(activity);
        ribbonBox.setOrientation(LinearLayout.VERTICAL);
        ribbonBox.setGravity(Gravity.CENTER);
        ribbonBox.setPadding(dp(8), dp(8), dp(8), dp(8));
        ribbonBox.setBackground(PokeZTheme.glassPanel(activity, 0xaa112340, 0xaa081326, 0x557dd3fc, 1, 10));
        ribbonBox.addView(txt("Ribbon Case", 11f, 0xffe2e8f0, true));
        View bow = PokeZTheme.iconView(activity, PokeZTheme.ICON_RIBBON, 34, 0xfff472b6);
        LinearLayout.LayoutParams bowLp = (LinearLayout.LayoutParams) bow.getLayoutParams();
        bowLp.topMargin = dp(4);
        bowLp.bottomMargin = dp(4);
        ribbonBox.addView(bow, bowLp);
        ribbonBox.addView(txt(ribbonCount == 1 ? "1 Ribbon" : (ribbonCount + " Ribbons"), 10.5f, 0xffffffff, true));

        LinearLayout frLine = new LinearLayout(activity);
        frLine.setGravity(Gravity.CENTER_VERTICAL);
        frLine.setPadding(0, dp(5), 0, 0);
        frLine.addView(txt("♥", 9.5f, 0xfff472b6, true), new LinearLayout.LayoutParams(dp(14), -2));
        frLine.addView(PokeZTheme.friendshipBarView(activity, friendship, 5),
                new LinearLayout.LayoutParams(0, dp(5), 1f));
        ribbonBox.addView(frLine, new LinearLayout.LayoutParams(-1, -2));

        LinearLayout.LayoutParams rblp = new LinearLayout.LayoutParams(0, -2, 0.78f);
        rblp.setMarginStart(dp(10));
        infoCard.addView(ribbonBox, rblp);
        left.addView(infoCard);

        // =====================================================================
        // RIGHT COLUMN: Stats Hexagon + Full-Width HD Moves | Learnset
        // =====================================================================
        LinearLayout right = cardPanel(14);
        right.setPadding(dp(15), dp(12), dp(15), dp(12));
        if (summarySubTab == 0) {
            int[] liveStats = computeStats6(mon, spObj);
            int maxS = 40;
            for (int v : liveStats) if (v > maxS) maxS = v;

            PokeZSprites.StatRadarView radar = new PokeZSprites.StatRadarView(activity);
            radar.setStats(liveStats, Math.max(60, maxS + 15), tint, nat);
            radar.setMinimumHeight(dp(230));
            right.addView(radar, wide
                    ? new LinearLayout.LayoutParams(-1, 0, 1f)
                    : new LinearLayout.LayoutParams(-1, dp(245)));

            JSONArray ivs = mon.optJSONArray("ivs");
            JSONArray evs = mon.optJSONArray("evs");
            if (ivs != null && evs != null) {
                TextView ivEvTv = txt(String.format(Locale.ROOT,
                        "IVs: %d / %d / %d / %d / %d / %d    ·    EVs: %d / %d / %d / %d / %d / %d",
                        ivs.optInt(0), ivs.optInt(1), ivs.optInt(2), ivs.optInt(4), ivs.optInt(5), ivs.optInt(3),
                        evs.optInt(0), evs.optInt(1), evs.optInt(2), evs.optInt(4), evs.optInt(5), evs.optInt(3)),
                        10f, 0xff94a3b8, false);
                ivEvTv.setGravity(Gravity.CENTER);
                ivEvTv.setPadding(0, dp(2), 0, dp(8));
                right.addView(ivEvTv);
            }

            // 4 Spacious Move Cards (HD Type Symbols + Name + Category/Power + PP X/X)
            JSONArray moves = mon.optJSONArray("moves");
            LinearLayout mvList = new LinearLayout(activity);
            mvList.setOrientation(LinearLayout.VERTICAL);
            for (int i = 0; i < 4; i++) {
                int mvId = (moves != null && i < moves.length()) ? moves.optInt(i) : 0;
                JSONObject mv = mvId > 0 ? moveById.get(mvId) : null;
                String mvName = mv != null ? mv.optString("name", "#" + mvId) : (mvId > 0 ? "#" + mvId : "—");
                int mt = mv != null ? mv.optInt("t", 0) : 0;
                int cat = mv != null ? mv.optInt("cat", 1) : 1;
                String catStr = cat == 1 ? "PHY" : (cat == 2 ? "SPC" : "STA");
                int mCol = (mv != null && mt >= 0 && mt < TYPE_COLORS.length) ? TYPE_COLORS[mt] : 0xff334155;

                LinearLayout mr = new LinearLayout(activity);
                mr.setGravity(Gravity.CENTER_VERTICAL);
                mr.setMinimumHeight(dp(44));
                mr.setPadding(dp(12), dp(8), dp(14), dp(8));
                mr.setBackground(PokeZTheme.glassPanel(
                        activity,
                        mvId > 0 ? blendArgb(0xff1b2b46, mCol, 0.36f) : 0xff101c33,
                        mvId > 0 ? blendArgb(0xff111c30, mCol, 0.22f) : 0xff0b1426,
                        mCol, 1, 10));

                if (mvId > 0 && mv != null) {
                    ImageView mIcon = PokeZTheme.typeIconView(activity, mt, 26, mCol);
                    LinearLayout.LayoutParams msp = (LinearLayout.LayoutParams) mIcon.getLayoutParams();
                    msp.setMarginEnd(dp(10));
                    mr.addView(mIcon, msp);
                } else {
                    View emptyDot = PokeZTheme.iconView(activity, PokeZTheme.ICON_UNCAUGHT_RING, 20, 0xff334155);
                    LinearLayout.LayoutParams edlp = (LinearLayout.LayoutParams) emptyDot.getLayoutParams();
                    edlp.setMarginEnd(dp(10));
                    mr.addView(emptyDot, edlp);
                }

                TextView mnTv = txt(mvName, 14f, mvId > 0 ? 0xffffffff : 0xff64748b, true);
                mnTv.setSingleLine(true);
                mnTv.setEllipsize(TextUtils.TruncateAt.END);
                mr.addView(mnTv, new LinearLayout.LayoutParams(0, -2, 1f));

                if (mv != null) {
                    int pwr = mv.optInt("pwr");
                    String metaStr = pwr > 0 ? (catStr + " " + pwr) : catStr;
                    TextView metaTv = txt(metaStr, 10.5f, 0xffcbd5e1, false);
                    metaTv.setPadding(0, 0, dp(10), 0);
                    mr.addView(metaTv);

                    int pp = mv.optInt("pp");
                    mr.addView(txt(String.format(Locale.ROOT, "PP %d/%d", pp, pp), 12f, 0xffe2e8f0, true));
                }

                LinearLayout.LayoutParams mlp = new LinearLayout.LayoutParams(-1, -2);
                if (i > 0) mlp.topMargin = dp(7);
                mvList.addView(mr, mlp);
            }
            right.addView(mvList);
        } else {
            int hatch = spObj != null ? spObj.optInt("hatch", 20) : 20;
            int cr = spObj != null ? spObj.optInt("catch_rate", 45) : 45;
            right.addView(txt("Species Info & Level-Up Learnset", 14, KALOS_CYAN, true));
            TextView infoLine = txt(String.format(Locale.ROOT,
                    "Catch Rate: %d · Egg Hatch: %d cycles (%d steps)", cr, hatch, hatch * 256),
                    11, 0xffcbd5e1, false);
            infoLine.setPadding(0, dp(4), 0, dp(8));
            right.addView(infoLine);

            JSONArray learnset = spObj != null ? spObj.optJSONArray("learnset") : null;
            ScrollView lsScroll = new ScrollView(activity);
            LinearLayout lsCol = new LinearLayout(activity);
            lsCol.setOrientation(LinearLayout.VERTICAL);
            if (learnset != null && learnset.length() > 0) {
                for (int i = 0; i < learnset.length(); i++) {
                    JSONArray pair = learnset.optJSONArray(i);
                    if (pair == null || pair.length() < 2) continue;
                    int learnLv = pair.optInt(0);
                    int mvId = pair.optInt(1);
                    JSONObject mv = moveById.get(mvId);
                    String mvName = mv != null ? mv.optString("name", "#" + mvId) : ("#" + mvId);
                    int mt = mv != null ? mv.optInt("t", 0) : 0;
                    int cat = mv != null ? mv.optInt("cat", 1) : 1;
                    int mCol = (mv != null && mt >= 0 && mt < TYPE_COLORS.length) ? TYPE_COLORS[mt] : STROKE_SUB;
                    String catStr = cat == 1 ? "PHY" : (cat == 2 ? "SPC" : "STA");

                    LinearLayout lr = new LinearLayout(activity);
                    lr.setGravity(Gravity.CENTER_VERTICAL);
                    lr.setPadding(dp(8), dp(6), dp(10), dp(6));
                    lr.setBackground(PokeZTheme.glassPanel(activity, PokeZTheme.BG_CARD_TOP, PokeZTheme.BG_CARD_BOT, STROKE_SUB, 1, 8));

                    String lvTxt = learnLv <= 1 ? "Lv.1" : ("Lv." + learnLv);
                    TextView lvBadge = badge(lvTxt, learnLv <= curLv ? CAUGHT_GREEN : KALOS_NAVY);
                    lr.addView(lvBadge);
                    ImageView ltIcon = PokeZTheme.typeIconView(activity, mt, 20, mCol);
                    LinearLayout.LayoutParams ltilp = (LinearLayout.LayoutParams) ltIcon.getLayoutParams();
                    ltilp.setMarginEnd(dp(8));
                    lr.addView(ltIcon, ltilp);
                    TextView mnTv = txt(mvName, 12, 0xffffffff, true);
                    mnTv.setSingleLine(true);
                    mnTv.setEllipsize(TextUtils.TruncateAt.END);
                    lr.addView(mnTv, new LinearLayout.LayoutParams(0, -2, 1f));
                    if (mv != null) {
                        lr.addView(txt(String.format(Locale.ROOT, "%s %d/%d PP %d",
                                catStr, mv.optInt("pwr"), mv.optInt("acc"), mv.optInt("pp")),
                                10, 0xffcbd5e1, false));
                    }
                    LinearLayout.LayoutParams lrp = new LinearLayout.LayoutParams(-1, -2);
                    lrp.bottomMargin = dp(5);
                    lsCol.addView(lr, lrp);
                }
            } else {
                lsCol.addView(txt("No level-up learnset entries.", 12, 0xff94a3b8, false));
            }
            lsScroll.addView(lsCol);
            right.addView(lsScroll, wide
                    ? new LinearLayout.LayoutParams(-1, 0, 1f)
                    : new LinearLayout.LayoutParams(-1, dp(320)));
        }

        if (wide) {
            split.addView(left, new LinearLayout.LayoutParams(0, -1, 0.96f));
            LinearLayout.LayoutParams rlp = new LinearLayout.LayoutParams(0, -1, 1.12f);
            rlp.setMarginStart(dp(12));
            split.addView(right, rlp);
        } else {
            split.addView(left, new LinearLayout.LayoutParams(-1, -2));
            LinearLayout.LayoutParams rlp = new LinearLayout.LayoutParams(-1, -2);
            rlp.topMargin = dp(10);
            split.addView(right, rlp);
        }
        bodyHost.addView(split, wide
                ? new LinearLayout.LayoutParams(-1, 0, 1f)
                : new LinearLayout.LayoutParams(-1, -2));
    }

    // =========================================================================
    // SCREEN 07: BAG & INVENTORY (Joined Satchel Rail + Light 5-Col Grid & Inspector)
    // =========================================================================
    private int countBagItemQty(String jsonKey, int itemId) {
        if (liveBagObj == null || itemId <= 0) return 0;
        JSONArray arr = liveBagObj.optJSONArray(jsonKey);
        if (arr == null) return 0;
        for (int i = 0; i < arr.length(); i++) {
            JSONObject it = arr.optJSONObject(i);
            if (it != null && it.optInt("id") == itemId) return it.optInt("qty");
        }
        return 0;
    }

    private void renderBagScreen05() {
        if (bagPartyActionMode != 0) {
            renderBagPartyTargetPicker();
            return;
        }
        String[] pNames = {"Items", "Medicine", "Poké Balls", "TMs & HMs", "Berries", "Key Items"};
        boolean wide = isWideFold();
        boolean bagReady = liveBagObj != null && liveBagObj.optBoolean("valid");

        if (!wide || !bagReady) {
            HorizontalScrollView pScroll = new HorizontalScrollView(activity);
            pScroll.setHorizontalScrollBarEnabled(false);
            LinearLayout pRow = new LinearLayout(activity);
            for (int i = 0; i < pNames.length; i++) {
                final int pi = i;
                boolean psel = bagPocket == i;
                TextView tb = glossBtn(pNames[i],
                        psel ? KALOS_BLUE : PokeZTheme.BG_CARD_TOP,
                        psel ? 0xff1d4ed8 : PokeZTheme.BG_CARD_BOT,
                        psel ? KALOS_CYAN : PokeZTheme.STROKE_SUBTLE, () -> {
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
        }

        if (!bagReady) {
            LinearLayout c = cardPanel(14);
            c.addView(txt("Live Bag Not Ready", 15, 0xffffffff, true));
            c.addView(txt("Waiting for Bag RAM snapshot… tap Refresh below or open after entering the overworld.", 12, 0xff94a3b8, false));
            TextView refBtn = glossBtn("Refresh Live Bag", KALOS_BLUE, 0xff1d4ed8, KALOS_CYAN, () -> {
                PokeZCompanion.nativeRequestLiveBag();
                pollBagAsync(0);
            });
            LinearLayout.LayoutParams rlp = new LinearLayout.LayoutParams(-2, -2);
            rlp.topMargin = dp(8);
            c.addView(refBtn, rlp);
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
        final int nativePouchCode = bagPocket == 2 ? 0 : (bagPocket >= 3 ? bagPocket - 1 : bagPocket);
        JSONArray rawArr = liveBagObj.optJSONArray(jsonKey);
        if (rawArr != null) {
            for (int i = 0; i < rawArr.length(); i++) {
                JSONObject it = rawArr.optJSONObject(i);
                if (it == null) continue;
                int id = it.optInt("id");
                boolean isBall = isPokeballId(id);
                if (bagPocket == 2 && !isBall) continue;
                if (bagPocket == 0 && isBall) continue;
                shownItems.add(it);
            }
        }
        if (bagSelectedItemId <= 0 && !shownItems.isEmpty()) {
            bagSelectedItemId = shownItems.get(0).optInt("id");
        } else if (!shownItems.isEmpty()) {
            boolean found = false;
            for (JSONObject it : shownItems) {
                if (it.optInt("id") == bagSelectedItemId) {
                    found = true;
                    break;
                }
            }
            if (!found) bagSelectedItemId = shownItems.get(0).optInt("id");
        } else {
            bagSelectedItemId = -1;
        }

        // Unified seamless joined 3-zone container (no separated bordered cards)
        LinearLayout outerFrame = new LinearLayout(activity);
        outerFrame.setOrientation(wide ? LinearLayout.HORIZONTAL : LinearLayout.VERTICAL);
        outerFrame.setBackground(PokeZTheme.glassPanel(activity, 0xff16294a, 0xff0d1b33, 0x5538bdf8, 1, 14));
        outerFrame.setClipToOutline(true);

        // 1. Left Dark Rail: Borderless Satchel on TOP + Elongated Chevron Active Tabs
        if (wide) {
            int[] pIcons = {
                PokeZTheme.ICON_BAG, PokeZTheme.ICON_AMIE, PokeZTheme.ICON_POKEBALL,
                PokeZTheme.ICON_MEGA, PokeZTheme.ICON_FLOWERS, PokeZTheme.ICON_TRAINER_CARD
            };
            LinearLayout side = new LinearLayout(activity);
            side.setOrientation(LinearLayout.VERTICAL);
            side.setPadding(0, dp(10), 0, dp(10));
            side.setBackground(new GradientDrawable(
                    GradientDrawable.Orientation.TOP_BOTTOM,
                    new int[]{0xff1c355c, 0xff112442}));

            LinearLayout satchelWrap = new LinearLayout(activity);
            satchelWrap.setOrientation(LinearLayout.VERTICAL);
            satchelWrap.setGravity(Gravity.CENTER);
            satchelWrap.setPadding(dp(10), dp(12), dp(10), dp(8));
            satchelWrap.addView(PokeZTheme.bagSatchelView(activity, 122));
            side.addView(satchelWrap, new LinearLayout.LayoutParams(-1, -2));

            for (int i = 0; i < pNames.length; i++) {
                final int pi = i;
                boolean psel = bagPocket == i;
                LinearLayout rowTab = new LinearLayout(activity);
                rowTab.setOrientation(LinearLayout.HORIZONTAL);
                rowTab.setGravity(Gravity.CENTER_VERTICAL);
                rowTab.setPadding(dp(11), dp(8), dp(psel ? 18 : 10), dp(8));
                rowTab.setBackground(PokeZTheme.bagPocketTab(activity, psel));
                View pic = PokeZTheme.iconView(activity, pIcons[i], psel ? 18 : 17, psel ? 0xffffffff : 0xff93c5fd);
                LinearLayout.LayoutParams pilp = (LinearLayout.LayoutParams) pic.getLayoutParams();
                pilp.setMarginEnd(dp(8));
                rowTab.addView(pic, pilp);
                TextView pTv = txt(pNames[i], psel ? 13f : 12.5f, psel ? 0xffffffff : 0xffcbd5e1, true);
                pTv.setSingleLine(true);
                pTv.setEllipsize(TextUtils.TruncateAt.END);
                rowTab.addView(pTv, new LinearLayout.LayoutParams(0, -2, 1f));
                rowTab.setOnClickListener(v -> {
                    PokeZSfx.playSelect();
                    bagPocket = pi;
                    bagSelectedItemId = -1;
                    renderTab();
                });
                LinearLayout.LayoutParams tlp = new LinearLayout.LayoutParams(-1, 0, 1f);
                tlp.setMarginStart(dp(psel ? 8 : 10));
                tlp.setMarginEnd(dp(psel ? 0 : 16));
                if (i > 0) tlp.topMargin = dp(5);
                side.addView(rowTab, tlp);
            }

            outerFrame.addView(side, new LinearLayout.LayoutParams(dp(172), -1));
        }

        // 2. Middle Crisp-Light Grid: Pocket Header + Sort + 5-Column Grid (#EEF3F9)
        LinearLayout gridPane = new LinearLayout(activity);
        gridPane.setOrientation(LinearLayout.VERTICAL);
        gridPane.setBackgroundColor(0xffeef3f9);

        LinearLayout gridHdr = new LinearLayout(activity);
        gridHdr.setGravity(Gravity.CENTER_VERTICAL);
        gridHdr.setBackgroundColor(0xffe4ecf5);
        gridHdr.setPadding(dp(12), dp(8), dp(12), dp(8));
        gridHdr.addView(txt(pNames[bagPocket] + " (" + shownItems.size() + ")", 14f, 0xff0f172a, true),
                new LinearLayout.LayoutParams(0, -2, 1f));
        TextView sortBtn = txt("⇅ Sort", 11.5f, 0xff1e293b, true);
        sortBtn.setPadding(dp(10), dp(5), dp(10), dp(5));
        sortBtn.setBackground(PokeZTheme.lightBevelButton(activity, 0xffffffff, 0xffe2eaf4, 0xff94a3b8, 8));
        sortBtn.setOnClickListener(v -> {
            PokeZSfx.playSelect();
            PokeZCompanion.nativeSortBagPouch(nativePouchCode);
            Toast.makeText(activity, "Sorted " + pNames[bagPocket], Toast.LENGTH_SHORT).show();
            pollBagAsync(0);
        });
        gridHdr.addView(sortBtn);
        gridPane.addView(gridHdr);

        View hdrDiv = new View(activity);
        hdrDiv.setBackgroundColor(0xffcbd5e1);
        gridPane.addView(hdrDiv, new LinearLayout.LayoutParams(-1, Math.max(1, dp(1))));

        ScrollView gScroll = new ScrollView(activity);
        gScroll.setFillViewport(true);
        gScroll.setClipToPadding(false);
        gScroll.setPadding(dp(10), dp(10), dp(10), dp(10));
        LinearLayout gridCol = new LinearLayout(activity);
        gridCol.setOrientation(LinearLayout.VERTICAL);
        int cols = wide ? 5 : 4;
        int minRows = wide ? 6 : 4;
        int minCells = cols * minRows;
        int totalCells = Math.max(minCells, ((shownItems.size() + cols - 1) / cols) * cols);
        int totalRows = totalCells / cols;
        boolean stretchRows = (totalRows == minRows);
        int cellH = wide ? dp(90) : dp(84);
        if (shownItems.isEmpty()) {
            TextView emptyTv = txt("This pocket is empty.", 12.5f, 0xff64748b, true);
            emptyTv.setPadding(dp(6), dp(4), dp(6), dp(8));
            gridCol.addView(emptyTv);
        }
        for (int r = 0; r < totalRows; r++) {
            LinearLayout row = new LinearLayout(activity);
            if (r > 0) row.setPadding(0, dp(7), 0, 0);
            for (int c = 0; c < cols; c++) {
                int idx = r * cols + c;
                if (idx < shownItems.size()) {
                    JSONObject it = shownItems.get(idx);
                    final int iid = it.optInt("id");
                    final int iqty = it.optInt("qty");
                    boolean sel = iid == bagSelectedItemId;
                    boolean isReg = registeredItems.contains(iid);

                    FrameLayout cell = new FrameLayout(activity);
                    cell.setMinimumHeight(cellH);
                    cell.setPadding(dp(4), dp(4), dp(4), dp(4));
                    cell.setBackground(PokeZTheme.glassPanel(activity,
                            sel ? 0xffdbeafe : 0xffffffff,
                            sel ? 0xffeff6ff : 0xffeff4fa,
                            sel ? 0xff2563eb : (isReg ? 0xff3b82f6 : 0xffc8d6e5),
                            sel ? 2 : 1, 10));

                    ImageView iconIv = isPokeballId(iid)
                            ? PokeZSprites.pokeballIconView(activity, iid, 54)
                            : PokeZSprites.itemIconView(activity, iid, 54);
                    FrameLayout.LayoutParams icLp = new FrameLayout.LayoutParams(dp(54), dp(54), Gravity.CENTER);
                    cell.addView(iconIv, icLp);

                    if (bagPocket != 5 && bagPocket != 3) {
                        TextView qtyBadge = txt("×" + iqty, 10.5f, 0xffffffff, true);
                        qtyBadge.setPadding(dp(5), dp(1), dp(5), dp(1));
                        qtyBadge.setBackground(boxBg(0xff1e293b, 0, 0, 5));
                        FrameLayout.LayoutParams qLp = new FrameLayout.LayoutParams(-2, -2, Gravity.BOTTOM | Gravity.END);
                        qLp.setMargins(0, 0, dp(3), dp(3));
                        cell.addView(qtyBadge, qLp);
                    } else if (bagPocket == 3) {
                        TextView tmBadge = txt(itemName(iid), 9.5f, 0xffffffff, true);
                        tmBadge.setPadding(dp(5), dp(1), dp(5), dp(1));
                        int mvId = tmItemToMoveId.get(iid, 0);
                        JSONObject mvMeta = mvId > 0 ? moveById.get(mvId) : null;
                        int mvType = mvMeta != null ? mvMeta.optInt("t", -1) : -1;
                        int badgeCol = (mvType >= 0 && mvType < TYPE_COLORS.length) ? TYPE_COLORS[mvType] : 0xff1e293b;
                        tmBadge.setBackground(boxBg(badgeCol, 0, 0, 5));
                        FrameLayout.LayoutParams tLp = new FrameLayout.LayoutParams(-2, -2, Gravity.BOTTOM | Gravity.END);
                        tLp.setMargins(0, 0, dp(3), dp(3));
                        cell.addView(tmBadge, tLp);
                    }
                    if (isReg) {
                        TextView regMark = txt("★", 9.5f, 0xffffffff, true);
                        regMark.setPadding(dp(4), dp(1), dp(4), dp(1));
                        regMark.setBackground(boxBg(0xff2563eb, 0, 0, 5));
                        FrameLayout.LayoutParams rLp = new FrameLayout.LayoutParams(-2, -2, Gravity.TOP | Gravity.END);
                        rLp.setMargins(0, dp(3), dp(3), 0);
                        cell.addView(regMark, rLp);
                    }

                    cell.setOnClickListener(v -> {
                        PokeZSfx.playSelect();
                        bagSelectedItemId = iid;
                        renderTab();
                    });
                    LinearLayout.LayoutParams clp = new LinearLayout.LayoutParams(0, stretchRows ? -1 : cellH, 1f);
                    if (c > 0) clp.setMarginStart(dp(7));
                    row.addView(cell, clp);
                } else {
                    View emptyCell = new View(activity);
                    emptyCell.setMinimumHeight(cellH);
                    emptyCell.setBackground(PokeZTheme.glassPanel(activity,
                            0xffe2eaf4, 0xffe2eaf4, 0xffd1dce8, 1, 10));
                    LinearLayout.LayoutParams elp = new LinearLayout.LayoutParams(0, stretchRows ? -1 : cellH, 1f);
                    if (c > 0) elp.setMarginStart(dp(7));
                    row.addView(emptyCell, elp);
                }
            }
            LinearLayout.LayoutParams rlp = (stretchRows && !shownItems.isEmpty())
                    ? new LinearLayout.LayoutParams(-1, 0, 1f)
                    : new LinearLayout.LayoutParams(-1, stretchRows ? 0 : -2, stretchRows ? 1f : 0f);
            gridCol.addView(row, rlp);
        }
        gScroll.addView(gridCol);
        gridPane.addView(gScroll, wide
                ? new LinearLayout.LayoutParams(-1, 0, 1f)
                : new LinearLayout.LayoutParams(-1, dp(250)));

        // 3. Right Crisp-Light Inspector: Large Showcase + Scaled Typography + Stacked Light Bevel Buttons
        LinearLayout inspector = new LinearLayout(activity);
        inspector.setOrientation(LinearLayout.VERTICAL);
        inspector.setBackgroundColor(0xffe4ecf5);
        inspector.setPadding(dp(16), dp(14), dp(16), dp(14));

        if (bagSelectedItemId > 0) {
            int qty = 0;
            for (JSONObject it : shownItems) if (it.optInt("id") == bagSelectedItemId) { qty = it.optInt("qty"); break; }
            final int selectedId = bagSelectedItemId;
            final boolean isRegistered = registeredItems.contains(selectedId);

            // Top: Bright Pearl-White Showcase (96dp centered icon)
            LinearLayout showcaseBox = new LinearLayout(activity);
            showcaseBox.setGravity(Gravity.CENTER);
            showcaseBox.setPadding(dp(18), dp(18), dp(18), dp(18));
            showcaseBox.setBackground(PokeZTheme.glassPanel(activity, 0xffffffff, 0xfff1f6fc, 0xffcbd5e1, 1, 12));
            ImageView heroItemIv = isPokeballId(selectedId)
                    ? PokeZSprites.pokeballIconView(activity, selectedId, 96)
                    : PokeZSprites.itemIconView(activity, selectedId, 96);
            showcaseBox.addView(heroItemIv);
            inspector.addView(showcaseBox, new LinearLayout.LayoutParams(-1, -2));

            // Middle: Scaled Item Identity & Description (No Target Pokémon strip)
            ScrollView infoScroll = new ScrollView(activity);
            LinearLayout infoCol = new LinearLayout(activity);
            infoCol.setOrientation(LinearLayout.VERTICAL);
            infoCol.setPadding(0, dp(12), 0, dp(8));

            LinearLayout nameHdr = new LinearLayout(activity);
            nameHdr.setGravity(Gravity.CENTER_VERTICAL);
            TextView itemNmTv = txt(bagItemDisplayName(selectedId), 21f, 0xff0f172a, true);
            itemNmTv.setSingleLine(true);
            itemNmTv.setEllipsize(TextUtils.TruncateAt.END);
            nameHdr.addView(itemNmTv, new LinearLayout.LayoutParams(0, -2, 1f));
            if (isRegistered) {
                nameHdr.addView(badge("★ REGISTERED", 0xff2563eb));
            }
            infoCol.addView(nameHdr);
            TextView subQtyTv = txt(pNames[bagPocket] + (bagPocket == 5 ? " · Key Item"
                    : (bagPocket == 3 ? " · Unlimited Use" : (" · Owned ×" + qty))),
                    13.5f, 0xff1d4ed8, true);
            subQtyTv.setPadding(0, dp(2), 0, 0);
            infoCol.addView(subQtyTv);

            if (bagPocket == 3) {
                int mvId = tmItemToMoveId.get(selectedId, 0);
                JSONObject mvMeta = mvId > 0 ? moveById.get(mvId) : null;
                if (mvMeta != null) {
                    int mvT = mvMeta.optInt("t", 0);
                    int mvCat = mvMeta.optInt("cat", 1);
                    int pwr = mvMeta.optInt("pwr", 0);
                    int acc = mvMeta.optInt("acc", 0);
                    int pp = mvMeta.optInt("pp", 0);
                    LinearLayout mvStrip = new LinearLayout(activity);
                    mvStrip.setGravity(Gravity.CENTER_VERTICAL);
                    mvStrip.setPadding(0, dp(8), 0, 0);
                    mvStrip.addView(typeBadge(mvT));
                    mvStrip.addView(badge(mvCat == 0 ? "STA" : (mvCat == 2 ? "SPC" : "PHY"), 0xff334155));
                    String statStr = "PWR " + (pwr > 0 ? pwr : "—")
                            + " · ACC " + (acc > 0 ? (acc + "%") : "—")
                            + " · PP " + pp;
                    mvStrip.addView(txt(" " + statStr, 12f, 0xff334155, true));
                    infoCol.addView(mvStrip);
                }
            }

            TextView descTv = txt(itemDesc(selectedId), 15f, 0xff334155, false);
            descTv.setLineSpacing(dp(4), 1.0f);
            descTv.setPadding(0, dp(10), 0, 0);
            infoCol.addView(descTv);

            infoScroll.addView(infoCol);
            inspector.addView(infoScroll, wide
                    ? new LinearLayout.LayoutParams(-1, 0, 1f)
                    : new LinearLayout.LayoutParams(-1, -2));

            // Bottom: 3 Tall Concept-Art Silver-White Beveled Gen 6 Buttons
            LinearLayout actionStack = new LinearLayout(activity);
            actionStack.setOrientation(LinearLayout.VERTICAL);
            actionStack.setPadding(0, dp(8), 0, 0);

            TextView useBtn = txt(bagPocket == 3 ? "TEACH" : "USE", 14f, 0xff0f172a, true);
            useBtn.setGravity(Gravity.CENTER);
            useBtn.setMinimumHeight(dp(46));
            useBtn.setBackground(PokeZTheme.lightBevelButton(activity, 0xffffffff, 0xffe2eaf4, 0xff94a3b8, 10));
            useBtn.setOnClickListener(v -> {
                boolean isRepel = (selectedId == 79 || selectedId == 76 || selectedId == 77);
                if (isRepel) {
                    PokeZSfx.playDecide2();
                    PokeZCompanion.nativeUseBagItem(nativePouchCode, selectedId, 0);
                    Toast.makeText(activity, "Applied " + itemName(selectedId), Toast.LENGTH_SHORT).show();
                    refreshLiveHudLater(120L);
                    pollBagAsync(0);
                } else if (bagPocket == 0 || bagPocket == 1 || bagPocket == 4) {
                    PokeZSfx.playDecide();
                    bagPartyActionMode = 1;
                    bagActionItemId = selectedId;
                    bagActionPouchCode = nativePouchCode;
                    renderTab();
                } else if (bagPocket == 2) {
                    if (liveBagObj.optBoolean("in_battle")) {
                        PokeZSfx.playDecide();
                        PokeZCompanion.nativeQuickThrowBall(selectedId);
                        if (dialog != null) dialog.dismiss();
                    } else {
                        PokeZSfx.playBeep();
                        Toast.makeText(activity, "Throw Poké Balls in wild battles — tap REGISTER to set as default", Toast.LENGTH_SHORT).show();
                    }
                } else if (bagPocket == 3) {
                    if (liveBagObj != null && liveBagObj.optBoolean("in_battle")) {
                        PokeZSfx.playBeep();
                        Toast.makeText(activity, "Cannot teach TMs/HMs during battle", Toast.LENGTH_SHORT).show();
                    } else if (tmItemToMoveId.get(selectedId, 0) > 0) {
                        PokeZSfx.playDecide();
                        bagPartyActionMode = 3;
                        bagActionItemId = selectedId;
                        bagActionPouchCode = nativePouchCode;
                        renderTab();
                    } else {
                        PokeZSfx.playBeep();
                        Toast.makeText(activity, itemName(selectedId) + " is not a teachable TM or HM", Toast.LENGTH_SHORT).show();
                    }
                } else {
                    if (selectedId == 442) {
                        PokeZSfx.playDecide();
                        dismissWithoutCallback();
                        callbacks.onClassic3dsAction(52);
                    } else if (isUsableKeyItem(selectedId)) {
                        PokeZSfx.playDecide();
                        PokeZCompanion.nativeUseKeyItem(selectedId);
                        dismissWithoutCallback();
                        callbacks.onClassic3dsAction(0);
                    } else {
                        PokeZSfx.playBeep();
                        Toast.makeText(activity, itemName(selectedId) + " is active in your Satchel", Toast.LENGTH_SHORT).show();
                    }
                }
            });
            actionStack.addView(useBtn, new LinearLayout.LayoutParams(-1, -2));

            boolean canHold = (bagPocket == 0 || bagPocket == 1 || bagPocket == 2 || bagPocket == 4);
            TextView giveBtn = txt("GIVE", 14f, canHold ? 0xff0f172a : 0xff94a3b8, true);
            giveBtn.setGravity(Gravity.CENTER);
            giveBtn.setMinimumHeight(dp(46));
            giveBtn.setBackground(PokeZTheme.lightBevelButton(activity,
                    canHold ? 0xffffffff : 0xfff1f5f9,
                    canHold ? 0xffe2eaf4 : 0xffe2e8f0,
                    canHold ? 0xff94a3b8 : 0xffcbd5e1, 10));
            giveBtn.setOnClickListener(v -> {
                if (canHold) {
                    PokeZSfx.playDecide();
                    bagPartyActionMode = 2;
                    bagActionItemId = selectedId;
                    bagActionPouchCode = nativePouchCode;
                    renderTab();
                } else {
                    PokeZSfx.playBeep();
                    Toast.makeText(activity, "Key Items and TMs/HMs cannot be held", Toast.LENGTH_SHORT).show();
                }
            });
            LinearLayout.LayoutParams gblp = new LinearLayout.LayoutParams(-1, -2);
            gblp.topMargin = dp(7);
            actionStack.addView(giveBtn, gblp);

            TextView regBtn = txt(isRegistered ? "UNREGISTER" : "REGISTER", 14f,
                    isRegistered ? 0xff1e3a8a : 0xff0f172a, true);
            regBtn.setGravity(Gravity.CENTER);
            regBtn.setMinimumHeight(dp(46));
            regBtn.setBackground(PokeZTheme.lightBevelButton(activity,
                    isRegistered ? 0xffeff6ff : 0xffffffff,
                    isRegistered ? 0xffdbeafe : 0xffe2eaf4,
                    isRegistered ? 0xff3b82f6 : 0xff94a3b8, 10));
            regBtn.setOnClickListener(v -> {
                PokeZSfx.playDecide2();
                if (bagPocket == 5) {
                    if (isRegistered) {
                        registeredItems.remove(selectedId);
                        PokeZCompanion.nativeSetKeyItemRegistered(selectedId, false);
                        Toast.makeText(activity, "Unregistered " + itemName(selectedId) + " from Y", Toast.LENGTH_SHORT).show();
                        pollBagAsync(0);
                    } else {
                        registeredItems.add(selectedId);
                        PokeZCompanion.nativeSetKeyItemRegistered(selectedId, true);
                        Toast.makeText(activity, "Registered " + itemName(selectedId) + " to Y button", Toast.LENGTH_SHORT).show();
                        pollBagAsync(0);
                    }
                } else if (isRegistered) {
                    registeredItems.remove(selectedId);
                    Toast.makeText(activity, "Unregistered " + itemName(selectedId), Toast.LENGTH_SHORT).show();
                } else {
                    registeredItems.add(selectedId);
                    PokeZCompanion.nativePinBagItem(nativePouchCode, selectedId);
                    Toast.makeText(activity, "Registered " + itemName(selectedId), Toast.LENGTH_SHORT).show();
                    pollBagAsync(0);
                }
                saveRegisteredItems();
                renderTab();
            });
            LinearLayout.LayoutParams rblp = new LinearLayout.LayoutParams(-1, -2);
            rblp.topMargin = dp(7);
            actionStack.addView(regBtn, rblp);

            inspector.addView(actionStack);
        } else {
            inspector.addView(txt("Select an item to inspect.", 14f, 0xff64748b, false));
        }

        if (wide) {
            outerFrame.addView(gridPane, new LinearLayout.LayoutParams(0, -1, 1.42f));
            View inspDiv = new View(activity);
            inspDiv.setBackgroundColor(0xffcbd5e1);
            outerFrame.addView(inspDiv, new LinearLayout.LayoutParams(Math.max(1, dp(1)), -1));
            outerFrame.addView(inspector, new LinearLayout.LayoutParams(0, -1, 0.98f));
        } else {
            outerFrame.addView(gridPane, new LinearLayout.LayoutParams(-1, -2));
            View inspDiv = new View(activity);
            inspDiv.setBackgroundColor(0xffcbd5e1);
            outerFrame.addView(inspDiv, new LinearLayout.LayoutParams(-1, Math.max(1, dp(1))));
            outerFrame.addView(inspector, new LinearLayout.LayoutParams(-1, -2));
        }
        bodyHost.addView(outerFrame, wide
                ? new LinearLayout.LayoutParams(-1, 0, 1f)
                : new LinearLayout.LayoutParams(-1, -2));
    }

    private static boolean isHmMoveId(int mvId) {
        return mvId == 15 || mvId == 19 || mvId == 57 || mvId == 70 || mvId == 127;
    }

    private LinearLayout buildMoveDetailCard(int mvId, String labelTag) {
        JSONObject mvMeta = mvId > 0 ? moveById.get(mvId) : null;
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
        String mvDesc = (mvId > 0 && mvId < moveDescs.size()) ? moveDescs.get(mvId) : null;
        if (mvDesc != null && !mvDesc.isEmpty()) {
            TextView dTv = txt(mvDesc, 11f, 0xffcbd5e1, false);
            dTv.setPadding(0, dp(5), 0, 0);
            card.addView(dTv);
        }
        return card;
    }

    private void dismissTmMoveForgetOverlay() {
        Dialog prev = tmMoveForgetDialog;
        tmMoveForgetDialog = null;
        if (prev != null) {
            try {
                if (prev.isShowing()) prev.dismiss();
            } catch (Exception ignored) {
            }
        }
    }

    /** Full-screen combat/level-up style 5-move replacement screen for Bag TM/HM teaching. */
    private void showTmMoveForgetOverlay(
            final JSONObject mon,
            final int partySlot,
            final int itemId,
            final int newMvId,
            final int selectedSlot) {
        if (destroyed || activity.isFinishing() || activity.isDestroyed() || mon == null) return;
        final int selIdx = Math.max(0, Math.min(3, selectedSlot));
        final JSONArray mvs = mon.optJSONArray("moves");

        LinearLayout root = new LinearLayout(activity);
        root.setOrientation(LinearLayout.VERTICAL);
        root.setBackground(PokeZTheme.glassPanel(activity, 0xff0d1b33, 0xff060d1b, 0xff38bdf8, 1, 0));
        root.setPadding(dp(16), dp(12), dp(16), dp(14));

        // Top Header
        LinearLayout hdr = new LinearLayout(activity);
        hdr.setOrientation(LinearLayout.HORIZONTAL);
        hdr.setGravity(Gravity.CENTER_VERTICAL);
        hdr.addView(txt("TM / HM TEACHING  ·  Forget a move to learn " + moveName(newMvId) + "?",
                15f, 0xffffffff, true),
                new LinearLayout.LayoutParams(0, -2, 1f));
        TextView cancelTop = txt("Don't Learn  (B)", 12.5f, 0xffffffff, true);
        cancelTop.setPadding(dp(14), dp(7), dp(14), dp(7));
        cancelTop.setBackground(PokeZTheme.battleGlossCmd(activity, 0xff3b82f6, 0xff1d4ed8, 0xff1e3a8a, 0xff93c5fd, 9));
        cancelTop.setOnClickListener(v -> {
            PokeZSfx.playCancel();
            dismissTmMoveForgetOverlay();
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

        final int sp = mon.optInt("species");
        int form = mon.optInt("form", 0);
        boolean shiny = mon.optBoolean("is_shiny");
        int lvl = mon.optInt("level", 1);
        int gender = mon.optInt("gender", 2);
        JSONObject spObj = speciesById.get(sp);
        int t1 = spObj != null ? spObj.optInt("t1", 0) : 0;
        int t2 = spObj != null ? spObj.optInt("t2", 255) : 255;
        int monTypeColor = (t1 >= 0 && t1 < TYPE_COLORS.length) ? TYPE_COLORS[t1] : KALOS_BLUE;
        String monName = (shiny ? "★ " : "") + speciesName(sp);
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

        LinearLayout newCard = buildMoveDetailCard(newMvId, "NEW MOVE");
        LinearLayout.LayoutParams nclp = new LinearLayout.LayoutParams(-1, -2);
        nclp.topMargin = dp(10);
        leftCol.addView(newCard, nclp);

        leftCol.addView(new View(activity), new LinearLayout.LayoutParams(dp(1), 0, 1f));

        String newMvName = moveName(newMvId);
        int selMvId = (mvs != null && selIdx < mvs.length()) ? mvs.optInt(selIdx, 0) : 0;
        String selMvName = selMvId > 0 ? moveName(selMvId) : ("Slot " + (selIdx + 1));

        TextView confirmBtn = txt("FORGET " + selMvName + " & LEARN " + newMvName + "  (A)",
                14f, 0xffffffff, true);
        confirmBtn.setGravity(Gravity.CENTER);
        confirmBtn.setPadding(dp(12), dp(13), dp(12), dp(13));
        confirmBtn.setBackground(PokeZTheme.battleGlossCmd(activity, 0xff22c55e, 0xff15803d, 0xff14532d, 0xff86efac, 10));
        confirmBtn.setOnClickListener(v -> {
            PokeZSfx.playDecide2();
            dismissTmMoveForgetOverlay();
            PokeZCompanion.nativeTeachTmHm(partySlot, itemId, selIdx);
            Toast.makeText(activity, "Teaching " + newMvName + " to " + speciesName(sp) + "…", Toast.LENGTH_SHORT).show();
            refreshLiveHudLater(140L);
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

        for (int m = 0; m < 4; m++) {
            final int slotIdx = m;
            int mvId = (mvs != null && m < mvs.length()) ? mvs.optInt(m, 0) : 0;
            JSONObject mvMeta = mvId > 0 ? moveById.get(mvId) : null;
            int mvType = mvMeta != null ? mvMeta.optInt("t", 0) : 0;
            int mvCat = mvMeta != null ? mvMeta.optInt("cat", 1) : 1;
            int pwr = mvMeta != null ? mvMeta.optInt("pwr", 0) : 0;
            int acc = mvMeta != null ? mvMeta.optInt("acc", 0) : 0;
            int maxPp = mvMeta != null ? mvMeta.optInt("pp", 0) : 0;
            int tCol = (mvType >= 0 && mvType < TYPE_COLORS.length) ? TYPE_COLORS[mvType] : KALOS_BLUE;
            String tShort = (mvType >= 0 && mvType < TYPE_SHORT.length) ? TYPE_SHORT[mvType] : "---";
            String catName = mvCat == 0 ? "Status" : (mvCat == 2 ? "Special" : "Physical");
            String mName = mvId > 0 ? moveName(mvId) : ("Move Slot " + (m + 1));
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
                if (selIdx == slotIdx) {
                    PokeZSfx.playDecide2();
                    dismissTmMoveForgetOverlay();
                    PokeZCompanion.nativeTeachTmHm(partySlot, itemId, slotIdx);
                    Toast.makeText(activity, "Teaching " + newMvName + " to " + speciesName(sp) + "…", Toast.LENGTH_SHORT).show();
                    refreshLiveHudLater(140L);
                } else {
                    PokeZSfx.playSelect();
                    showTmMoveForgetOverlay(mon, partySlot, itemId, newMvId, slotIdx);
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
                            + "  ·  PP " + (maxPp > 0 ? (maxPp + "/" + maxPp) : "—"),
                    12f, 0xffe2e8f0, true),
                    new LinearLayout.LayoutParams(0, -2, 1f));
            if (isSel) {
                subR.addView(txt("Tap again to confirm", 11f, 0xfffde047, true));
            }
            mc.addView(subR);

            String mDesc = (mvId > 0 && mvId < moveDescs.size()) ? moveDescs.get(mvId) : null;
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

        dismissTmMoveForgetOverlay();
        Dialog d = PokeZTheme.createFullscreenDialog(activity, root, 0xee070f1d);
        d.setCancelable(true);
        d.setOnKeyListener((dlg, code, ev) -> {
            if (ev.getAction() == KeyEvent.ACTION_UP
                    && (code == KeyEvent.KEYCODE_BUTTON_B
                    || code == KeyEvent.KEYCODE_BACK)) {
                PokeZSfx.playCancel();
                dismissTmMoveForgetOverlay();
                return true;
            }
            return false;
        });
        d.show();
        tmMoveForgetDialog = d;
    }

    private void renderBagPartyTargetPicker() {
        boolean wide = isWideFold();
        String jsonKey = bagActionPouchCode == 0 ? "items"
                : bagActionPouchCode == 1 ? "medicine"
                : bagActionPouchCode == 2 ? "tmhm"
                : bagActionPouchCode == 3 ? "berries" : "key_items";
        int curQty = countBagItemQty(jsonKey, bagActionItemId);

        LinearLayout hdrBar = cardPanel(10);
        LinearLayout.LayoutParams hlp = new LinearLayout.LayoutParams(-1, -2);
        hlp.bottomMargin = dp(10);
        LinearLayout hdrRow = new LinearLayout(activity);
        hdrRow.setGravity(Gravity.CENTER_VERTICAL);

        TextView backBtn = pillBtn("← Back to Bag", 0xff1e293b, STROKE_SUB, () -> {
            bagPartyActionMode = 0;
            renderTab();
        });
        backBtn.setTextSize(12);
        hdrRow.addView(backBtn);

        ImageView itIc = isPokeballId(bagActionItemId)
                ? PokeZSprites.pokeballIconView(activity, bagActionItemId, 32)
                : PokeZSprites.itemIconView(activity, bagActionItemId, 32);
        LinearLayout.LayoutParams ilp = new LinearLayout.LayoutParams(dp(32), dp(32));
        ilp.setMarginStart(dp(10));
        ilp.setMarginEnd(dp(8));
        hdrRow.addView(itIc, ilp);

        String titleStr = bagPartyActionMode == 1
                ? String.format(Locale.ROOT, "Use %s (×%d) — Tap a Pokémon", itemName(bagActionItemId), curQty)
                : (bagPartyActionMode == 3
                ? String.format(Locale.ROOT, "Teach %s — Tap a Pokémon", bagItemDisplayName(bagActionItemId))
                : String.format(Locale.ROOT, "Give %s to hold — Tap a Pokémon", itemName(bagActionItemId)));
        final int teachMoveId = bagPartyActionMode == 3 ? tmItemToMoveId.get(bagActionItemId, 0) : 0;
        final int teachTmBit = bagPartyActionMode == 3 ? tmItemToBit.get(bagActionItemId, -1) : -1;
        TextView hdrTitle = txt(titleStr, 15.5f, 0xffffffff, true);
        hdrTitle.setSingleLine(true);
        hdrTitle.setEllipsize(TextUtils.TruncateAt.END);
        hdrRow.addView(hdrTitle, new LinearLayout.LayoutParams(0, -2, 1f));

        TextView cancelPill = pillBtn("B: Cancel", 0xff1e293b, STROKE_SUB, () -> {
            bagPartyActionMode = 0;
            renderTab();
        });
        hdrRow.addView(cancelPill);
        hdrBar.addView(hdrRow);
        bodyHost.addView(hdrBar, hlp);

        JSONArray party = liveHudObj != null ? liveHudObj.optJSONArray("party") : null;
        if (party == null || party.length() == 0) {
            LinearLayout c = cardPanel(14);
            c.addView(txt("No Active Party Loaded Yet", 15, 0xffffffff, true));
            c.addView(txt("Enter the overworld or load a save file to select a Pokémon.", 12, 0xff94a3b8, false));
            bodyHost.addView(c);
            return;
        }

        LinearLayout gridPane = new LinearLayout(activity);
        gridPane.setOrientation(LinearLayout.VERTICAL);
        int cols = wide ? 2 : (activity.getResources().getDisplayMetrics().widthPixels >= dp(460) ? 3 : 2);
        int rows = (6 + cols - 1) / cols;
        for (int r = 0; r < rows; r++) {
            LinearLayout row = new LinearLayout(activity);
            row.setOrientation(LinearLayout.HORIZONTAL);
            for (int c = 0; c < cols; c++) {
                int idx = r * cols + c;
                if (idx >= 6) {
                    LinearLayout.LayoutParams elp = new LinearLayout.LayoutParams(0, -1, 1f);
                    if (c > 0) elp.setMarginStart(dp(10));
                    row.addView(new View(activity), elp);
                } else if (idx < party.length()) {
                    JSONObject mon = party.optJSONObject(idx);
                    final JSONObject fMon = mon;
                    final int fIdx = idx;
                    boolean isEgg = mon != null && mon.optBoolean("is_egg");
                    int sp = mon != null ? mon.optInt("species") : 0;
                    int form = mon != null ? mon.optInt("form", 0) : 0;
                    int gender = mon != null ? mon.optInt("gender", 2) : 2;
                    int friendship = mon != null ? mon.optInt("friendship", 70) : 70;
                    int hp = mon != null ? mon.optInt("hp") : 0;
                    int hpMax = mon != null ? Math.max(1, mon.optInt("hp_max", 1)) : 1;
                    boolean shiny = mon != null && mon.optBoolean("is_shiny");
                    JSONObject spObj = speciesById.get(sp);
                    int t1 = spObj != null ? spObj.optInt("t1", 0) : 0;
                    int tint = (t1 >= 0 && t1 < TYPE_COLORS.length) ? TYPE_COLORS[t1] : KALOS_BLUE;

                    final JSONArray monMoves = mon != null ? mon.optJSONArray("moves") : null;
                    boolean monLearned = false;
                    int validMoveCount = 0;
                    if (!isEgg && monMoves != null) {
                        for (int mIdx = 0; mIdx < Math.min(4, monMoves.length()); mIdx++) {
                            int mid = monMoves.optInt(mIdx, 0);
                            if (mid > 0) {
                                validMoveCount++;
                                if (mid == teachMoveId && teachMoveId > 0) {
                                    monLearned = true;
                                }
                            }
                        }
                    }
                    final boolean monCanLearn = !isEgg
                            && bagPartyActionMode == 3
                            && spObj != null
                            && teachTmBit >= 0
                            && tmMaskCanLearn(spObj.optString("tm_mask", ""), teachTmBit);
                    final boolean fLearned = monLearned;
                    final int fMoveCount = validMoveCount;

                    LinearLayout card = new LinearLayout(activity);
                    card.setOrientation(LinearLayout.HORIZONTAL);
                    card.setGravity(Gravity.CENTER_VERTICAL);
                    card.setPadding(dp(10), dp(10), dp(12), dp(10));
                    card.setMinimumHeight(dp(106));
                    int border = isEgg ? 0xff334155
                            : (bagPartyActionMode == 3
                                    ? (fLearned ? 0xff3b82f6 : (monCanLearn ? 0xff22c55e : 0xff334155))
                                    : (hp == 0 ? 0xffef4444 : KALOS_CYAN));
                    boolean dimCard = isEgg || (bagPartyActionMode == 3 && !monCanLearn && !fLearned);
                    card.setBackground(PokeZTheme.glassPanel(activity,
                            dimCard ? 0xff162640 : 0xff264c80,
                            dimCard ? 0xff0d182b : 0xff162d52,
                            border, dimCard ? 1 : 2, 14));
                    final int realBagSlot = realPartySlot(mon, fIdx);
                    card.setOnClickListener(v -> {
                        if (isEgg) {
                            PokeZSfx.playBeep();
                            Toast.makeText(activity, "Eggs cannot be selected for this action", Toast.LENGTH_SHORT).show();
                            return;
                        }
                        if (bagPartyActionMode == 1) {
                            PokeZCompanion.nativeUseBagItem(bagActionPouchCode, bagActionItemId, realBagSlot);
                            Toast.makeText(activity, "Using " + itemName(bagActionItemId) + " on " + speciesName(sp), Toast.LENGTH_SHORT).show();
                            if (curQty <= 1) {
                                bagPartyActionMode = 0;
                            }
                            refreshLiveHudLater(120L);
                        } else if (bagPartyActionMode == 3) {
                            if (fLearned) {
                                PokeZSfx.playBeep();
                                Toast.makeText(activity, speciesName(sp) + " already knows " + moveName(teachMoveId), Toast.LENGTH_SHORT).show();
                                return;
                            }
                            if (!monCanLearn) {
                                PokeZSfx.playBeep();
                                Toast.makeText(activity, speciesName(sp) + " cannot learn " + moveName(teachMoveId), Toast.LENGTH_SHORT).show();
                                return;
                            }
                            if (fMoveCount < 4) {
                                PokeZSfx.playDecide2();
                                PokeZCompanion.nativeTeachTmHm(realBagSlot, bagActionItemId, -1);
                                Toast.makeText(activity, "Teaching " + moveName(teachMoveId) + " to " + speciesName(sp) + "…", Toast.LENGTH_SHORT).show();
                                refreshLiveHudLater(140L);
                            } else {
                                PokeZSfx.playSelect();
                                showTmMoveForgetOverlay(fMon, realBagSlot, bagActionItemId, teachMoveId, 0);
                            }
                        } else {
                            PokeZCompanion.nativeSetPartyHeldItem(realBagSlot, bagActionItemId);
                            Toast.makeText(activity, "Gave " + itemName(bagActionItemId) + " to " + speciesName(sp), Toast.LENGTH_SHORT).show();
                            bagPartyActionMode = 0;
                            refreshLiveHudLater(120L);
                        }
                    });

                    ImageView modelIv = isEgg
                            ? PokeZSprites.pokemonIconView(activity, 0, 74, tint)
                            : PokeZSprites.pokemonModelView(activity, sp, form, gender == 1, shiny, 82, -22, tint);
                    card.addView(modelIv);

                    LinearLayout infoCol = new LinearLayout(activity);
                    infoCol.setOrientation(LinearLayout.VERTICAL);
                    infoCol.setPadding(dp(10), 0, 0, 0);

                    LinearLayout nameLine = new LinearLayout(activity);
                    nameLine.setGravity(Gravity.CENTER_VERTICAL);
                    String dispName = isEgg ? "Pokémon Egg" : (shiny ? "★ " : "") + speciesName(sp);
                    TextView nTv = txt(dispName, 15.5f, 0xffffffff, true);
                    nTv.setSingleLine(true);
                    nTv.setEllipsize(TextUtils.TruncateAt.END);
                    nameLine.addView(nTv, new LinearLayout.LayoutParams(0, -2, 1f));
                    if (!isEgg && (gender == 0 || gender == 1)) {
                        TextView gTv = txt(gender == 0 ? "♂" : "♀", 15,
                                gender == 0 ? 0xff38bdf8 : 0xfff472b6, true);
                        gTv.setPadding(dp(5), 0, 0, 0);
                        nameLine.addView(gTv);
                    }
                    if (!isEgg && bagPartyActionMode == 3) {
                        String stLbl = fLearned ? "LEARNED" : (monCanLearn ? "ABLE" : "NOT ABLE");
                        int stCol = fLearned ? 0xff2563eb : (monCanLearn ? 0xff16a34a : 0xff475569);
                        TextView stB = badge(stLbl, stCol);
                        LinearLayout.LayoutParams slp = (LinearLayout.LayoutParams) stB.getLayoutParams();
                        slp.setMarginStart(dp(5));
                        slp.setMarginEnd(0);
                        nameLine.addView(stB, slp);
                    } else if (!isEgg && hp == 0) {
                        TextView fnt = badge("FNT", 0xffdc2626);
                        LinearLayout.LayoutParams flp = (LinearLayout.LayoutParams) fnt.getLayoutParams();
                        flp.setMarginStart(dp(5));
                        flp.setMarginEnd(0);
                        nameLine.addView(fnt, flp);
                    }
                    infoCol.addView(nameLine);

                    if (isEgg) {
                        infoCol.addView(txt(mon.optInt("egg_steps") + " steps left", 12, 0xffcbd5e1, false));
                    } else {
                        LinearLayout lvTypeRow = new LinearLayout(activity);
                        lvTypeRow.setGravity(Gravity.CENTER_VERTICAL);
                        lvTypeRow.setPadding(0, dp(4), 0, 0);
                        lvTypeRow.addView(txt("Lv. " + mon.optInt("level"), 12.5f, 0xffbae6fd, true),
                                new LinearLayout.LayoutParams(0, -2, 1f));
                        if (spObj != null) {
                            lvTypeRow.addView(typeBadge(t1));
                            int t2 = spObj.optInt("t2", 255);
                            if (t2 != 255 && t2 != t1) lvTypeRow.addView(typeBadge(t2));
                        }
                        infoCol.addView(lvTypeRow);

                        LinearLayout hpRow = new LinearLayout(activity);
                        hpRow.setGravity(Gravity.CENTER_VERTICAL);
                        hpRow.setPadding(0, dp(6), 0, 0);
                        hpRow.addView(txt("HP", 9.5f, 0xffcbd5e1, true), new LinearLayout.LayoutParams(dp(24), -2));
                        hpRow.addView(makeHpBar(hp, hpMax, 7), new LinearLayout.LayoutParams(0, dp(7), 1f));
                        TextView hpNum = txt(hp + "/" + hpMax, 10.5f, hp == 0 ? 0xfffca5a5 : 0xfff8fafc, true);
                        hpNum.setPadding(dp(7), 0, 0, 0);
                        hpRow.addView(hpNum);
                        infoCol.addView(hpRow);

                        LinearLayout expRow = new LinearLayout(activity);
                        expRow.setGravity(Gravity.CENTER_VERTICAL);
                        expRow.setPadding(0, dp(4), 0, 0);
                        expRow.addView(txt("EXP", 9f, KALOS_CYAN, true), new LinearLayout.LayoutParams(dp(24), -2));
                        int curLv = Math.max(1, mon != null ? mon.optInt("level", 1) : 1);
                        int growth = spObj != null ? spObj.optInt("exp_growth", 0) : 0;
                        float expFrac = computeExpFraction(curLv, mon != null ? mon.optInt("exp") : 0, growth);
                        expRow.addView(PokeZTheme.expBarView(activity, expFrac, 5), new LinearLayout.LayoutParams(0, dp(5), 1f));
                        infoCol.addView(expRow);

                        LinearLayout frRow = new LinearLayout(activity);
                        frRow.setGravity(Gravity.CENTER_VERTICAL);
                        frRow.setPadding(0, dp(4), 0, 0);
                        frRow.addView(txt("♥", 10f, 0xfff472b6, true), new LinearLayout.LayoutParams(dp(24), -2));
                        frRow.addView(PokeZTheme.friendshipBarView(activity, friendship, 5), new LinearLayout.LayoutParams(0, dp(5), 1f));
                        infoCol.addView(frRow);
                    }

                    int held = mon != null ? mon.optInt("held_item") : 0;
                    if (!isEgg && held > 0) {
                        LinearLayout hRow = new LinearLayout(activity);
                        hRow.setGravity(Gravity.CENTER_VERTICAL);
                        hRow.setPadding(0, dp(5), 0, 0);
                        hRow.addView(PokeZSprites.itemIconView(activity, held, 15));
                        TextView hTv = txt(" " + itemName(held), 10, KALOS_GOLD, false);
                        hTv.setSingleLine(true);
                        hTv.setEllipsize(TextUtils.TruncateAt.END);
                        hRow.addView(hTv);
                        infoCol.addView(hRow);
                    }

                    card.addView(infoCol, new LinearLayout.LayoutParams(0, -2, 1f));
                    LinearLayout.LayoutParams clp = new LinearLayout.LayoutParams(0, -1, 1f);
                    if (c > 0) clp.setMarginStart(dp(10));
                    row.addView(card, clp);
                } else {
                    LinearLayout emptyCard = new LinearLayout(activity);
                    emptyCard.setOrientation(LinearLayout.VERTICAL);
                    emptyCard.setGravity(Gravity.CENTER);
                    emptyCard.setMinimumHeight(dp(106));
                    emptyCard.setPadding(dp(10), dp(12), dp(10), dp(12));
                    emptyCard.setBackground(PokeZTheme.recessedSlot(activity, 14));
                    ImageView ball = PokeZTheme.emptyPartyPokeballView(activity, 52);
                    LinearLayout.LayoutParams rlp = (LinearLayout.LayoutParams) ball.getLayoutParams();
                    rlp.bottomMargin = dp(4);
                    emptyCard.addView(ball, rlp);
                    emptyCard.addView(txt("Empty Slot", 12, 0xff64748b, true));

                    LinearLayout.LayoutParams elp = new LinearLayout.LayoutParams(0, -1, 1f);
                    if (c > 0) elp.setMarginStart(dp(10));
                    row.addView(emptyCard, elp);
                }
            }
            LinearLayout.LayoutParams rlp = wide
                    ? new LinearLayout.LayoutParams(-1, 0, 1f)
                    : new LinearLayout.LayoutParams(-1, -2);
            if (r > 0) rlp.topMargin = dp(10);
            gridPane.addView(row, rlp);
        }
        bodyHost.addView(gridPane, wide
                ? new LinearLayout.LayoutParams(-1, 0, 1f)
                : new LinearLayout.LayoutParams(-1, -2));
    }

    // =========================================================================
    // SCREEN 10: PC BOX STORAGE (60/40 Split · Drag-and-Drop Grid + Live Summary)
    // =========================================================================
    private void renderPcBoxScreen07() {
        JSONArray slots = livePcBoxObj != null ? livePcBoxObj.optJSONArray("slots") : null;
        if (slots == null || slots.length() < 30) {
            LinearLayout c = cardPanel(16);
            c.addView(txt("PC Box Storage RAM Not Ready", 15, 0xffffffff, true));
            c.addView(txt("Enter the overworld or load a save file, then tap Refresh Box.", 12, 0xffcbd5e1, false));
            TextView rBtn = glossBtn("Refresh Box", KALOS_BLUE, 0xff1d4ed8, KALOS_CYAN, () -> {
                PokeZCompanion.nativeRequestPcBox(pcBoxIdx);
                pollPcAsync(0);
            });
            LinearLayout.LayoutParams rlp = new LinearLayout.LayoutParams(-2, -2);
            rlp.topMargin = dp(10);
            c.addView(rBtn, rlp);
            bodyHost.addView(c);
            return;
        }

        JSONArray party = liveHudObj != null ? liveHudObj.optJSONArray("party") : null;
        int occCount = 0;
        int firstOccupiedSlot = -1;
        for (int i = 0; i < slots.length(); i++) {
            if (slots.optJSONObject(i) != null) {
                occCount++;
                if (firstOccupiedSlot < 0) firstOccupiedSlot = i;
            }
        }
        boolean validPartySel = pcSelectedPartyIdx >= 0
                && party != null
                && pcSelectedPartyIdx < party.length()
                && party.optJSONObject(pcSelectedPartyIdx) != null;
        if (!validPartySel) {
            pcSelectedPartyIdx = -1;
            if (pcSelectedSlot < 0 || pcSelectedSlot >= slots.length() || slots.optJSONObject(pcSelectedSlot) == null) {
                if (firstOccupiedSlot >= 0) {
                    pcSelectedSlot = firstOccupiedSlot;
                } else if (party != null && party.length() > 0 && party.optJSONObject(0) != null) {
                    pcSelectedSlot = -1;
                    pcSelectedPartyIdx = 0;
                }
            }
        }

        boolean wide = isWideFold();

        // Unified full-display crisp-light 60/40 split frame matching Sheet 2 Screen 10
        LinearLayout outerFrame = new LinearLayout(activity);
        outerFrame.setOrientation(wide ? LinearLayout.HORIZONTAL : LinearLayout.VERTICAL);
        outerFrame.setBackground(PokeZTheme.glassPanel(activity, 0xfff8fafc, 0xffeef3f9, 0x5538bdf8, 1, 14));
        outerFrame.setClipToOutline(true);

        // =====================================================================
        // LEFT 60%: Box Switcher Header, Filter Strip, 6x5 Grid & Party Dock
        // =====================================================================
        LinearLayout leftPane = new LinearLayout(activity);
        leftPane.setOrientation(LinearLayout.VERTICAL);
        leftPane.setBackgroundColor(0xfff2f6fb);

        // Top Bar: < Box N >  |  Box N: PC Storage  |  Filter
        LinearLayout boxBar = new LinearLayout(activity);
        boxBar.setOrientation(LinearLayout.HORIZONTAL);
        boxBar.setGravity(Gravity.CENTER_VERTICAL);
        boxBar.setBackground(new GradientDrawable(
                GradientDrawable.Orientation.TOP_BOTTOM,
                new int[]{0xffffffff, 0xffebf1f8}));
        boxBar.setPadding(dp(10), dp(8), dp(10), dp(8));

        LinearLayout navGroup = new LinearLayout(activity);
        navGroup.setOrientation(LinearLayout.HORIZONTAL);
        navGroup.setGravity(Gravity.CENTER_VERTICAL);
        navGroup.setBackground(PokeZTheme.lightBevelButton(activity, 0xffffffff, 0xffe2eaf4, 0xff94a3b8, 9));

        TextView prevBtn = txt("◀", 12.5f, 0xff0f172a, true);
        prevBtn.setGravity(Gravity.CENTER);
        prevBtn.setPadding(dp(10), dp(6), dp(8), dp(6));
        prevBtn.setOnClickListener(v -> {
            PokeZSfx.playSelect();
            pcBoxIdx = (pcBoxIdx + 30) % 31;
            pcSelectedSlot = -1;
            pcSelectedPartyIdx = -1;
            PokeZCompanion.nativeRequestPcBox(pcBoxIdx);
            pollPcAsync(0);
        });
        navGroup.addView(prevBtn);

        View navDiv1 = new View(activity);
        navDiv1.setBackgroundColor(0xffcbd5e1);
        navGroup.addView(navDiv1, new LinearLayout.LayoutParams(Math.max(1, dp(1)), dp(18)));

        TextView boxJumpBtn = txt("Box " + (pcBoxIdx + 1), 12.5f, 0xff0f172a, true);
        boxJumpBtn.setGravity(Gravity.CENTER);
        boxJumpBtn.setPadding(dp(10), dp(6), dp(10), dp(6));
        boxJumpBtn.setOnClickListener(v -> {
            PokeZSfx.playDecide();
            showBoxJumpDialog();
        });
        navGroup.addView(boxJumpBtn);

        View navDiv2 = new View(activity);
        navDiv2.setBackgroundColor(0xffcbd5e1);
        navGroup.addView(navDiv2, new LinearLayout.LayoutParams(Math.max(1, dp(1)), dp(18)));

        TextView nextBtn = txt("▶", 12.5f, 0xff0f172a, true);
        nextBtn.setGravity(Gravity.CENTER);
        nextBtn.setPadding(dp(8), dp(6), dp(10), dp(6));
        nextBtn.setOnClickListener(v -> {
            PokeZSfx.playSelect();
            pcBoxIdx = (pcBoxIdx + 1) % 31;
            pcSelectedSlot = -1;
            pcSelectedPartyIdx = -1;
            PokeZCompanion.nativeRequestPcBox(pcBoxIdx);
            pollPcAsync(0);
        });
        navGroup.addView(nextBtn);
        boxBar.addView(navGroup);

        TextView titleTv = txt("Box " + (pcBoxIdx + 1) + ": PC Storage", 15f, 0xff0f172a, true);
        titleTv.setGravity(Gravity.CENTER);
        titleTv.setSingleLine(true);
        titleTv.setEllipsize(TextUtils.TruncateAt.END);
        boxBar.addView(titleTv, new LinearLayout.LayoutParams(0, -2, 1f));

        TextView countChip = txt(occCount + "/30", 11f, 0xff475569, true);
        countChip.setPadding(dp(2), 0, dp(6), 0);
        boxBar.addView(countChip);

        boolean filterActive = pcFilterOpen || !pcQuery.trim().isEmpty() || pcFilterPreset != 0;
        TextView filterBtn = txt("🔍 Filter", 11.5f, filterActive ? 0xff1d4ed8 : 0xff0f172a, true);
        filterBtn.setGravity(Gravity.CENTER);
        filterBtn.setPadding(dp(10), dp(6), dp(10), dp(6));
        filterBtn.setBackground(PokeZTheme.lightBevelButton(
                activity,
                filterActive ? 0xffeff6ff : 0xffffffff,
                filterActive ? 0xffdbeafe : 0xffe2eaf4,
                filterActive ? 0xff3b82f6 : 0xff94a3b8,
                9));
        filterBtn.setOnClickListener(v -> {
            pcFilterOpen = !pcFilterOpen;
            renderTab();
        });
        boxBar.addView(filterBtn);

        TextView sortBtn = txt("⇅ Sort", 11.5f, 0xff0f172a, true);
        sortBtn.setGravity(Gravity.CENTER);
        sortBtn.setPadding(dp(10), dp(6), dp(10), dp(6));
        sortBtn.setBackground(PokeZTheme.lightBevelButton(activity, 0xffffffff, 0xffe2eaf4, 0xff94a3b8, 9));
        sortBtn.setOnClickListener(v -> showPcSortDialog());
        LinearLayout.LayoutParams sblp = new LinearLayout.LayoutParams(-2, -2);
        sblp.setMarginStart(dp(6));
        boxBar.addView(sortBtn, sblp);
        leftPane.addView(boxBar);

        View topDiv = new View(activity);
        topDiv.setBackgroundColor(0xffcbd5e1);
        leftPane.addView(topDiv, new LinearLayout.LayoutParams(-1, Math.max(1, dp(1))));

        // Collapsible Search & Quick Filter Bar
        final LinearLayout gridRowsHost = new LinearLayout(activity);
        gridRowsHost.setOrientation(LinearLayout.VERTICAL);

        final Runnable[] populateRef = {null};
        if (pcFilterOpen || !pcQuery.trim().isEmpty() || pcFilterPreset != 0) {
            LinearLayout filterBar = new LinearLayout(activity);
            filterBar.setOrientation(LinearLayout.HORIZONTAL);
            filterBar.setGravity(Gravity.CENTER_VERTICAL);
            filterBar.setBackgroundColor(0xffe8eef6);
            filterBar.setPadding(dp(10), dp(6), dp(10), dp(6));

            EditText pcSearch = new EditText(activity);
            pcSearch.setHint("Search species, nickname, or #…");
            pcSearch.setText(pcQuery);
            pcSearch.setTextColor(0xff0f172a);
            pcSearch.setHintTextColor(0xff64748b);
            pcSearch.setSingleLine(true);
            pcSearch.setTextSize(12.5f);
            pcSearch.setFocusable(true);
            pcSearch.setFocusableInTouchMode(true);
            pcSearch.setBackground(PokeZTheme.glassPanel(activity, 0xffffffff, 0xfff8fafc, 0xff94a3b8, 1, 8));
            pcSearch.setPadding(dp(9), dp(5), dp(9), dp(5));
            filterBar.addView(pcSearch, new LinearLayout.LayoutParams(0, -2, 1f));

            String[] fLabels = {"All", "★ Shiny", "Eggs"};
            for (int fi = 0; fi < fLabels.length; fi++) {
                final int presetIdx = fi;
                boolean pSel = pcFilterPreset == fi;
                TextView fpBtn = txt(fLabels[fi], 11f, pSel ? 0xffffffff : 0xff1e293b, true);
                fpBtn.setPadding(dp(9), dp(5), dp(9), dp(5));
                fpBtn.setBackground(pSel
                        ? PokeZTheme.glossButton(activity, 0xff2563eb, 0xff1d4ed8, 0xff60a5fa, 7)
                        : PokeZTheme.lightBevelButton(activity, 0xffffffff, 0xffe2eaf4, 0xff94a3b8, 7));
                fpBtn.setOnClickListener(v -> {
                    pcFilterPreset = presetIdx;
                    renderTab();
                });
                LinearLayout.LayoutParams fplp = new LinearLayout.LayoutParams(-2, -2);
                fplp.setMarginStart(dp(5));
                filterBar.addView(fpBtn, fplp);
            }

            TextView clrBtn = txt("✕", 12f, 0xff334155, true);
            clrBtn.setPadding(dp(9), dp(5), dp(9), dp(5));
            clrBtn.setBackground(PokeZTheme.lightBevelButton(activity, 0xffffffff, 0xffe2eaf4, 0xff94a3b8, 7));
            clrBtn.setOnClickListener(v -> {
                pcQuery = "";
                pcFilterPreset = 0;
                renderTab();
            });
            LinearLayout.LayoutParams clp = new LinearLayout.LayoutParams(-2, -2);
            clp.setMarginStart(dp(5));
            filterBar.addView(clrBtn, clp);

            pcSearch.addTextChangedListener(new TextWatcher() {
                @Override public void beforeTextChanged(CharSequence s, int start, int count, int after) {}
                @Override public void onTextChanged(CharSequence s, int start, int before, int count) {
                    pcQuery = s.toString();
                    if (populateRef[0] != null) populateRef[0].run();
                }
                @Override public void afterTextChanged(Editable s) {}
            });

            leftPane.addView(filterBar);
            View fDiv = new View(activity);
            fDiv.setBackgroundColor(0xffcbd5e1);
            leftPane.addView(fDiv, new LinearLayout.LayoutParams(-1, Math.max(1, dp(1))));
        }

        // Cross-box / click Move-Mode OR Party Swap Banner
        if (pcMoveSourceSlot >= 0 || pcSwapPartySourceIdx >= 0) {
            LinearLayout moveBanner = new LinearLayout(activity);
            moveBanner.setOrientation(LinearLayout.HORIZONTAL);
            moveBanner.setGravity(Gravity.CENTER_VERTICAL);
            moveBanner.setBackgroundColor(0xffdbeafe);
            moveBanner.setPadding(dp(12), dp(6), dp(10), dp(6));

            String bannerText = pcSwapPartySourceIdx >= 0
                    ? ("Moving Party #" + (pcSwapPartySourceIdx + 1) + " — tap any Box slot (occupied or empty) to swap or deposit")
                    : ("Moving from Box " + (pcMoveSourceBox + 1) + " #" + (pcMoveSourceSlot + 1)
                            + " — tap any Box or Party slot (occupied or empty)");
            TextView mvMsg = txt(bannerText, 11.5f, 0xff1e3a8a, true);
            mvMsg.setSingleLine(true);
            mvMsg.setEllipsize(TextUtils.TruncateAt.END);
            moveBanner.addView(mvMsg, new LinearLayout.LayoutParams(0, -2, 1f));

            TextView cancelMv = txt("Cancel", 11f, 0xff0f172a, true);
            cancelMv.setPadding(dp(10), dp(4), dp(10), dp(4));
            cancelMv.setBackground(PokeZTheme.lightBevelButton(activity, 0xffffffff, 0xffe2eaf4, 0xff60a5fa, 7));
            cancelMv.setOnClickListener(v -> {
                pcMoveSourceBox = -1;
                pcMoveSourceSlot = -1;
                pcSwapPartySourceIdx = -1;
                renderTab();
            });
            moveBanner.addView(cancelMv);
            leftPane.addView(moveBanner);
        }

        // 6x5 (30-slot) Drag-and-Drop Grid
        LinearLayout gridWrap = new LinearLayout(activity);
        gridWrap.setOrientation(LinearLayout.VERTICAL);
        gridWrap.setPadding(dp(8), dp(8), dp(8), dp(6));
        gridWrap.addView(gridRowsHost, wide
                ? new LinearLayout.LayoutParams(-1, -1)
                : new LinearLayout.LayoutParams(-1, dp(270)));

        populateRef[0] = () -> {
            gridRowsHost.removeAllViews();
            String q = pcQuery.trim().toLowerCase(Locale.ROOT);
            boolean hasFilter = !q.isEmpty() || pcFilterPreset != 0;
            for (int r = 0; r < 5; r++) {
                LinearLayout row = new LinearLayout(activity);
                row.setOrientation(LinearLayout.HORIZONTAL);
                for (int c = 0; c < 6; c++) {
                    final int slotIdx = r * 6 + c;
                    final JSONObject mon = slots.optJSONObject(slotIdx);
                    boolean sel = (pcSelectedPartyIdx < 0 && slotIdx == pcSelectedSlot);
                    boolean moveSrc = (pcMoveSourceBox == pcBoxIdx && pcMoveSourceSlot == slotIdx);
                    boolean match = true;
                    if (hasFilter) {
                        if (mon == null) {
                            match = false;
                        } else {
                            int sp = mon.optInt("species");
                            boolean shiny = mon.optBoolean("is_shiny");
                            boolean egg = mon.optBoolean("is_egg");
                            String spName = speciesName(sp).toLowerCase(Locale.ROOT);
                            String nick = mon.optString("nickname", "").toLowerCase(Locale.ROOT);
                            boolean qOk = q.isEmpty() || spName.contains(q) || nick.contains(q)
                                    || String.valueOf(sp).equals(q);
                            boolean pOk = pcFilterPreset == 0
                                    || (pcFilterPreset == 1 && shiny)
                                    || (pcFilterPreset == 2 && egg);
                            match = qOk && pOk;
                        }
                    }

                    final android.graphics.drawable.Drawable cellBg = makePcCellDrawable(mon != null, sel, moveSrc, hasFilter && match, false);
                    LinearLayout cell = new LinearLayout(activity);
                    cell.setOrientation(LinearLayout.VERTICAL);
                    cell.setGravity(Gravity.CENTER);
                    cell.setPadding(dp(2), dp(3), dp(2), dp(3));
                    cell.setBackground(cellBg);
                    if (hasFilter && mon != null && !match) {
                        cell.setAlpha(0.32f);
                    }

                    if (mon != null) {
                        int sp = mon.optInt("species");
                        boolean isEgg = mon.optBoolean("is_egg");
                        boolean isShiny = mon.optBoolean("is_shiny");
                        int iconDp = wide ? 40 : 32;
                        cell.addView(PokeZSprites.pokemonIconView(activity, isEgg ? 0 : sp, iconDp, KALOS_BLUE));
                        String lvLabel = isEgg ? "Egg" : ((isShiny ? "★" : "") + "Lv." + mon.optInt("level"));
                        TextView lTv = txt(lvLabel, 9.5f, isShiny ? 0xffb45309 : 0xff334155, true);
                        lTv.setSingleLine(true);
                        cell.addView(lTv);
                    } else {
                        View dot = new View(activity);
                        dot.setBackground(boxBg(0xffcbd5e1, 0, 0, 4));
                        cell.addView(dot, new LinearLayout.LayoutParams(dp(6), dp(6)));
                    }

                    cell.setOnClickListener(v -> {
                        if (pcSwapPartySourceIdx >= 0) {
                            PokeZSfx.playDecide2();
                            PokeZCompanion.nativePcSwapParty(pcSwapPartySourceIdx, pcBoxIdx, slotIdx);
                            pcSwapPartySourceIdx = -1;
                            pcSelectedPartyIdx = -1;
                            pcSelectedSlot = slotIdx;
                            refreshLiveHudLater(140L);
                            pollPcAsync(0);
                        } else if (pcMoveSourceSlot >= 0) {
                            PokeZSfx.playDecide2();
                            if (pcMoveSourceBox == pcBoxIdx && pcMoveSourceSlot == slotIdx) {
                                pcMoveSourceBox = -1;
                                pcMoveSourceSlot = -1;
                                renderTab();
                                return;
                            }
                            PokeZCompanion.nativePcMoveSlot(pcMoveSourceBox, pcMoveSourceSlot, pcBoxIdx, slotIdx);
                            pcMoveSourceBox = -1;
                            pcMoveSourceSlot = -1;
                            pcSelectedPartyIdx = -1;
                            pcSelectedSlot = slotIdx;
                            pollPcAsync(0);
                        } else if (mon == null && pcSelectedPartyIdx < 0 && pcSelectedSlot >= 0 && slots.optJSONObject(pcSelectedSlot) != null) {
                            PokeZCompanion.nativePcMoveSlot(pcBoxIdx, pcSelectedSlot, pcBoxIdx, slotIdx);
                            pcSelectedPartyIdx = -1;
                            pcSelectedSlot = slotIdx;
                            pollPcAsync(0);
                        } else {
                            pcSelectedPartyIdx = -1;
                            pcSelectedSlot = slotIdx;
                            renderTab();
                        }
                    });

                    if (mon != null) {
                        cell.setOnLongClickListener(v -> {
                            ClipData cd = ClipData.newPlainText("pc_slot", pcBoxIdx + ":" + slotIdx);
                            v.startDragAndDrop(cd, new View.DragShadowBuilder(v), null, 0);
                            return true;
                        });
                    }

                    final boolean occupied = mon != null;
                    final boolean qMatch = hasFilter && match;
                    cell.setOnDragListener((v, ev) -> {
                        switch (ev.getAction()) {
                            case DragEvent.ACTION_DRAG_STARTED:
                                return true;
                            case DragEvent.ACTION_DRAG_ENTERED:
                                v.setBackground(makePcCellDrawable(occupied, sel, moveSrc, qMatch, true));
                                return true;
                            case DragEvent.ACTION_DRAG_EXITED:
                            case DragEvent.ACTION_DRAG_ENDED:
                                v.setBackground(makePcCellDrawable(occupied, sel, moveSrc, qMatch, false));
                                return true;
                            case DragEvent.ACTION_DROP:
                                v.setBackground(makePcCellDrawable(occupied, sel, moveSrc, qMatch, false));
                                int[] parsed = parseDragPcSlot(ev.getClipData());
                                if (parsed != null) {
                                    PokeZCompanion.nativePcMoveSlot(parsed[0], parsed[1], pcBoxIdx, slotIdx);
                                    pcMoveSourceBox = -1;
                                    pcMoveSourceSlot = -1;
                                    pcSwapPartySourceIdx = -1;
                                    pcSelectedPartyIdx = -1;
                                    pcSelectedSlot = slotIdx;
                                    pollPcAsync(0);
                                    return true;
                                }
                                int partyDragIdx = parseDragPartySlot(ev.getClipData());
                                if (partyDragIdx >= 0) {
                                    PokeZCompanion.nativePcSwapParty(partyDragIdx, pcBoxIdx, slotIdx);
                                    pcMoveSourceBox = -1;
                                    pcMoveSourceSlot = -1;
                                    pcSwapPartySourceIdx = -1;
                                    pcSelectedPartyIdx = -1;
                                    pcSelectedSlot = slotIdx;
                                    refreshLiveHudLater(140L);
                                    pollPcAsync(0);
                                }
                                return true;
                            default:
                                return true;
                        }
                    });

                    LinearLayout.LayoutParams clp = wide
                            ? new LinearLayout.LayoutParams(0, -1, 1f)
                            : new LinearLayout.LayoutParams(0, dp(50), 1f);
                    if (c > 0) clp.setMarginStart(dp(5));
                    row.addView(cell, clp);
                }
                LinearLayout.LayoutParams rlp = wide
                        ? new LinearLayout.LayoutParams(-1, 0, 1f)
                        : new LinearLayout.LayoutParams(-1, -2);
                if (r > 0) rlp.topMargin = dp(5);
                gridRowsHost.addView(row, rlp);
            }
        };
        populateRef[0].run();
        leftPane.addView(gridWrap, wide
                ? new LinearLayout.LayoutParams(-1, 0, 1f)
                : new LinearLayout.LayoutParams(-1, -2));

        // Compact Bottom Party Dock (tap to preview, or drag-and-drop / swap with Box)
        if (party != null && party.length() > 0) {
            View dockDiv = new View(activity);
            dockDiv.setBackgroundColor(0xffcbd5e1);
            leftPane.addView(dockDiv, new LinearLayout.LayoutParams(-1, Math.max(1, dp(1))));

            LinearLayout dockWrap = new LinearLayout(activity);
            dockWrap.setOrientation(LinearLayout.VERTICAL);
            dockWrap.setBackgroundColor(0xffe4ecf5);
            dockWrap.setPadding(dp(8), dp(5), dp(8), dp(7));

            TextView dockHdr = txt("Party Dock · Tap to preview · Long-press & drag to swap, deposit, or withdraw",
                    9.5f, 0xff475569, true);
            dockHdr.setSingleLine(true);
            dockHdr.setEllipsize(TextUtils.TruncateAt.END);
            dockHdr.setPadding(dp(2), 0, dp(2), dp(4));
            dockWrap.addView(dockHdr);

            LinearLayout pdRow = new LinearLayout(activity);
            pdRow.setOrientation(LinearLayout.HORIZONTAL);
            for (int i = 0; i < 6; i++) {
                final int pIdx = i;
                final JSONObject pm = i < party.length() ? party.optJSONObject(i) : null;
                final boolean pSel = (pIdx == pcSelectedPartyIdx && pm != null);
                final boolean pSwapSrc = (pIdx == pcSwapPartySourceIdx && pm != null);
                LinearLayout pCell = new LinearLayout(activity);
                pCell.setOrientation(LinearLayout.VERTICAL);
                pCell.setGravity(Gravity.CENTER);
                pCell.setPadding(dp(3), dp(4), dp(3), dp(4));
                pCell.setBackground(makePcCellDrawable(pm != null, pSel, pSwapSrc, false, false));

                if (pm != null) {
                    int psp = pm.optInt("species");
                    boolean pEgg = pm.optBoolean("is_egg");
                    pCell.addView(PokeZSprites.pokemonIconView(activity, pEgg ? 0 : psp, 26, KALOS_BLUE));
                    TextView pl = txt(pEgg ? "Egg" : speciesName(psp), 9f, 0xff0f172a, true);
                    pl.setSingleLine(true);
                    pl.setEllipsize(TextUtils.TruncateAt.END);
                    pCell.addView(pl);
                    if (!pEgg && pm.optInt("hp_max") > 0) {
                        LinearLayout.LayoutParams hlp = new LinearLayout.LayoutParams(-1, dp(3));
                        hlp.topMargin = dp(2);
                        pCell.addView(PokeZTheme.hpBarView(activity, pm.optInt("hp"), pm.optInt("hp_max"), 3), hlp);
                    }
                    pCell.setOnClickListener(v -> {
                        if (pcMoveSourceSlot >= 0) {
                            PokeZCompanion.nativePcSwapParty(pIdx, pcMoveSourceBox, pcMoveSourceSlot);
                            pcMoveSourceBox = -1;
                            pcMoveSourceSlot = -1;
                            pcSwapPartySourceIdx = -1;
                            refreshLiveHudLater(140L);
                            pollPcAsync(0);
                        } else {
                            pcSelectedPartyIdx = pIdx;
                            pcSelectedSlot = -1;
                            if (pcSwapPartySourceIdx != pIdx) pcSwapPartySourceIdx = -1;
                            renderTab();
                        }
                    });
                    pCell.setOnLongClickListener(v -> {
                        ClipData cd = ClipData.newPlainText("party_slot", "party:" + pIdx);
                        v.startDragAndDrop(cd, new View.DragShadowBuilder(v), null, 0);
                        return true;
                    });
                } else {
                    FrameLayout emptySlotBox = new FrameLayout(activity);
                    View dot = new View(activity);
                    dot.setBackground(boxBg(0xffcbd5e1, 0, 0, 4));
                    emptySlotBox.addView(dot, new FrameLayout.LayoutParams(dp(6), dp(6), Gravity.CENTER));
                    pCell.addView(emptySlotBox, new LinearLayout.LayoutParams(dp(26), dp(34)));
                    pCell.setOnClickListener(v -> {
                        if (pcMoveSourceSlot >= 0) {
                            PokeZSfx.playDecide2();
                            PokeZCompanion.nativePcSwapParty(pIdx, pcMoveSourceBox, pcMoveSourceSlot);
                            pcMoveSourceBox = -1;
                            pcMoveSourceSlot = -1;
                            pcSwapPartySourceIdx = -1;
                            refreshLiveHudLater(140L);
                            pollPcAsync(0);
                        }
                    });
                }

                pCell.setOnDragListener((v, ev) -> {
                    switch (ev.getAction()) {
                        case DragEvent.ACTION_DRAG_STARTED:
                            return true;
                        case DragEvent.ACTION_DRAG_ENTERED:
                            v.setBackground(makePcCellDrawable(pm != null, pSel, pSwapSrc, false, true));
                            return true;
                        case DragEvent.ACTION_DRAG_EXITED:
                        case DragEvent.ACTION_DRAG_ENDED:
                            v.setBackground(makePcCellDrawable(pm != null, pSel, pSwapSrc, false, false));
                            return true;
                        case DragEvent.ACTION_DROP:
                            int[] parsed = parseDragPcSlot(ev.getClipData());
                            if (parsed != null) {
                                PokeZCompanion.nativePcSwapParty(pIdx, parsed[0], parsed[1]);
                                pcMoveSourceBox = -1;
                                pcMoveSourceSlot = -1;
                                pcSwapPartySourceIdx = -1;
                                refreshLiveHudLater(140L);
                                pollPcAsync(0);
                            }
                            return true;
                        default:
                            return true;
                    }
                });

                LinearLayout.LayoutParams plp = new LinearLayout.LayoutParams(0, -1, 1f);
                if (i > 0) plp.setMarginStart(dp(4));
                pdRow.addView(pCell, plp);
            }
            dockWrap.addView(pdRow);
            leftPane.addView(dockWrap);
        }

        // =====================================================================
        // RIGHT 40%: Crisp Light Live Summary Panel (Box OR Party + 3D Model)
        // =====================================================================
        LinearLayout rightPane = new LinearLayout(activity);
        rightPane.setOrientation(LinearLayout.VERTICAL);
        rightPane.setBackground(new GradientDrawable(
                GradientDrawable.Orientation.TOP_BOTTOM,
                new int[]{0xffffffff, 0xffedf3fa}));
        rightPane.setPadding(dp(14), dp(12), dp(14), dp(12));

        boolean previewingParty = pcSelectedPartyIdx >= 0
                && party != null
                && pcSelectedPartyIdx < party.length()
                && party.optJSONObject(pcSelectedPartyIdx) != null;
        JSONObject selMon = previewingParty
                ? party.optJSONObject(pcSelectedPartyIdx)
                : ((pcSelectedSlot >= 0 && pcSelectedSlot < slots.length()) ? slots.optJSONObject(pcSelectedSlot) : null);
        if (selMon != null) {
            final int sp = selMon.optInt("species");
            final int form = selMon.optInt("form", 0);
            final boolean isEgg = selMon.optBoolean("is_egg");
            final boolean isShiny = selMon.optBoolean("is_shiny");
            final int gender = selMon.optInt("gender", 2);
            JSONObject spObj = speciesById.get(sp);
            int pt1 = spObj != null ? spObj.optInt("t1", 0) : 0;
            int pt2 = spObj != null ? spObj.optInt("t2", 255) : 255;

            String spName = speciesName(sp);
            String nick = selMon.optString("nickname", "").trim();
            String dispName = isEgg ? "Pokémon Egg"
                    : ((!nick.isEmpty() && !nick.equals(spName)) ? nick : spName);

            // Top Identity Row: Name + Gender + Location Tag + Level/Nature on left, Type Pills on right
            LinearLayout idRow = new LinearLayout(activity);
            idRow.setOrientation(LinearLayout.HORIZONTAL);
            idRow.setGravity(Gravity.CENTER_VERTICAL);

            LinearLayout titleCol = new LinearLayout(activity);
            titleCol.setOrientation(LinearLayout.VERTICAL);
            LinearLayout nameLine = new LinearLayout(activity);
            nameLine.setGravity(Gravity.CENTER_VERTICAL);
            TextView nameTv = txt((isShiny && !isEgg ? "★ " : "") + dispName, 20f,
                    isShiny && !isEgg ? 0xffb45309 : 0xff0f172a, true);
            nameTv.setSingleLine(true);
            nameTv.setEllipsize(TextUtils.TruncateAt.END);
            nameLine.addView(nameTv, new LinearLayout.LayoutParams(0, -2, 1f));
            if (!isEgg && (gender == 0 || gender == 1)) {
                TextView gTv = txt(gender == 0 ? " ♂" : " ♀", 17f,
                        gender == 0 ? 0xff2563eb : 0xffdb2777, true);
                nameLine.addView(gTv);
            }
            titleCol.addView(nameLine);

            int nat = selMon.optInt("nature", 0);
            String natName = (nat >= 0 && nat < NATURES.length) ? NATURES[nat] : "Docile";
            String srcTag = previewingParty
                    ? ("PARTY #" + (pcSelectedPartyIdx + 1))
                    : ("BOX " + (pcBoxIdx + 1) + " #" + (pcSelectedSlot + 1));
            String subLine = isEgg
                    ? (srcTag + " · Mystery Egg")
                    : (srcTag + " · Lv." + selMon.optInt("level") + " · " + natName
                            + ((!nick.isEmpty() && !nick.equals(spName)) ? (" · " + spName) : ""));
            titleCol.addView(txt(subLine, 12f, previewingParty ? 0xff1d4ed8 : 0xff475569, true));
            idRow.addView(titleCol, new LinearLayout.LayoutParams(0, -2, 1f));

            if (!isEgg && spObj != null) {
                LinearLayout typesCol = new LinearLayout(activity);
                typesCol.setOrientation(LinearLayout.HORIZONTAL);
                typesCol.setGravity(Gravity.CENTER_VERTICAL);
                typesCol.addView(richTypePill(pt1));
                if (pt2 != 255 && pt2 != pt1) {
                    LinearLayout.LayoutParams t2p = new LinearLayout.LayoutParams(-2, -2);
                    t2p.setMarginStart(dp(4));
                    typesCol.addView(richTypePill(pt2), t2p);
                }
                idRow.addView(typesCol);
            }
            rightPane.addView(idRow);

            // Live Animated 3D Model Showcase w/ horizontal drag rotation
            FrameLayout stageHost = new FrameLayout(activity);
            stageHost.setMinimumHeight(dp(140));

            View glow = new View(activity);
            GradientDrawable glowBg = new GradientDrawable();
            glowBg.setShape(GradientDrawable.OVAL);
            glowBg.setColor(0x283b82f6);
            glowBg.setStroke(dp(1), 0x4460a5fa);
            glow.setBackground(glowBg);
            FrameLayout.LayoutParams glp = new FrameLayout.LayoutParams(dp(148), dp(26), Gravity.BOTTOM | Gravity.CENTER_HORIZONTAL);
            glp.bottomMargin = dp(8);
            stageHost.addView(glow, glp);

            ImageView heroIv = new ImageView(activity);
            heroIv.setScaleType(ImageView.ScaleType.FIT_CENTER);
            heroIv.setImageDrawable(PokeZSprites.pokemonIconView(activity, isEgg ? 0 : sp, 140, KALOS_BLUE).getDrawable());
            stageHost.addView(heroIv, new FrameLayout.LayoutParams(-1, -1, Gravity.CENTER));

            if (!isEgg && sp > 0) {
                TextView rotHint = txt("3D Model · Drag horizontally to rotate", 9.5f, 0xff64748b, false);
                FrameLayout.LayoutParams rhlp = new FrameLayout.LayoutParams(-2, -2, Gravity.BOTTOM | Gravity.CENTER_HORIZONTAL);
                stageHost.addView(rotHint, rhlp);

                final float[] downX = {0f};
                final int[] startYaw = {pcYawDeg};
                stageHost.setOnTouchListener((v, ev) -> {
                    switch (ev.getActionMasked()) {
                        case MotionEvent.ACTION_DOWN:
                            downX[0] = ev.getX();
                            startYaw[0] = pcYawDeg;
                            v.getParent().requestDisallowInterceptTouchEvent(true);
                            return true;
                        case MotionEvent.ACTION_MOVE:
                            int deltaDeg = Math.round((ev.getX() - downX[0]) * 0.65f);
                            pcYawDeg = ((startYaw[0] + deltaDeg) % 360 + 360) % 360;
                            if (pcYawDeg > 180) pcYawDeg -= 360;
                            return true;
                        case MotionEvent.ACTION_UP:
                        case MotionEvent.ACTION_CANCEL:
                            v.getParent().requestDisallowInterceptTouchEvent(false);
                            return true;
                    }
                    return false;
                });
                int renderPx = Math.max(190, Math.min(260, dp(220)));
                startModelAnim(heroIv, sp, form, gender == 1, isShiny, renderPx, 4);
            }
            rightPane.addView(stageHost, wide
                    ? new LinearLayout.LayoutParams(-1, 0, 1f)
                    : new LinearLayout.LayoutParams(-1, dp(170)));

            // Metadata & Moves Block (HP if Party, Ability, Held Item, Moves w/ type dots, IVs)
            LinearLayout metaCol = new LinearLayout(activity);
            metaCol.setOrientation(LinearLayout.VERTICAL);
            metaCol.setPadding(dp(2), dp(6), dp(2), dp(6));

            if (previewingParty && !isEgg && selMon.optInt("hp_max") > 0) {
                int curHp = selMon.optInt("hp");
                int maxHp = selMon.optInt("hp_max");
                LinearLayout hpRow = new LinearLayout(activity);
                hpRow.setOrientation(LinearLayout.HORIZONTAL);
                hpRow.setGravity(Gravity.CENTER_VERTICAL);
                hpRow.setPadding(0, 0, 0, dp(5));
                hpRow.addView(txt("HP", 11f, 0xff475569, true), new LinearLayout.LayoutParams(dp(26), -2));
                hpRow.addView(makeHpBar(curHp, maxHp, 7), new LinearLayout.LayoutParams(0, dp(7), 1f));
                TextView hpNum = txt(" " + curHp + "/" + maxHp, 11.5f, curHp == 0 ? 0xffdc2626 : 0xff0f172a, true);
                hpRow.addView(hpNum);
                metaCol.addView(hpRow);
            }

            if (!isEgg) {
                int abId = selMon.optInt("ability", 0);
                metaCol.addView(txt("Ability: " + (abId > 0 ? abilityName(abId) : "—"), 13.5f, 0xff0f172a, true));

                int held = selMon.optInt("held_item", 0);
                LinearLayout itemRow = new LinearLayout(activity);
                itemRow.setOrientation(LinearLayout.HORIZONTAL);
                itemRow.setGravity(Gravity.CENTER_VERTICAL);
                itemRow.setPadding(0, dp(3), 0, 0);
                itemRow.addView(txt("Held Item: ", 13.5f, 0xff0f172a, true));
                if (held > 0) {
                    ImageView hiIv = PokeZSprites.itemIconView(activity, held, 18);
                    LinearLayout.LayoutParams hilp = new LinearLayout.LayoutParams(dp(18), dp(18));
                    hilp.setMarginEnd(dp(4));
                    itemRow.addView(hiIv, hilp);
                }
                itemRow.addView(txt(held > 0 ? itemName(held) : "None", 13.5f, 0xff334155, false));
                metaCol.addView(itemRow);

                TextView mvHdr = txt("Moves", 13.5f, 0xff0f172a, true);
                mvHdr.setPadding(0, dp(7), 0, dp(4));
                metaCol.addView(mvHdr);

                JSONArray moves = selMon.optJSONArray("moves");
                for (int r = 0; r < 2; r++) {
                    LinearLayout mvRow = new LinearLayout(activity);
                    mvRow.setOrientation(LinearLayout.HORIZONTAL);
                    if (r > 0) mvRow.setPadding(0, dp(4), 0, 0);
                    for (int c = 0; c < 2; c++) {
                        int midx = r * 2 + c;
                        int mvId = (moves != null && midx < moves.length()) ? moves.optInt(midx) : 0;
                        JSONObject mvMeta = mvId > 0 ? moveById.get(mvId) : null;
                        String mName = mvMeta != null ? mvMeta.optString("name", "#" + mvId) : (mvId > 0 ? "#" + mvId : "—");
                        int mType = mvMeta != null ? mvMeta.optInt("t", 0) : 0;
                        int tc = (mvMeta != null && mType >= 0 && mType < TYPE_COLORS.length) ? TYPE_COLORS[mType] : 0xff94a3b8;

                        LinearLayout cellMv = new LinearLayout(activity);
                        cellMv.setOrientation(LinearLayout.HORIZONTAL);
                        cellMv.setGravity(Gravity.CENTER_VERTICAL);
                        View dot = new View(activity);
                        dot.setBackground(boxBg(tc, 0, 0, 5));
                        LinearLayout.LayoutParams dlp = new LinearLayout.LayoutParams(dp(9), dp(9));
                        dlp.setMarginEnd(dp(6));
                        cellMv.addView(dot, dlp);

                        TextView mTv = txt(mName, 13f, mvId > 0 ? 0xff1e293b : 0xff94a3b8, mvId > 0);
                        mTv.setSingleLine(true);
                        mTv.setEllipsize(TextUtils.TruncateAt.END);
                        cellMv.addView(mTv, new LinearLayout.LayoutParams(0, -2, 1f));

                        LinearLayout.LayoutParams mlp = new LinearLayout.LayoutParams(0, -2, 1f);
                        if (c > 0) mlp.setMarginStart(dp(8));
                        mvRow.addView(cellMv, mlp);
                    }
                    metaCol.addView(mvRow);
                }

                JSONArray ivs = selMon.optJSONArray("ivs");
                if (ivs != null && ivs.length() == 6) {
                    TextView ivTv = txt(String.format(Locale.ROOT,
                            "IVs  %d / %d / %d / %d / %d / %d",
                            ivs.optInt(0), ivs.optInt(1), ivs.optInt(2),
                            ivs.optInt(4), ivs.optInt(5), ivs.optInt(3)),
                            11f, 0xff64748b, true);
                    ivTv.setPadding(0, dp(6), 0, 0);
                    metaCol.addView(ivTv);
                }

                String evoHint = buildCompactEvoHint(sp);
                if (!evoHint.isEmpty()) {
                    TextView eh = txt(evoHint, 10.5f, 0xff1d4ed8, true);
                    eh.setPadding(0, dp(3), 0, 0);
                    metaCol.addView(eh);
                }
            } else {
                metaCol.addView(txt("Egg Status: " + (previewingParty ? "In Active Party" : ("In PC Box " + (pcBoxIdx + 1))),
                        13.5f, 0xff0f172a, true));
                metaCol.addView(txt("Long-press & drag or use Swap to transfer Eggs between your Party and PC Storage.",
                        12f, 0xff475569, false));
            }
            rightPane.addView(metaCol);

            // Bottom Action Row
            LinearLayout actRow = new LinearLayout(activity);
            actRow.setOrientation(LinearLayout.HORIZONTAL);
            actRow.setPadding(0, dp(8), 0, 0);

            if (previewingParty) {
                boolean isSwapSrc = (pcSwapPartySourceIdx == pcSelectedPartyIdx);
                TextView swBtn = txt(isSwapSrc ? "CANCEL MOVE" : "MOVE / SWAP TO BOX", 13f,
                        isSwapSrc ? 0xff1d4ed8 : 0xff0f172a, true);
                swBtn.setGravity(Gravity.CENTER);
                swBtn.setMinimumHeight(dp(42));
                swBtn.setBackground(PokeZTheme.lightBevelButton(
                        activity,
                        isSwapSrc ? 0xffeff6ff : 0xffffffff,
                        isSwapSrc ? 0xffdbeafe : 0xffe2eaf4,
                        isSwapSrc ? 0xff3b82f6 : 0xff94a3b8,
                        9));
                swBtn.setOnClickListener(v -> {
                    if (isSwapSrc) {
                        pcSwapPartySourceIdx = -1;
                    } else {
                        pcSwapPartySourceIdx = pcSelectedPartyIdx;
                        pcMoveSourceBox = -1;
                        pcMoveSourceSlot = -1;
                    }
                    renderTab();
                });
                actRow.addView(swBtn, new LinearLayout.LayoutParams(0, -2, 1f));
            } else {
                boolean isMoveSrc = (pcMoveSourceBox == pcBoxIdx && pcMoveSourceSlot == pcSelectedSlot);
                TextView mvBtn = txt(isMoveSrc ? "CANCEL MOVE" : "MOVE / SWAP", 13f,
                        isMoveSrc ? 0xff1d4ed8 : 0xff0f172a, true);
                mvBtn.setGravity(Gravity.CENTER);
                mvBtn.setMinimumHeight(dp(42));
                mvBtn.setBackground(PokeZTheme.lightBevelButton(
                        activity,
                        isMoveSrc ? 0xffeff6ff : 0xffffffff,
                        isMoveSrc ? 0xffdbeafe : 0xffe2eaf4,
                        isMoveSrc ? 0xff3b82f6 : 0xff94a3b8,
                        9));
                mvBtn.setOnClickListener(v -> {
                    if (isMoveSrc) {
                        pcMoveSourceBox = -1;
                        pcMoveSourceSlot = -1;
                    } else {
                        pcMoveSourceBox = pcBoxIdx;
                        pcMoveSourceSlot = pcSelectedSlot;
                        pcSwapPartySourceIdx = -1;
                    }
                    renderTab();
                });
                actRow.addView(mvBtn, new LinearLayout.LayoutParams(0, -2, 1f));
            }

            TextView dexBtn = txt("DEX", 13f, 0xff0f172a, true);
            dexBtn.setGravity(Gravity.CENTER);
            dexBtn.setMinimumHeight(dp(42));
            dexBtn.setBackground(PokeZTheme.lightBevelButton(activity, 0xffffffff, 0xffe2eaf4, 0xff94a3b8, 9));
            dexBtn.setOnClickListener(v -> {
                if (!isEgg && sp > 0) {
                    dexPanel.selectSpecies(sp, true);
                    activeTab = 1;
                    styleNavTabs();
                    renderTab();
                }
            });
            LinearLayout.LayoutParams dlp = new LinearLayout.LayoutParams(0, -2, 0.72f);
            dlp.setMarginStart(dp(8));
            actRow.addView(dexBtn, dlp);

            if (!isEgg) {
                final boolean canEdit = livePcBoxObj == null || livePcBoxObj.optBoolean("safe_to_edit", true);
                final int partyCountNow = party != null ? party.length() : 0;
                final boolean isPartySel = previewingParty;
                final int monLevel = selMon.optInt("level");
                final String targetName = dispName;
                final int selPartyIdx = pcSelectedPartyIdx;
                final int selBoxSlot = pcSelectedSlot;
                final int curBoxIdx = pcBoxIdx;
                TextView relBtn = txt("RELEASE", 13f, 0xffdc2626, true);
                relBtn.setGravity(Gravity.CENTER);
                relBtn.setMinimumHeight(dp(42));
                relBtn.setBackground(PokeZTheme.lightBevelButton(
                        activity, 0xfffef2f2, 0xfffee2e2, 0xfffca5a5, 9));
                relBtn.setOnClickListener(v -> {
                    if (!canEdit) {
                        Toast.makeText(activity, "Release is only available in the overworld", Toast.LENGTH_SHORT).show();
                        return;
                    }
                    if (isPartySel && partyCountNow <= 1) {
                        Toast.makeText(activity, "Cannot release your last Pokémon", Toast.LENGTH_SHORT).show();
                        return;
                    }
                    String subMsg = (isPartySel ? ("Party #" + (selPartyIdx + 1)) : ("Box " + (curBoxIdx + 1) + " #" + (selBoxSlot + 1)))
                            + " · Lv." + monLevel + " · This cannot be undone";
                    PokeZTheme.showKalosChoiceDialog(
                            activity,
                            "Release " + targetName + "?",
                            subMsg,
                            new String[]{"Release " + targetName + " (Permanent)", "Cancel (Keep Pokémon)"},
                            1,
                            which -> {
                                if (which != 0) return;
                                PokeZSfx.playDecide2();
                                pcMoveSourceBox = -1;
                                pcMoveSourceSlot = -1;
                                pcSwapPartySourceIdx = -1;
                                pcSelectedPartyIdx = -1;
                                pcSelectedSlot = -1;
                                if (isPartySel) {
                                    PokeZCompanion.nativePcReleasePartySlot(selPartyIdx, curBoxIdx);
                                    refreshLiveHudLater(140L);
                                } else {
                                    PokeZCompanion.nativePcReleaseBoxSlot(curBoxIdx, selBoxSlot);
                                }
                                pollPcAsync(0);
                            });
                });
                LinearLayout.LayoutParams rbp = new LinearLayout.LayoutParams(0, -2, 0.85f);
                rbp.setMarginStart(dp(8));
                actRow.addView(relBtn, rbp);
            }
            rightPane.addView(actRow);
        } else {
            LinearLayout emptyPane = new LinearLayout(activity);
            emptyPane.setOrientation(LinearLayout.VERTICAL);
            emptyPane.setGravity(Gravity.CENTER);
            emptyPane.setPadding(dp(16), dp(24), dp(16), dp(24));
            emptyPane.addView(txt("No Pokémon Selected", 16f, 0xff0f172a, true));
            TextView sub = txt(
                    "Select any Pokémon in Box " + (pcBoxIdx + 1)
                            + ": PC Storage to inspect its stats & moves, drag-and-drop across slots, or swap with your Party.",
                    12.5f, 0xff64748b, false);
            sub.setGravity(Gravity.CENTER);
            sub.setPadding(0, dp(6), 0, 0);
            emptyPane.addView(sub);
            rightPane.addView(emptyPane, new LinearLayout.LayoutParams(-1, -1));
        }

        if (wide) {
            outerFrame.addView(leftPane, new LinearLayout.LayoutParams(0, -1, 1.48f));
            View midDiv = new View(activity);
            midDiv.setBackgroundColor(0xffcbd5e1);
            outerFrame.addView(midDiv, new LinearLayout.LayoutParams(Math.max(1, dp(1)), -1));
            outerFrame.addView(rightPane, new LinearLayout.LayoutParams(0, -1, 1.02f));
        } else {
            outerFrame.addView(leftPane, new LinearLayout.LayoutParams(-1, -2));
            View midDiv = new View(activity);
            midDiv.setBackgroundColor(0xffcbd5e1);
            outerFrame.addView(midDiv, new LinearLayout.LayoutParams(-1, Math.max(1, dp(1))));
            outerFrame.addView(rightPane, new LinearLayout.LayoutParams(-1, -2));
        }

        bodyHost.addView(outerFrame, wide
                ? new LinearLayout.LayoutParams(-1, 0, 1f)
                : new LinearLayout.LayoutParams(-1, -2));
    }

    private android.graphics.drawable.Drawable makePcCellDrawable(
            boolean occupied, boolean selected, boolean moveSrc, boolean queryMatch, boolean dragOver) {
        int topC = dragOver ? 0xffdbeafe : (selected ? 0xffeff6ff : (occupied ? 0xffffffff : 0xffe4ecf5));
        int botC = dragOver ? 0xffbfdbfe : (selected ? 0xffdbeafe : (occupied ? 0xfff1f6fc : 0xffdbe4f0));
        int strokeC = dragOver ? 0xff1d4ed8
                : (moveSrc ? 0xfff59e0b : (queryMatch ? KALOS_GOLD : (selected ? 0xff2563eb : 0xffcbd5e1)));
        int strokeDp = (dragOver || moveSrc || selected || queryMatch) ? 2 : 1;
        return PokeZTheme.glassPanel(activity, topC, botC, strokeC, strokeDp, 9);
    }

    private static int[] parseDragPcSlot(ClipData clip) {
        if (clip == null || clip.getItemCount() == 0) return null;
        CharSequence cs = clip.getItemAt(0).getText();
        if (cs == null) return null;
        String[] parts = cs.toString().split(":");
        if (parts.length != 2) return null;
        try {
            int b = Integer.parseInt(parts[0]);
            int s = Integer.parseInt(parts[1]);
            if (b >= 0 && b < 31 && s >= 0 && s < 30) return new int[]{b, s};
        } catch (Exception ignored) {
        }
        return null;
    }

    private static int parseDragPartySlot(ClipData clip) {
        if (clip == null || clip.getItemCount() == 0) return -1;
        CharSequence cs = clip.getItemAt(0).getText();
        if (cs == null) return -1;
        String[] parts = cs.toString().split(":");
        if (parts.length != 2 || !"party".equals(parts[0])) return -1;
        try {
            int p = Integer.parseInt(parts[1]);
            if (p >= 0 && p < 6) return p;
        } catch (Exception ignored) {
        }
        return -1;
    }

    private void showPcSortDialog() {
        int bNum = pcBoxIdx + 1;
        String[] labels = {
            "Sort Box " + bNum + ": Pokédex # (1 → 721)",
            "Sort Box " + bNum + ": Level (High → Low)",
            "Sort Box " + bNum + ": Shiny First",
            "Compact Box " + bNum + " (Remove Gaps)",
            "Sort Entire PC: Pokédex # (1 → 721)",
            "Sort Entire PC: Level (High → Low)",
            "Sort Entire PC: Shiny First",
            "Compact Entire PC (Remove Gaps)"
        };
        final int[] scopes = {pcBoxIdx, pcBoxIdx, pcBoxIdx, pcBoxIdx, -1, -1, -1, -1};
        final int[] modes = {0, 1, 2, 3, 0, 1, 2, 3};
        PokeZTheme.showKalosChoiceDialog(
                activity,
                "Sort PC Storage",
                "Box " + bNum + " · Organize Boxes by Pokédex, Level, or Shiny",
                labels,
                -1,
                which -> {
                    pcMoveSourceBox = -1;
                    pcMoveSourceSlot = -1;
                    pcSwapPartySourceIdx = -1;
                    pcSelectedPartyIdx = -1;
                    pcSelectedSlot = -1;
                    PokeZCompanion.nativePcSort(scopes[which], pcBoxIdx, modes[which]);
                    pollPcAsync(0);
                });
    }

    private void showBoxJumpDialog() {
        JSONArray counts = livePcBoxObj != null ? livePcBoxObj.optJSONArray("occupied_counts") : null;
        String[] items = new String[31];
        for (int i = 0; i < 31; i++) {
            int cnt = (counts != null && i < counts.length()) ? counts.optInt(i, 0) : 0;
            items[i] = "Box " + (i + 1) + ": PC Storage  (" + cnt + "/30)";
        }
        PokeZTheme.showKalosChoiceDialog(
                activity,
                "Select PC Storage Box",
                "Jump directly to any of 31 storage boxes",
                items,
                pcBoxIdx,
                which -> {
                    pcBoxIdx = which;
                    pcSelectedSlot = -1;
                    pcSelectedPartyIdx = -1;
                    PokeZCompanion.nativeRequestPcBox(pcBoxIdx);
                    pollPcAsync(0);
                });
    }

    // =========================================================================
    // SCREEN 08: KALOS TRAINER PROFILE, BADGE CASE, SAVE & SYSTEM OPTIONS
    // =========================================================================
    private void renderTrainerAndSaveScreen09() {
        boolean wide = isWideFold();

        String name = liveHudObj != null ? liveHudObj.optString("trainer_name", "") : "";
        if (name.isEmpty() && saveSummary != null) name = saveSummary.optString("ot_name", "Trainer");
        if (name.isEmpty()) name = "Trainer";
        int tid = liveHudObj != null ? liveHudObj.optInt("trainer_tid", 0) : 0;
        if (tid == 0 && saveSummary != null) tid = saveSummary.optInt("tid", 0);
        int money = liveHudObj != null ? liveHudObj.optInt("money", 0) : 0;
        if (money == 0 && saveSummary != null) money = saveSummary.optInt("money", 0);
        int badgeCount = liveHudObj != null ? liveHudObj.optInt("badges", 0) : 0;
        int badgeMask = liveHudObj != null ? liveHudObj.optInt("badge_mask", 0) : 0;
        if (badgeCount == 0 && saveSummary != null) badgeCount = saveSummary.optInt("badges", 0);
        int cap = liveHudObj != null ? liveHudObj.optInt("level_cap", 12) : 12;

        String loc = "Kalos";
        int zid = liveHudObj != null ? liveHudObj.optInt("zone_id", -1) : -1;
        JSONObject zObj = zid >= 0 ? zoneById.get(zid) : null;
        if (zObj != null && !zObj.optString("loc").isEmpty()) loc = zObj.optString("loc");

        String playTimeStr = "";
        if (liveHudObj != null && liveHudObj.has("play_hours") && !liveHudObj.isNull("play_hours")) {
            playTimeStr = String.format(Locale.ROOT, "%d:%02d",
                    liveHudObj.optInt("play_hours"), liveHudObj.optInt("play_minutes"));
        } else if (saveSummary != null && saveSummary.has("played_hours")) {
            playTimeStr = String.format(Locale.ROOT, "%d:%02d",
                    saveSummary.optInt("played_hours"), saveSummary.optInt("played_minutes"));
        }

        // Separated standalone 50/50 split cards over dark Kalos canvas matching Sheet 2 Screen 08
        LinearLayout outer = new LinearLayout(activity);
        outer.setOrientation(wide ? LinearLayout.HORIZONTAL : LinearLayout.VERTICAL);

        // =====================================================================
        // LEFT 50%: Standalone Framed Kalos Trainer Profile + Portrait + Case
        // =====================================================================
        LinearLayout leftPane = new LinearLayout(activity);
        leftPane.setOrientation(LinearLayout.VERTICAL);
        leftPane.setBackground(PokeZTheme.glassPanel(activity, 0xfff8fafc, 0xffe2eaf4, 0xffcbd5e1, 1, 14));
        leftPane.setPadding(dp(6), dp(6), dp(6), dp(6));

        LinearLayout profileCard = new LinearLayout(activity);
        profileCard.setOrientation(LinearLayout.VERTICAL);
        profileCard.setBackground(PokeZTheme.glassPanel(activity, 0xff162e57, 0xff0d1e3a, 0xff94a3b8, 1, 10));
        profileCard.setClipToOutline(true);

        // Top Angled Pearl-to-Navy Header Banner
        LinearLayout hdrRibbon = new LinearLayout(activity);
        hdrRibbon.setOrientation(LinearLayout.HORIZONTAL);
        hdrRibbon.setGravity(Gravity.CENTER_VERTICAL);
        hdrRibbon.setBackground(PokeZTheme.trainerProfileHeaderRibbon(activity));
        hdrRibbon.setPadding(dp(14), dp(6), dp(12), dp(6));
        TextView hdrTitle = txt("Kalos Trainer Profile", 15.5f, 0xff0f172a, true);
        hdrTitle.setSingleLine(true);
        hdrRibbon.addView(hdrTitle, new LinearLayout.LayoutParams(0, -2, 1f));
        TextView capTag = txt("Cap Lv." + cap, 11.5f, 0xffe0f2fe, true);
        hdrRibbon.addView(capTag);
        profileCard.addView(hdrRibbon, new LinearLayout.LayoutParams(-1, dp(38)));

        // Middle Hero Banner: Dusk Lumiose Portrait (left) + Trainer Stats (right)
        FrameLayout heroBox = new FrameLayout(activity);
        heroBox.setMinimumHeight(dp(135));
        heroBox.setBackground(PokeZTheme.glassPanel(activity, 0xff1b2b52, 0xff2b2f5e, 0xff4a6792, 1, 10));
        heroBox.setOutlineProvider(new ViewOutlineProvider() {
            @Override
            public void getOutline(View view, Outline outline) {
                outline.setRoundRect(0, 0, view.getWidth(), view.getHeight(), dp(10));
            }
        });
        heroBox.setClipToOutline(true);

        LinearLayout heroSplit = new LinearLayout(activity);
        heroSplit.setOrientation(LinearLayout.HORIZONTAL);
        heroSplit.setGravity(Gravity.CENTER_VERTICAL);

        final PokeZConfig cfg = PokeZConfig.load(activity);
        int pGender = 0, pSkin = 1, pHairColor = 1, pContactColor = 2, pHat = 3, pTop = 1;
        JSONObject fashionFieldsObj = null;
        if (trainerFashionObj != null && trainerFashionObj.optBoolean("ok", false)) {
            fashionFieldsObj = trainerFashionObj.optJSONObject("fields");
            pGender = fashionFieldsObj != null
                    ? fashionFieldsObj.optInt("gender", trainerFashionObj.optInt("gender", 0))
                    : trainerFashionObj.optInt("gender", 0);
            if (fashionFieldsObj != null) {
                pSkin = fashionFieldsObj.optInt("skin", pSkin);
                pHairColor = fashionFieldsObj.optInt("hair_color", pHairColor);
                pContactColor = fashionFieldsObj.optInt("contact_color", pContactColor);
                pHat = fashionFieldsObj.optInt("hat", pHat);
                pTop = fashionFieldsObj.optInt("top", pTop);
            }
        }

        // Portrait + subtle right-edge dusk scrim blend
        FrameLayout portraitHost = new FrameLayout(activity);
        ImageView portraitIv = new ImageView(activity);
        boolean useCustomArtwork = cfg.customTrainerPortrait && PokeZTheme.hasCustomTrainerPortrait(activity);
        if (useCustomArtwork) {
            portraitIv.setScaleType(ImageView.ScaleType.CENTER_CROP);
            portraitIv.setImageDrawable(PokeZTheme.trainerPortraitDrawable(activity));
        } else {
            portraitHost.setBackground(PokeZTheme.trainerPortraitBackdropDrawable(activity));
            final String fashionJson = fashionFieldsObj != null ? fashionFieldsObj.toString() : "";
            Bitmap cachedPortrait = PokeZSprites.cachedTrainerPortraitBitmap(fashionJson, 220, 300, 14);
            if (cachedPortrait != null) {
                PokeZTheme.bindBottomFitPortraitBitmap(portraitIv, cachedPortrait);
            } else {
                portraitIv.setScaleType(ImageView.ScaleType.CENTER_CROP);
                portraitIv.setImageDrawable(PokeZTheme.trainerPortraitDrawable(
                        activity, false, pGender, pSkin, pHairColor, pContactColor, pHat, pTop));
                PokeZSprites.postModelTask(() -> {
                    Bitmap rendered = PokeZSprites.trainerPortraitBitmap(activity, fashionJson, 220, 300, 14);
                    if (rendered != null) {
                        activity.runOnUiThread(() -> PokeZTheme.bindBottomFitPortraitBitmap(portraitIv, rendered));
                    }
                });
            }
        }
        portraitHost.addView(portraitIv, new FrameLayout.LayoutParams(-1, -1));

        View portraitScrim = new View(activity);
        portraitScrim.setBackground(new GradientDrawable(
                GradientDrawable.Orientation.LEFT_RIGHT,
                new int[]{0x001b2b52, 0x001b2b52, 0xd8232d58}));
        portraitHost.addView(portraitScrim, new FrameLayout.LayoutParams(-1, -1));
        heroSplit.addView(portraitHost, new LinearLayout.LayoutParams(0, -1, 0.92f));

        // High-contrast Trainer metadata right column
        LinearLayout infoCol = new LinearLayout(activity);
        infoCol.setOrientation(LinearLayout.VERTICAL);
        infoCol.setGravity(Gravity.CENTER_VERTICAL);
        infoCol.setPadding(dp(12), dp(8), dp(12), dp(8));

        TextView nameTv = txt("Name: " + name, 16.5f, 0xffffffff, true);
        nameTv.setSingleLine(true);
        nameTv.setEllipsize(TextUtils.TruncateAt.END);
        nameTv.setShadowLayer(3f, 0f, 1f, 0xbb000000);
        infoCol.addView(nameTv);

        TextView tidTv = txt("ID: " + String.format(Locale.ROOT, "%05d", tid), 13.5f, 0xffe2e8f0, true);
        tidTv.setPadding(0, dp(3), 0, 0);
        tidTv.setShadowLayer(3f, 0f, 1f, 0xbb000000);
        infoCol.addView(tidTv);

        TextView moneyTv = txt("Money: ₽" + String.format(Locale.US, "%,d", money), 13.5f, 0xfffde047, true);
        moneyTv.setPadding(0, dp(3), 0, 0);
        moneyTv.setShadowLayer(3f, 0f, 1f, 0xbb000000);
        infoCol.addView(moneyTv);

        String fourthLine = !playTimeStr.isEmpty()
                ? ("Play Time: " + playTimeStr)
                : ("Badges: " + badgeCount + " / 8");
        TextView timeTv = txt(fourthLine, 13.5f, 0xffe2e8f0, true);
        timeTv.setPadding(0, dp(3), 0, 0);
        timeTv.setShadowLayer(3f, 0f, 1f, 0xbb000000);
        infoCol.addView(timeTv);

        TextView dexTv = txt("Pokédex: " + caughtSet.size() + " Caught / " + seenSet.size() + " Seen",
                11.5f, 0xff93c5fd, true);
        dexTv.setPadding(0, dp(5), 0, 0);
        dexTv.setShadowLayer(2f, 0f, 1f, 0xaa000000);
        infoCol.addView(dexTv);

        LinearLayout dexProg = PokeZTheme.expBarView(activity, caughtSet.size() / 721f, 5);
        LinearLayout.LayoutParams dplp = new LinearLayout.LayoutParams(-1, dp(5));
        dplp.topMargin = dp(4);
        infoCol.addView(dexProg, dplp);

        heroSplit.addView(infoCol, new LinearLayout.LayoutParams(0, -1, 1.08f));
        heroBox.addView(heroSplit, new FrameLayout.LayoutParams(-1, -1));

        LinearLayout.LayoutParams hblp = wide
                ? new LinearLayout.LayoutParams(-1, 0, 1f)
                : new LinearLayout.LayoutParams(-1, dp(190));
        hblp.setMargins(dp(10), dp(10), dp(10), dp(8));
        profileCard.addView(heroBox, hblp);

        // Bottom Mahogany & Crimson Velvet 2x4 Kalos Badge Case + interactive slot status footer
        final TextView badgeHintTv = txt(formatBadgeSelectionHint(badgeCount, badgeMask), 11f, 0xffcbd5e1, true);
        badgeHintTv.setGravity(Gravity.CENTER);
        badgeHintTv.setSingleLine(true);
        badgeHintTv.setEllipsize(TextUtils.TruncateAt.END);
        badgeHintTv.setPadding(dp(10), dp(4), dp(10), dp(8));

        final int fBadgeCount = badgeCount;
        final int fBadgeMask = badgeMask;
        KalosBadgeCaseView badgeCase = new KalosBadgeCaseView(activity, fBadgeMask, selectedBadgeIdx, idx -> {
            selectedBadgeIdx = idx;
            badgeHintTv.setText(formatBadgeSelectionHint(fBadgeCount, fBadgeMask));
        });
        LinearLayout.LayoutParams bclp = new LinearLayout.LayoutParams(-1, -2);
        bclp.setMargins(dp(10), 0, dp(10), dp(2));
        profileCard.addView(badgeCase, bclp);
        profileCard.addView(badgeHintTv);

        leftPane.addView(profileCard, wide
                ? new LinearLayout.LayoutParams(-1, -1)
                : new LinearLayout.LayoutParams(-1, -2));

        // =====================================================================
        // RIGHT 50%: Standalone Crisp-Light System, Save & Scrollable Options
        // =====================================================================
        LinearLayout rightPane = new LinearLayout(activity);
        rightPane.setOrientation(LinearLayout.VERTICAL);
        rightPane.setBackground(PokeZTheme.glassPanel(activity, 0xfff6f9fd, 0xffe6eef7, 0x6638bdf8, 1, 14));
        rightPane.setClipToOutline(true);

        TextView sysHdr = txt("System & Save", 19f, 0xff0f172a, true);
        sysHdr.setPadding(dp(18), dp(13), dp(18), dp(9));
        rightPane.addView(sysHdr);

        // Prominent Gen 6 Bevel SAVE GAME button
        TextView saveBtn = txt("SAVE GAME", 16f, 0xff0f172a, true);
        saveBtn.setGravity(Gravity.CENTER);
        saveBtn.setMinimumHeight(dp(48));
        saveBtn.setPadding(dp(22), dp(8), dp(22), dp(8));
        saveBtn.setElevation(dp(2));
        saveBtn.setBackground(PokeZTheme.lightBevelButton(activity, 0xffffffff, 0xffe2eaf4, 0xff94a3b8, 12));
        PokeZTheme.setLeftIcon(activity, saveBtn, PokeZTheme.ICON_SAVE, 18, 8);
        saveBtn.setOnClickListener(v -> {
            PokeZSfx.playDecide();
            dismissWithoutCallback();
            callbacks.onClassic3dsAction(51);
        });
        LinearLayout.LayoutParams sblp = new LinearLayout.LayoutParams(-1, -2);
        sblp.setMargins(dp(18), dp(2), dp(18), dp(8));
        rightPane.addView(saveBtn, sblp);

        // Restart Game & Quit to Library right beneath Save Game
        LinearLayout powerRow = new LinearLayout(activity);
        powerRow.setOrientation(LinearLayout.HORIZONTAL);
        LinearLayout.LayoutParams prlp = new LinearLayout.LayoutParams(-1, -2);
        prlp.setMargins(dp(18), 0, dp(18), dp(10));

        TextView restartBtn = txt("↻ Restart Game", 12.5f, 0xff1e3a8a, true);
        restartBtn.setGravity(Gravity.CENTER);
        restartBtn.setMinimumHeight(dp(38));
        restartBtn.setBackground(PokeZTheme.lightBevelButton(activity, 0xffffffff, 0xffe2eaf4, 0xff94a3b8, 10));
        restartBtn.setOnClickListener(v -> {
            PokeZSfx.playDecide();
            dismissWithoutCallback();
            callbacks.onRestartGame();
        });
        powerRow.addView(restartBtn, new LinearLayout.LayoutParams(0, -2, 1f));

        TextView quitBtn = txt("✕ Quit to Library", 12.5f, 0xffb91c1c, true);
        quitBtn.setGravity(Gravity.CENTER);
        quitBtn.setMinimumHeight(dp(38));
        quitBtn.setBackground(PokeZTheme.lightBevelButton(activity, 0xffffffff, 0xfffee2e2, 0xfffca5a5, 10));
        quitBtn.setOnClickListener(v -> {
            PokeZSfx.playCancel();
            dismissWithoutCallback();
            callbacks.onQuitToLibrary();
        });
        LinearLayout.LayoutParams qlp = new LinearLayout.LayoutParams(0, -2, 1f);
        qlp.setMarginStart(dp(8));
        powerRow.addView(quitBtn, qlp);
        rightPane.addView(powerRow, prlp);

        // Shaded Edge-to-Edge Current Stats Strip
        View statsTopDiv = new View(activity);
        statsTopDiv.setBackgroundColor(0xffcbd5e1);
        rightPane.addView(statsTopDiv, new LinearLayout.LayoutParams(-1, Math.max(1, dp(1))));

        LinearLayout statsBand = new LinearLayout(activity);
        statsBand.setOrientation(LinearLayout.VERTICAL);
        statsBand.setBackgroundColor(0xffe2eaf4);
        statsBand.setPadding(dp(18), dp(10), dp(18), dp(10));

        TextView csTitle = txt("Current Stats", 14f, 0xff0f172a, true);
        csTitle.setPadding(0, 0, 0, dp(5));
        statsBand.addView(csTitle);

        LinearLayout csRow1 = new LinearLayout(activity);
        csRow1.setGravity(Gravity.CENTER_VERTICAL);
        TextView locTv = txt(loc, 14.5f, 0xff1e293b, true);
        locTv.setSingleLine(true);
        locTv.setEllipsize(TextUtils.TruncateAt.END);
        csRow1.addView(locTv, new LinearLayout.LayoutParams(0, -2, 1f));
        String rightStat1 = !playTimeStr.isEmpty() ? playTimeStr : ("Cap Lv." + cap);
        csRow1.addView(txt(rightStat1, 14.5f, 0xff334155, true));
        statsBand.addView(csRow1);

        LinearLayout csRow2 = new LinearLayout(activity);
        csRow2.setGravity(Gravity.CENTER_VERTICAL);
        csRow2.setPadding(0, dp(3), 0, 0);
        csRow2.addView(txt(badgeCount + (badgeCount == 1 ? " Badge" : " Badges"), 13.5f, 0xff1e293b, false),
                new LinearLayout.LayoutParams(0, -2, 1f));
        csRow2.addView(txt("Pokédex " + caughtSet.size() + "/721", 13.5f, 0xff334155, false));
        statsBand.addView(csRow2);

        rightPane.addView(statsBand);

        View statsBotDiv = new View(activity);
        statsBotDiv.setBackgroundColor(0xffcbd5e1);
        rightPane.addView(statsBotDiv, new LinearLayout.LayoutParams(-1, Math.max(1, dp(1))));

        // Scrollable Inline In-Game & Audio Options List (no old 3DS screen!)
        if (liveHudObj != null && liveHudObj.optBoolean("config_valid", false)) {
            hasGameConfig = true;
            currentGameConfigRaw = liveHudObj.optInt("config_raw", currentGameConfigRaw);
        }
        GameSettings loadedGs = null;
        try {
            if (!titleId.isEmpty()) loadedGs = GameSettings.load(activity, titleId);
        } catch (Exception ignored) {
        }
        final GameSettings gs = loadedGs;

        ScrollView optScroll = new ScrollView(activity);
        optScroll.setVerticalScrollBarEnabled(true);
        LinearLayout optCol = new LinearLayout(activity);
        optCol.setOrientation(LinearLayout.VERTICAL);
        optCol.setPadding(0, dp(4), 0, dp(8));

        TextView sfHdr = txt("SAVE LOCATION (PKFORGE)", 10.5f, 0xff475569, true);
        sfHdr.setPadding(dp(18), dp(8), dp(18), dp(4));
        optCol.addView(sfHdr);

        saveFolderValTv = addInlineOptionRow(
                optCol, "Save Folder", SaveManager.describeShortFolder(activity),
                valTv -> callbacks.onOpenSaveFolder());

        addInlineOptionRow(
                optCol, "Sync PC → Pokédex", "Register Caught",
                valTv -> {
                    PokeZCompanion.nativeSyncPcToPokedexLive();
                    Toast.makeText(activity,
                            "Registering Party & PC Box Pokémon as Caught in Pokédex…",
                            Toast.LENGTH_SHORT).show();
                });

        addInlineOptionRow(
                optCol, "Hook Test Tracker", "View / Export",
                valTv -> PokeZHookTrackerDialog.show(activity, p));

        TextView inGameHdr = txt("IN-GAME OPTIONS", 10.5f, 0xff475569, true);
        inGameHdr.setPadding(dp(18), dp(10), dp(18), dp(4));
        optCol.addView(inGameHdr);

        // 1. Text Speed (bits 0..1: 0=Slow, 1=Normal, 2=Fast)
        addInlineOptionRow(optCol, "Text Speed", formatTextSpeedLabel(currentGameConfigRaw), valTv -> {
            int cur = Math.min(2, currentGameConfigRaw & 0x3);
            int next = (cur + 1) % 3;
            int updated = (currentGameConfigRaw & ~0x3) | next;
            applyLiveGameConfigBitfield(updated);
            valTv.setText(formatTextSpeedLabel(updated));
        });

        // 2. Battle Scene (bit 2: 0=On, 1=Off)
        addInlineOptionRow(optCol, "Battle Scene", formatBattleSceneLabel(currentGameConfigRaw), valTv -> {
            int next = ((currentGameConfigRaw >> 2) & 0x1) == 0 ? 1 : 0;
            int updated = (currentGameConfigRaw & ~(1 << 2)) | (next << 2);
            applyLiveGameConfigBitfield(updated);
            valTv.setText(formatBattleSceneLabel(updated));
        });

        // 3. Battle Style (bit 3: 0=Switch, 1=Set)
        addInlineOptionRow(optCol, "Battle Style", formatBattleStyleLabel(currentGameConfigRaw), valTv -> {
            int next = ((currentGameConfigRaw >> 3) & 0x1) == 0 ? 1 : 0;
            int updated = (currentGameConfigRaw & ~(1 << 3)) | (next << 3);
            applyLiveGameConfigBitfield(updated);
            valTv.setText(formatBattleStyleLabel(updated));
        });

        // 4. Button Mode (bits 13..14: 0=Default, 1=L=A, 2=No L/R)
        addInlineOptionRow(optCol, "Button Mode", formatButtonModeLabel(currentGameConfigRaw), valTv -> {
            int cur = Math.min(2, (currentGameConfigRaw >> 13) & 0x3);
            int next = (cur + 1) % 3;
            int updated = (currentGameConfigRaw & ~(0x3 << 13)) | (next << 13);
            applyLiveGameConfigBitfield(updated);
            valTv.setText(formatButtonModeLabel(updated));
        });

        // 5. Battle Background (bits 8..12: 0..14)
        addInlineOptionRow(optCol, "Battle Background", formatBattleBgLabel(currentGameConfigRaw), valTv -> {
            int cur = Math.min(14, (currentGameConfigRaw >> 8) & 0x1F);
            int next = (cur + 1) % 15;
            int updated = (currentGameConfigRaw & ~(0x1F << 8)) | (next << 8);
            applyLiveGameConfigBitfield(updated);
            valTv.setText(formatBattleBgLabel(updated));
        });

        // 6. Forced Save (bit 15: 0=Save, 1=Don't Save)
        addInlineOptionRow(optCol, "Forced Save", formatForcedSaveLabel(currentGameConfigRaw), valTv -> {
            int next = ((currentGameConfigRaw >> 15) & 0x1) == 0 ? 1 : 0;
            int updated = (currentGameConfigRaw & ~(1 << 15)) | (next << 15);
            applyLiveGameConfigBitfield(updated);
            valTv.setText(formatForcedSaveLabel(updated));
        });

        TextView audioHdr = txt("AUDIO", 10.5f, 0xff475569, true);
        audioHdr.setPadding(dp(18), dp(12), dp(18), dp(4));
        optCol.addView(audioHdr);

        // 7. Audio (live mute toggle synced with AAudio output & GameSettings)
        final boolean[] audioMutedState = {gs != null && gs.flag("mute")};
        final float audioVol = gs != null ? gs.number("volume") : 1.0f;
        addInlineOptionRow(optCol, "Audio", formatAudioLabel(audioMutedState[0], audioVol), valTv -> {
            boolean nextMuted = !audioMutedState[0];
            audioMutedState[0] = nextMuted;
            PokeZCompanion.nativeSetLiveAudioMute(nextMuted);
            if (gs != null && !titleId.isEmpty()) {
                try {
                    gs.values.put("mute", nextMuted);
                    gs.save(activity);
                } catch (Exception ignored) {
                }
            }
            valTv.setText(formatAudioLabel(nextMuted, audioVol));
        });

        optScroll.addView(optCol);
        rightPane.addView(optScroll, wide
                ? new LinearLayout.LayoutParams(-1, 0, 1f)
                : new LinearLayout.LayoutParams(-1, dp(280)));

        // Bottom Utility Bar (Gameplay / QoL + Trainer Wardrobe)
        View utilTopDiv = new View(activity);
        utilTopDiv.setBackgroundColor(0xffcbd5e1);
        rightPane.addView(utilTopDiv, new LinearLayout.LayoutParams(-1, Math.max(1, dp(1))));

        LinearLayout utilRow = new LinearLayout(activity);
        utilRow.setOrientation(LinearLayout.HORIZONTAL);
        utilRow.setPadding(dp(18), dp(10), dp(18), dp(12));

        TextView pzSettingsBtn = txt("Gameplay / QoL", 13.5f, 0xff0f172a, true);
        pzSettingsBtn.setGravity(Gravity.CENTER);
        pzSettingsBtn.setMinimumHeight(dp(42));
        pzSettingsBtn.setBackground(PokeZTheme.lightBevelButton(activity, 0xffffffff, 0xffe2eaf4, 0xff94a3b8, 10));
        pzSettingsBtn.setOnClickListener(v -> {
            dismissWithoutCallback();
            callbacks.onOpenCompanion(PokeZCompanion.TAB_GAMEPLAY);
        });
        utilRow.addView(pzSettingsBtn, new LinearLayout.LayoutParams(0, -2, 1f));

        TextView wardBtn = txt("Trainer Wardrobe", 13.5f, 0xff0f172a, true);
        wardBtn.setGravity(Gravity.CENTER);
        wardBtn.setMinimumHeight(dp(42));
        wardBtn.setBackground(PokeZTheme.lightBevelButton(activity, 0xffffffff, 0xffe2eaf4, 0xff94a3b8, 10));
        wardBtn.setOnClickListener(v -> {
            dismissWithoutCallback();
            callbacks.onOpenWardrobe();
        });
        LinearLayout.LayoutParams wlp = new LinearLayout.LayoutParams(0, -2, 1f);
        wlp.setMarginStart(dp(10));
        utilRow.addView(wardBtn, wlp);
        rightPane.addView(utilRow);

        if (wide) {
            outer.addView(leftPane, new LinearLayout.LayoutParams(0, -1, 1.02f));
            LinearLayout.LayoutParams rlp = new LinearLayout.LayoutParams(0, -1, 0.98f);
            rlp.setMarginStart(dp(12));
            outer.addView(rightPane, rlp);
        } else {
            outer.addView(leftPane, new LinearLayout.LayoutParams(-1, -2));
            LinearLayout.LayoutParams rlp = new LinearLayout.LayoutParams(-1, -2);
            rlp.topMargin = dp(10);
            outer.addView(rightPane, rlp);
        }

        bodyHost.addView(outer, wide
                ? new LinearLayout.LayoutParams(-1, 0, 1f)
                : new LinearLayout.LayoutParams(-1, -2));
    }

    private void applyLiveGameConfigBitfield(int updatedRaw) {
        currentGameConfigRaw = updatedRaw;
        hasGameConfig = true;
        PokeZCompanion.nativeSetLiveGameConfig(updatedRaw);
        if (liveHudObj != null) {
            try {
                liveHudObj.put("config_valid", true);
                liveHudObj.put("config_raw", updatedRaw);
            } catch (Exception ignored) {
            }
        }
    }

    private static String formatTextSpeedLabel(int raw) {
        int ts = raw & 0x3;
        return ts == 0 ? "Slow" : (ts == 1 ? "Normal" : "Fast");
    }

    private static String formatBattleSceneLabel(int raw) {
        return ((raw >> 2) & 0x1) == 0 ? "On" : "Off";
    }

    private static String formatBattleStyleLabel(int raw) {
        return ((raw >> 3) & 0x1) == 0 ? "Switch" : "Set";
    }

    private static String formatButtonModeLabel(int raw) {
        int bm = (raw >> 13) & 0x3;
        return bm == 1 ? "L = A" : (bm == 2 ? "No L/R" : "Default");
    }

    private static String formatBattleBgLabel(int raw) {
        int bg = Math.min(14, (raw >> 8) & 0x1F);
        return bg == 0 ? "Default" : ("Design " + (bg + 1));
    }

    private static String formatForcedSaveLabel(int raw) {
        return ((raw >> 15) & 0x1) == 0 ? "Save" : "Don't Save";
    }

    private static String formatAudioLabel(boolean muted, float vol) {
        if (muted || vol <= 0.01f) return "Muted";
        if (vol >= 0.99f) return "Stereo";
        return "Stereo " + Math.round(vol * 100f) + "%";
    }

    private String formatBadgeSelectionHint(int badgeCount, int badgeMask) {
        if (selectedBadgeIdx >= 0 && selectedBadgeIdx < 8) {
            boolean won = (badgeMask & (1 << selectedBadgeIdx)) != 0;
            return (won ? "✓ " : "") + GYM_BADGE_NAMES[selectedBadgeIdx]
                    + " · Leader " + GYM_LEADERS[selectedBadgeIdx]
                    + " (" + GYM_CITIES[selectedBadgeIdx] + ")"
                    + (won ? "" : " · Not Earned");
        }
        return "Tap any badge slot for Gym info · " + badgeCount + "/8 Badges Earned";
    }

    private TextView addInlineOptionRow(LinearLayout parent, String label, String initialValue, InlineOptionHandler onClick) {
        LinearLayout row = new LinearLayout(activity);
        row.setOrientation(LinearLayout.HORIZONTAL);
        row.setGravity(Gravity.CENTER_VERTICAL);
        row.setMinimumHeight(dp(46));
        row.setPadding(dp(18), dp(7), dp(16), dp(7));

        TextView lblTv = txt(label, 15f, 0xff0f172a, false);
        row.addView(lblTv, new LinearLayout.LayoutParams(0, -2, 1f));

        TextView valTv = txt(initialValue, 14.5f, 0xff1d4ed8, true);
        row.addView(valTv);

        TextView chevTv = txt("  ›", 18f, 0xff64748b, true);
        row.addView(chevTv);

        row.setOnClickListener(v -> onClick.onTap(valTv));
        parent.addView(row);

        View div = new View(activity);
        div.setBackgroundColor(0xffcbd5e1);
        LinearLayout.LayoutParams dlp = new LinearLayout.LayoutParams(-1, Math.max(1, dp(1)));
        dlp.setMargins(dp(18), 0, dp(18), 0);
        parent.addView(div, dlp);
        return valTv;
    }

    /** Aspect-locked Mahogany & Crimson Velvet Kalos Badge Case with 8 cutout-aligned badge slots. */
    private static final class KalosBadgeCaseView extends FrameLayout {
        private static final float CASE_ASPECT = 916f / 484f; // exact trimmed badge_case_kalos.png ratio
        private static final float[] SLOT_CX = {
            0.1496f, 0.3816f, 0.6135f, 0.8444f,
            0.1496f, 0.3805f, 0.6130f, 0.8444f
        };
        private static final float[] SLOT_CY = {
            0.2820f, 0.2820f, 0.2882f, 0.2820f,
            0.7118f, 0.7159f, 0.7118f, 0.7118f
        };

        interface OnBadgeClick {
            void onTap(int badgeIdx);
        }

        private final View[] slotViews = new View[8];
        private int selectedSlotIdx = -1;

        KalosBadgeCaseView(Context ctx, int badgeMask, int initialSelectedIdx, OnBadgeClick onTap) {
            super(ctx);
            this.selectedSlotIdx = initialSelectedIdx;
            ImageView caseBg = new ImageView(ctx);
            caseBg.setScaleType(ImageView.ScaleType.FIT_XY);
            caseBg.setImageDrawable(PokeZTheme.badgeCaseDrawable(ctx));
            addView(caseBg, new LayoutParams(-1, -1));

            for (int i = 0; i < 8; i++) {
                final int idx = i;
                boolean won = (badgeMask & (1 << idx)) != 0;
                View slotView;
                if (won) {
                    ImageView badgeIv = new ImageView(ctx);
                    badgeIv.setScaleType(ImageView.ScaleType.FIT_CENTER);
                    badgeIv.setImageDrawable(PokeZTheme.gymBadgeDrawable(ctx, idx, true));
                    slotView = badgeIv;
                } else {
                    // Transparent hitbox so the embossed crimson velvet cutout remains untouched
                    slotView = new View(ctx);
                }
                slotView.setClickable(true);
                slotView.setFocusable(true);
                slotView.setOnClickListener(v -> {
                    selectedSlotIdx = idx;
                    updateSelectionRings(ctx);
                    onTap.onTap(idx);
                });
                slotViews[i] = slotView;
                addView(slotView, new LayoutParams(0, 0));
            }
            updateSelectionRings(ctx);
        }

        private void updateSelectionRings(Context ctx) {
            int strokePx = Math.max(2, Math.round(1.5f * ctx.getResources().getDisplayMetrics().density));
            for (int i = 0; i < 8; i++) {
                View v = slotViews[i];
                if (v == null) continue;
                if (i == selectedSlotIdx) {
                    GradientDrawable ring = new GradientDrawable();
                    ring.setShape(GradientDrawable.OVAL);
                    ring.setColor(0x1ffde047);
                    ring.setStroke(strokePx, 0xcceab308);
                    v.setBackground(ring);
                } else {
                    v.setBackground(null);
                }
            }
        }

        @Override
        protected void onMeasure(int widthMeasureSpec, int heightMeasureSpec) {
            int wMode = MeasureSpec.getMode(widthMeasureSpec);
            int wSize = MeasureSpec.getSize(widthMeasureSpec);
            int hMode = MeasureSpec.getMode(heightMeasureSpec);
            int hSize = MeasureSpec.getSize(heightMeasureSpec);

            if (wMode != MeasureSpec.UNSPECIFIED && wSize > 0) {
                int finalW = wSize;
                int finalH = Math.round(wSize / CASE_ASPECT);
                if (hMode != MeasureSpec.UNSPECIFIED && hSize > 0 && finalH > hSize) {
                    finalH = hSize;
                    finalW = Math.round(hSize * CASE_ASPECT);
                }
                super.onMeasure(
                        MeasureSpec.makeMeasureSpec(finalW, MeasureSpec.EXACTLY),
                        MeasureSpec.makeMeasureSpec(finalH, MeasureSpec.EXACTLY));
                int side = Math.round(Math.min(0.205f * finalW, 0.380f * finalH));
                int sideSpec = MeasureSpec.makeMeasureSpec(Math.max(1, side), MeasureSpec.EXACTLY);
                for (View v : slotViews) {
                    if (v != null) v.measure(sideSpec, sideSpec);
                }
                return;
            }
            super.onMeasure(widthMeasureSpec, heightMeasureSpec);
        }

        @Override
        protected void onLayout(boolean changed, int left, int top, int right, int bottom) {
            super.onLayout(changed, left, top, right, bottom);
            int cw = right - left;
            int ch = bottom - top;
            if (cw <= 0 || ch <= 0) return;
            int side = Math.round(Math.min(0.205f * cw, 0.380f * ch));
            for (int i = 0; i < 8; i++) {
                View v = slotViews[i];
                if (v == null) continue;
                int cx = Math.round(SLOT_CX[i] * cw);
                int cy = Math.round(SLOT_CY[i] * ch);
                int sl = cx - side / 2;
                int st = cy - side / 2;
                v.layout(sl, st, sl + side, st + side);
            }
        }
    }
}
