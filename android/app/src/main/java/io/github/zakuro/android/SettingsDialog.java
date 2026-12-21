package io.github.zakuro.android;

import android.app.*;
import android.content.*;
import android.content.res.ColorStateList;
import android.graphics.Typeface;
import android.graphics.drawable.GradientDrawable;
import android.text.InputFilter;
import android.text.TextUtils;
import android.view.*;
import android.widget.*;
import org.json.*;
import java.io.*;
import java.util.*;
import java.util.function.BooleanSupplier;

/**
 * Modernized Gen 6 Dark-Glass 3-Tab Settings Modal (GRAPHICS & PRESETS | EMULATION & CONTROLS | AUDIO & SYSTEM)
 * with inline segmented controls, gamepad L/R tab switching, and full host-contract compatibility.
 */
final class SettingsDialog {
    private static final Set<String> HIDDEN_SETTINGS = new HashSet<>(Arrays.asList(
        "dual_display", "layout", "swap_screens", "external_stretch",
        "screen_gap", "small_screen",
        "top_x", "top_y", "top_size", "bottom_x", "bottom_y", "bottom_size",
        "show_pause_button", "right_stick", "cursor_speed"
    ));
    private static final Set<String> HIDDEN_BINDINGS = new HashSet<>(Arrays.asList(
        "swap_screens", "cycle_layout", "pause_menu",
        "quick_save", "quick_load", "screenshot"
    ));
    private static final Set<String> GRAPHICS_PRIMARY_KEYS = new HashSet<>(Arrays.asList(
        "show_fps", "show_battery", "show_clock"
    ));
    private static final String[] TAB_TITLES = {
        "GRAPHICS & PRESETS",
        "EMULATION & CONTROLS",
        "AUDIO & SYSTEM"
    };

    private final Activity activity;
    private final File version;
    private final GameSettings settings;
    private final String title;
    private final Palette p;
    private final Runnable saved, closed, repair, textures, mods;
    private final boolean inGame, defaults; // defaults: the All games page, no version and no file actions
    private boolean saving;
    private Dialog rootDialog;
    private int activeTab = 0;
    private String draftName;
    private final Button[] tabButtons = new Button[3];
    private LinearLayout rootRows;
    private ScrollView rootScroll;

    static void show(Activity activity, String id, File version, String title, boolean inGame,
                     Runnable saved, Runnable closed, Runnable repair, Runnable textures, Runnable mods) {
        new SettingsDialog(activity, id, version, title, inGame, saved, closed, repair, textures, mods).root();
    }

    private SettingsDialog(Activity activity, String id, File version, String title, boolean inGame,
                           Runnable saved, Runnable closed, Runnable repair, Runnable textures, Runnable mods) {
        this.activity = activity; this.version = version; this.title = title; this.inGame = inGame;
        this.saved = saved; this.closed = closed; this.repair = repair; this.textures = textures; this.mods = mods;
        this.settings = GameSettings.load(activity, id);
        this.defaults = GameSettings.DEFAULTS.equals(id);
        this.p = new Palette(activity);
        this.draftName = settings.name.isEmpty() && !defaults ? (title == null ? "" : title) : settings.name;
    }

    private int dp(int value) { return Math.round(value * activity.getResources().getDisplayMetrics().density); }
    private int dp(float value) { return Math.round(value * activity.getResources().getDisplayMetrics().density); }

    private LinearLayout column() {
        LinearLayout content = new LinearLayout(activity); content.setOrientation(LinearLayout.VERTICAL);
        content.setPadding(dp(20), dp(8), dp(20), dp(16)); content.setBackgroundColor(p.raised); return content;
    }
    private TextView text(String message, boolean secondary) {
        TextView view = new TextView(activity); view.setText(message); view.setTextColor(secondary ? p.muted : p.ink);
        view.setTextSize(secondary ? 16 : 17); view.setPadding(0, dp(6), 0, dp(10)); return view;
    }
    private TextView heading(String message) {
        TextView view = text(message, false); view.setTextColor(p.accent); view.setTextSize(17); view.setAccessibilityHeading(true); return view;
    }
    private View legend(String spec) { View chips = p.legend(spec); chips.setPadding(0, dp(6), 0, dp(10)); return chips; }
    private Button button(String label) {
        Button button = new Button(activity); button.setText(label); button.setTextColor(p.ink); button.setTextSize(16);
        button.setAllCaps(false); button.setMinHeight(dp(52)); button.setGravity(Gravity.START | Gravity.CENTER_VERTICAL);
        button.setPadding(dp(14), dp(12), dp(14), dp(12));
        button.setBackground(p.row());
        return button;
    }
    private void focusRing(View view) { view.setBackground(p.row()); }
    private void addButton(LinearLayout content, Button button) {
        LinearLayout.LayoutParams size = new LinearLayout.LayoutParams(-1, -2); size.setMargins(0, dp(5), 0, dp(5)); content.addView(button, size);
    }
    private AlertDialog.Builder dialog(String heading, LinearLayout content) {
        ScrollView scroll = new ScrollView(activity); scroll.setFillViewport(true); scroll.setTag("page"); scroll.addView(content);
        return new AlertDialog.Builder(activity, p.dialogTheme()).setTitle(heading).setView(scroll);
    }
    private void show(AlertDialog dialog) { show(dialog, null, false); }
    private void show(AlertDialog dialog, BooleanSupplier dirty) { show(dialog, dirty, false); }
    private void focusCancel(AlertDialog dialog) { Button cancel = dialog.getButton(DialogInterface.BUTTON_NEGATIVE); cancel.post(cancel::requestFocusFromTouch); }
    private static void focusFirst(ViewGroup content) {
        for (int i = 0; i < content.getChildCount(); i++) {
            View child = content.getChildAt(i);
            if (child.isFocusable() && child.isEnabled() && child.getVisibility() == View.VISIBLE) { child.post(child::requestFocusFromTouch); return; }
        }
    }
    /** Choice lists open on the checked row. */
    private void choices(AlertDialog dialog, int checked) {
        show(dialog); ListView list = dialog.getListView();
        list.post(() -> { list.requestFocusFromTouch(); list.setSelection(Math.max(0, checked)); });
    }
    private String snapshot(GameSettings s, String name) { return s.json() + "|" + name + "|" + s.resolution + "|" + s.textures + "|" + s.driver; }
    private void confirm(String heading, String message, String yes, String no, Runnable action) {
        AlertDialog ask = new AlertDialog.Builder(activity, p.dialogTheme()).setTitle(heading).setMessage(message)
            .setPositiveButton(yes, (d, w) -> action.run()).setNegativeButton(no, null).create();
        show(ask, null, true); focusCancel(ask);
    }
    /** Cancel and B close at once, or ask first when the draft differs from where it started. */
    private void leave(Dialog dialog, BooleanSupplier dirty) {
        if (dirty != null && dirty.getAsBoolean()) confirm("Discard changes?", "Changes you made here will be lost.", "Discard", "Keep editing", dialog::cancel);
        else dialog.cancel();
    }
    private void show(AlertDialog dialog, BooleanSupplier dirty, boolean destructive) {
        dialog.setOnShowListener(d -> {
            if (dirty != null) {
                dialog.setCanceledOnTouchOutside(false);
                dialog.getButton(DialogInterface.BUTTON_NEGATIVE).setOnClickListener(v -> leave(dialog, dirty));
            }
            p.dialog(dialog, destructive);
            ListView list = dialog.getListView();
            if (list != null) list.setSelector(p.row());
            dialog.getWindow().setSoftInputMode(WindowManager.LayoutParams.SOFT_INPUT_STATE_ALWAYS_HIDDEN);
        });
        View[] pressed = new View[1];
        dialog.setOnKeyListener((d, code, event) -> {
            if (code == KeyEvent.KEYCODE_BUTTON_A) {
                if (event.getAction() == KeyEvent.ACTION_DOWN && event.getRepeatCount() == 0) pressed[0] = dialog.getCurrentFocus();
                if (event.getAction() == KeyEvent.ACTION_UP) {
                    ListView items = dialog.getListView();
                    int selected = items == null ? -1 : items.getSelectedItemPosition();
                    View target = pressed[0]; pressed[0] = null;
                    if (selected >= 0 && items.hasFocus()) items.performItemClick(items.getSelectedView(), selected, items.getItemIdAtPosition(selected));
                    else if (target != null && target.isAttachedToWindow() && target.isEnabled()) {
                        if (target instanceof EditText) { target.requestFocus(); activity.getSystemService(android.view.inputmethod.InputMethodManager.class).showSoftInput(target, 0); }
                        else target.performClick();
                    }
                }
                return true;
            }
            Button positive = dialog.getButton(DialogInterface.BUTTON_POSITIVE);
            if (code == KeyEvent.KEYCODE_BUTTON_START && positive != null) {
                if (event.getAction() == KeyEvent.ACTION_UP && !destructive) positive.performClick();
                return true;
            }
            if (code == KeyEvent.KEYCODE_BUTTON_L1 || code == KeyEvent.KEYCODE_BUTTON_R1) {
                ScrollView page = dialog.getWindow().getDecorView().findViewWithTag("page");
                if (page == null) return false;
                if (event.getAction() == KeyEvent.ACTION_UP) page.pageScroll(code == KeyEvent.KEYCODE_BUTTON_L1 ? View.FOCUS_UP : View.FOCUS_DOWN);
                return true;
            }
            if (code == KeyEvent.KEYCODE_BUTTON_X) {
                View focus = dialog.getCurrentFocus();
                if (focus == null) return false;
                if (event.getAction() == KeyEvent.ACTION_UP) focus.performLongClick();
                return true;
            }
            if (code == KeyEvent.KEYCODE_BUTTON_B || code == KeyEvent.KEYCODE_BACK) {
                if (event.getAction() == KeyEvent.ACTION_UP) {
                    WindowInsets insets = dialog.getWindow().getDecorView().getRootWindowInsets();
                    if (insets != null && insets.isVisible(WindowInsets.Type.ime())) dialog.getWindow().getInsetsController().hide(WindowInsets.Type.ime());
                    else leave(dialog, dirty);
                }
                return true;
            }
            return false;
        });
        dialog.show();
    }

    /** Ask add or replace when the game already has mods, then open the folder picker. */
    private void importMod() {
        if (!GameImport.hasMods(version, settings.id)) { GameImport.addToMods = false; mods.run(); return; }
        AlertDialog ask = new AlertDialog.Builder(activity, p.dialogTheme()).setTitle("Import mod for " + title)
            .setMessage("This game already has mods. Add the new mod on top of them (its files win where they overlap), or replace them?")
            .setPositiveButton("Add to current mods", (d, w) -> { GameImport.addToMods = true; mods.run(); })
            .setNegativeButton("Replace current mods", (d, w) -> { GameImport.addToMods = false; mods.run(); })
            .setNeutralButton("Cancel", null).create();
        show(ask);
    }

    /** The parts of the game's mods, one Remove each, and Remove all. */
    private void mods() {
        LinearLayout content = column(); content.addView(legend("A Remove · B Back · L/R Page"));
        AlertDialog[] list = new AlertDialog[1];
        for (String part : GameImport.modParts(version, settings.id)) {
            String label = GameImport.modPartLabel(part);
            Button remove = button("Remove " + label + " · " + String.format(Locale.ROOT, "%.1f MB", GameImport.size(GameImport.modsDir(version, settings.id), part) / 1048576.0));
            remove.setOnClickListener(v -> { list[0].dismiss(); removeMods(label, part); }); addButton(content, remove);
        }
        Button all = button("Remove all mods"); all.setOnClickListener(v -> { list[0].dismiss(); removeMods("all mods", GameImport.MOD_PARTS); }); addButton(content, all);
        list[0] = dialog("Mods · " + title, content).setNegativeButton("Back", null).create(); show(list[0]); focusFirst(content);
    }

    private void removeMods(String what, String... parts) {
        confirm("Remove " + what + " for " + title + "?", "Deletes it from the mods imported for this game. Other mod parts, its texture pack, ROM and saves are kept.", "Remove", "Cancel", () -> {
            String id = settings.id;
            new Thread(() -> {
                String failure = null;
                try { GameImport.removeMods(activity, id, parts); }
                catch (Exception e) { failure = e.getMessage() == null ? "Could not remove the mods." : e.getMessage(); }
                String result = failure;
                activity.runOnUiThread(() -> {
                    Toast.makeText(activity, result == null ? "Mods removed." : result, Toast.LENGTH_LONG).show();
                    if (result == null && rootDialog != null) closeAll();
                });
            }, "remove-mods").start();
        });
    }

    /** Cheats change a file the game reads at start, so not while an import or a game is running. */
    private boolean cheatsBlocked() {
        if (inGame) return false;
        String why = activity instanceof Launcher && ((Launcher) activity).busy() ? "An import is running. Wait for it to finish, then try again."
                : StorageDialog.gameRunning(activity) ? "A game is open. Exit it to the library (not just Home), then try again." : null;
        if (why != null) Toast.makeText(activity, why, Toast.LENGTH_LONG).show();
        return why != null;
    }

    private void removeAddons() {
        if (cheatsBlocked()) return;
        confirm("Remove updates and DLC for " + title + "?", "Deletes the update, DLC and Download Play files imported for this game. The game, its mods, cheats and saves are kept.", "Remove", "Cancel", () -> {
            try { GameImport.removeAddons(activity, settings.id); Toast.makeText(activity, "Updates and DLC removed.", Toast.LENGTH_LONG).show(); closeAll(); }
            catch (Exception e) { Toast.makeText(activity, e.getMessage() == null ? "Could not remove the files." : e.getMessage(), Toast.LENGTH_LONG).show(); }
        });
    }

    /** A name and code lines typed in; on Add the cheat file gains it and an open list is shown again. */
    private void addCheat(AlertDialog openList) {
        LinearLayout content = column();
        EditText name = new EditText(activity); name.setSingleLine(true); name.setHint("Name, like Infinite money"); name.setTextColor(p.ink); name.setMinHeight(dp(48));
        name.setFilters(new InputFilter[]{new InputFilter.LengthFilter(64)}); content.addView(name);
        EditText codes = new EditText(activity); codes.setHint("0123ABCD 0123ABCD, one per line"); codes.setTextColor(p.ink); codes.setMinLines(4);
        codes.setInputType(android.text.InputType.TYPE_CLASS_TEXT | android.text.InputType.TYPE_TEXT_FLAG_MULTI_LINE | android.text.InputType.TYPE_TEXT_FLAG_CAP_CHARACTERS); content.addView(codes);
        content.addView(text("Cheats change the game's memory and can damage a save. Back up the save first.", true));
        name.requestFocus();
        AlertDialog ask = dialog("Add cheat · " + title, content).setPositiveButton("Add", null).setNegativeButton("Cancel", null).create();
        show(ask);
        ask.getButton(DialogInterface.BUTTON_POSITIVE).setOnClickListener(v -> {
            try {
                GameImport.addCheat(activity, settings.id, name.getText().toString(), codes.getText().toString());
                if (activity instanceof Game) ((Game) activity).reloadCheats();
                ask.dismiss(); if (openList != null) openList.dismiss();
                Toast.makeText(activity, inGame ? "Cheat added and on." : "Cheat added. It applies the next time the game starts.", Toast.LENGTH_LONG).show();
                cheats();
            } catch (Exception e) { Toast.makeText(activity, e.getMessage() == null ? "Could not add the cheat." : e.getMessage(), Toast.LENGTH_LONG).show(); }
        });
    }

    private void removeCheats() {
        if (cheatsBlocked()) return;
        confirm("Remove cheats for " + title + "?", "Deletes the cheat file imported for this game. Its mods, texture pack, ROM and saves are kept. What a cheat already changed in a save stays there.", "Remove", "Cancel", () -> {
            String id = settings.id;
            new Thread(() -> {
                String failure = null;
                try { GameImport.removeCheats(activity, id); }
                catch (Exception e) { failure = e.getMessage() == null ? "Could not remove the cheats." : e.getMessage(); }
                String result = failure;
                activity.runOnUiThread(() -> {
                    Toast.makeText(activity, result == null ? "Cheats removed." : result, Toast.LENGTH_LONG).show();
                    if (result == null && rootDialog != null) closeAll();
                });
            }, "remove-cheats").start();
        });
    }

    /** One switch per cheat in the game's file; each change rewrites its marker line at once. */
    private void cheats() {
        if (cheatsBlocked()) return;
        String text; try { text = GameImport.readCheats(version, settings.id); } catch (IOException e) { text = null; }
        if (text == null) { Toast.makeText(activity, "This game has no readable cheat file.", Toast.LENGTH_LONG).show(); return; }
        LinearLayout content = column(); content.addView(legend("A Switch · B Back · L/R Page"));
        content.addView(text("Cheats change the game's memory and can damage a save. Back up the save first. " + (inGame ? "A switch applies at once." : "Changes apply the next time the game starts."), true));
        List<String> names = GameImport.cheatNames(text);
        AlertDialog[] list = new AlertDialog[1];
        Button add = button("Add cheat…"); add.setOnClickListener(v -> addCheat(list[0])); addButton(content, add);
        for (String name : names.subList(0, Math.min(names.size(), 200))) {
            Switch use = toggle(name, GameImport.cheatEnabled(text, name));
            use.setOnCheckedChangeListener((button, checked) -> {
                try { GameImport.switchCheat(activity, settings.id, name, checked); if (activity instanceof Game) ((Game) activity).reloadCheats(); }
                catch (Exception e) { Toast.makeText(activity, e.getMessage() == null ? "Could not save the cheat." : e.getMessage(), Toast.LENGTH_LONG).show(); list[0].dismiss(); }
            });
            content.addView(use);
        }
        if (names.size() > 200) content.addView(text("Showing the first 200 of " + names.size() + " cheats.", true));
        list[0] = dialog("Cheats · " + title, content).setNegativeButton("Back", null).create(); show(list[0]); focusFirst(content);
    }

    // =========================================================================
    // REDESIGNED GEN 6 DARK-GLASS 3-TAB MODAL
    // =========================================================================
    private void root() {
        final String startSnapshot = snapshot(settings, draftName.trim());
        final BooleanSupplier dirty = () -> !startSnapshot.equals(snapshot(settings, draftName.trim()));

        android.util.DisplayMetrics dm = activity.getResources().getDisplayMetrics();
        boolean wide = dm.widthPixels >= dp(580);
        int modalW = Math.min(dp(860), Math.round(dm.widthPixels * 0.90f));
        int modalH = Math.round(dm.heightPixels * (wide ? 0.90f : 0.94f));

        FrameLayout scrim = new FrameLayout(activity);
        scrim.setBackgroundColor(0x99040a14);

        LinearLayout modal = new LinearLayout(activity);
        modal.setOrientation(LinearLayout.VERTICAL);
        modal.setBackground(PokeZTheme.settingsModalBg(activity));
        modal.setPadding(dp(18), dp(14), dp(18), dp(14));

        // 1. Header Row: Cyan Gear Badge + Title/Subtitle + Controller Legend
        LinearLayout header = new LinearLayout(activity);
        header.setOrientation(LinearLayout.HORIZONTAL);
        header.setGravity(Gravity.CENTER_VERTICAL);
        header.setPadding(dp(2), 0, dp(2), dp(10));

        header.addView(PokeZTheme.settingsGearBadgeView(activity, 36));

        LinearLayout titleCol = new LinearLayout(activity);
        titleCol.setOrientation(LinearLayout.VERTICAL);
        TextView hdrTitle = glassText(defaults ? "DEFAULT SETTINGS" : "GAME SETTINGS", 16.5f, 0xffffffff, true);
        hdrTitle.setLetterSpacing(0.03f);
        titleCol.addView(hdrTitle);

        String sub = defaults
                ? "All games · Baseline configuration"
                : (title + " • Game ID: " + settings.id);
        TextView hdrSub = glassText(sub, 11.5f, 0xff93c5fd, false);
        hdrSub.setSingleLine(true);
        hdrSub.setEllipsize(TextUtils.TruncateAt.END);
        titleCol.addView(hdrSub);

        LinearLayout.LayoutParams tclp = new LinearLayout.LayoutParams(0, -2, 1f);
        tclp.setMarginStart(dp(12));
        header.addView(titleCol, tclp);

        if (wide) {
            LinearLayout legendRow = new LinearLayout(activity);
            legendRow.setOrientation(LinearLayout.HORIZONTAL);
            legendRow.setGravity(Gravity.CENTER_VERTICAL);
            String[][] chips = {{"A", "Select"}, {"B", "Back"}, {"START", "Save"}, {"L/R", "Page"}};
            for (int i = 0; i < chips.length; i++) {
                LinearLayout chip = PokeZTheme.keycapChip(activity, chips[i][0], chips[i][1]);
                LinearLayout.LayoutParams clp = new LinearLayout.LayoutParams(-2, -2);
                if (i > 0) clp.setMarginStart(dp(10));
                legendRow.addView(chip, clp);
            }
            header.addView(legendRow);
        }
        modal.addView(header);

        // 2. Top 3 Hardware Tabs ([L] | GRAPHICS & PRESETS | EMULATION & CONTROLS | AUDIO & SYSTEM | [R])
        LinearLayout tabTrack = new LinearLayout(activity);
        tabTrack.setOrientation(LinearLayout.HORIZONTAL);
        tabTrack.setGravity(Gravity.CENTER_VERTICAL);
        tabTrack.setBackground(PokeZTheme.settingsSegmentTrackBg(activity));
        tabTrack.setPadding(dp(5), dp(4), dp(5), dp(4));

        View leftBumper = PokeZTheme.keycapChip(activity, "L", null);
        leftBumper.setPadding(dp(4), dp(2), dp(6), dp(2));
        leftBumper.setOnClickListener(v -> selectTab((activeTab + 2) % 3));
        tabTrack.addView(leftBumper);

        for (int i = 0; i < 3; i++) {
            final int idx = i;
            Button tabBtn = new Button(activity);
            tabBtn.setText(TAB_TITLES[i]);
            tabBtn.setAllCaps(false);
            tabBtn.setTextSize(wide ? 12f : 10.5f);
            tabBtn.setSingleLine(true);
            tabBtn.setEllipsize(TextUtils.TruncateAt.END);
            tabBtn.setStateListAnimator(null);
            tabBtn.setMinimumHeight(dp(36));
            tabBtn.setPadding(dp(8), dp(6), dp(8), dp(6));
            tabBtn.setOnClickListener(v -> selectTab(idx));
            tabButtons[i] = tabBtn;
            LinearLayout.LayoutParams tblp = new LinearLayout.LayoutParams(0, dp(36), 1f);
            tblp.setMarginStart(dp(4));
            tabTrack.addView(tabBtn, tblp);
        }

        View rightBumper = PokeZTheme.keycapChip(activity, "R", null);
        rightBumper.setPadding(dp(6), dp(2), dp(4), dp(2));
        rightBumper.setOnClickListener(v -> selectTab((activeTab + 1) % 3));
        LinearLayout.LayoutParams rblp = new LinearLayout.LayoutParams(-2, -2);
        rblp.setMarginStart(dp(4));
        tabTrack.addView(rightBumper, rblp);

        LinearLayout.LayoutParams trackLp = new LinearLayout.LayoutParams(-1, -2);
        trackLp.bottomMargin = dp(10);
        modal.addView(tabTrack, trackLp);

        // 3. Scrollable Tab Content Area
        rootScroll = new ScrollView(activity);
        rootScroll.setFillViewport(true);
        rootScroll.setVerticalScrollBarEnabled(true);
        rootRows = new LinearLayout(activity);
        rootRows.setOrientation(LinearLayout.VERTICAL);
        rootRows.setPadding(0, dp(2), dp(2), dp(6));
        rootScroll.addView(rootRows);
        modal.addView(rootScroll, new LinearLayout.LayoutParams(-1, 0, 1f));

        // 4. Bottom Action Bar (Save for next start | Cancel | Save & restart)
        LinearLayout footer = new LinearLayout(activity);
        footer.setOrientation(LinearLayout.HORIZONTAL);
        footer.setGravity(Gravity.CENTER_VERTICAL);
        footer.setPadding(0, dp(10), 0, 0);

        Button saveNextBtn = new Button(activity);
        saveNextBtn.setText("Save for next start");
        saveNextBtn.setAllCaps(false);
        saveNextBtn.setTextSize(13f);
        saveNextBtn.setTypeface(Typeface.DEFAULT_BOLD);
        saveNextBtn.setTextColor(0xffe2e8f0);
        saveNextBtn.setStateListAnimator(null);
        saveNextBtn.setMinimumHeight(dp(42));
        saveNextBtn.setPadding(dp(16), dp(8), dp(16), dp(8));
        saveNextBtn.setBackground(PokeZTheme.glassPanel(activity, 0xff162942, 0xff0d1b2e, 0xff3b5b82, 1, 9));
        saveNextBtn.setVisibility(inGame ? View.VISIBLE : View.GONE);
        footer.addView(saveNextBtn);

        footer.addView(new View(activity), new LinearLayout.LayoutParams(0, 1, 1f));

        Button cancelBtn = new Button(activity);
        cancelBtn.setText("Cancel");
        cancelBtn.setAllCaps(false);
        cancelBtn.setTextSize(13f);
        cancelBtn.setTypeface(Typeface.DEFAULT_BOLD);
        cancelBtn.setTextColor(0xffe2e8f0);
        cancelBtn.setStateListAnimator(null);
        cancelBtn.setMinimumHeight(dp(42));
        cancelBtn.setPadding(dp(18), dp(8), dp(18), dp(8));
        cancelBtn.setBackground(PokeZTheme.glassPanel(activity, 0xff162942, 0xff0d1b2e, 0xff3b5b82, 1, 9));
        footer.addView(cancelBtn);

        Button saveBtn = new Button(activity);
        saveBtn.setText(inGame ? "Save & restart" : "Save");
        saveBtn.setAllCaps(false);
        saveBtn.setTextSize(13.5f);
        saveBtn.setTypeface(Typeface.DEFAULT_BOLD);
        saveBtn.setTextColor(0xffffffff);
        saveBtn.setStateListAnimator(null);
        saveBtn.setMinimumHeight(dp(42));
        saveBtn.setPadding(dp(20), dp(8), dp(20), dp(8));
        saveBtn.setBackground(PokeZTheme.battleGlossCmd(activity, 0xff38bdf8, 0xff1d6fe8, 0xff164fb8, 0xff93c5fd, 9));
        LinearLayout.LayoutParams sblp = new LinearLayout.LayoutParams(-2, -2);
        sblp.setMarginStart(dp(10));
        footer.addView(saveBtn, sblp);
        modal.addView(footer);

        FrameLayout.LayoutParams mlp = new FrameLayout.LayoutParams(modalW, modalH, Gravity.CENTER);
        scrim.addView(modal, mlp);

        Dialog dialog = PokeZTheme.createFullscreenDialog(activity, scrim, 0x99040a14);
        rootDialog = dialog;
        activeRoot = this;
        dialog.setCanceledOnTouchOutside(false);
        dialog.setOnDismissListener(d -> {
            if (activeRoot == this) activeRoot = null;
            if (!saving && closed != null) closed.run();
        });

        saveNextBtn.setOnClickListener(v -> {
            settings.name = draftName.trim();
            try {
                settings.save(activity);
                dialog.dismiss();
            } catch (RuntimeException e) {
                Toast.makeText(activity, "Settings could not be saved. Please try again.", Toast.LENGTH_LONG).show();
            }
        });
        saveBtn.setOnClickListener(v -> {
            settings.name = draftName.trim();
            try {
                settings.save(activity);
                saving = true;
                dialog.dismiss();
                if (saved != null) saved.run();
            } catch (RuntimeException e) {
                Toast.makeText(activity, "Settings could not be saved. Please try again.", Toast.LENGTH_LONG).show();
            }
        });
        cancelBtn.setOnClickListener(v -> leave(dialog, dirty));

        final View[] pressed = new View[1];
        dialog.setOnKeyListener((d, code, event) -> {
            if (code == KeyEvent.KEYCODE_BUTTON_A) {
                if (event.getAction() == KeyEvent.ACTION_DOWN && event.getRepeatCount() == 0) {
                    pressed[0] = dialog.getCurrentFocus();
                }
                if (event.getAction() == KeyEvent.ACTION_UP) {
                    View target = pressed[0];
                    pressed[0] = null;
                    if (target != null && target.isAttachedToWindow() && target.isEnabled()) {
                        if (target instanceof EditText) {
                            target.requestFocus();
                            activity.getSystemService(android.view.inputmethod.InputMethodManager.class).showSoftInput(target, 0);
                        } else {
                            target.performClick();
                        }
                    }
                }
                return true;
            }
            if (code == KeyEvent.KEYCODE_BUTTON_START) {
                if (event.getAction() == KeyEvent.ACTION_UP) saveBtn.performClick();
                return true;
            }
            if (code == KeyEvent.KEYCODE_BUTTON_L1 || code == KeyEvent.KEYCODE_BUTTON_R1) {
                if (event.getAction() == KeyEvent.ACTION_UP) {
                    int step = code == KeyEvent.KEYCODE_BUTTON_L1 ? -1 : 1;
                    selectTab((activeTab + step + 3) % 3);
                }
                return true;
            }
            if (code == KeyEvent.KEYCODE_BUTTON_B || code == KeyEvent.KEYCODE_BACK) {
                if (event.getAction() == KeyEvent.ACTION_UP) {
                    Window w = dialog.getWindow();
                    WindowInsets insets = w != null ? w.getDecorView().getRootWindowInsets() : null;
                    if (insets != null && insets.isVisible(WindowInsets.Type.ime()) && w.getInsetsController() != null) {
                        w.getInsetsController().hide(WindowInsets.Type.ime());
                    } else {
                        leave(dialog, dirty);
                    }
                }
                return true;
            }
            return false;
        });

        dialog.show();
        PokeZTheme.applyFullscreenWindow(dialog.getWindow(), 0x99040a14);
        if (dialog.getWindow() != null) {
            dialog.getWindow().clearFlags(
                    WindowManager.LayoutParams.FLAG_NOT_FOCUSABLE
                            | WindowManager.LayoutParams.FLAG_ALT_FOCUSABLE_IM);
            dialog.getWindow().setSoftInputMode(
                    WindowManager.LayoutParams.SOFT_INPUT_ADJUST_PAN
                            | WindowManager.LayoutParams.SOFT_INPUT_STATE_ALWAYS_HIDDEN);
        }

        styleTabs();
        fillRoot(rootRows);
        PokeZTheme.applyTreeFont(activity, modal);
        PokeZTheme.makeClickablesInteractive(modal);
        PokeZTheme.animateDialogEnter(modal);
        focusFirst(rootRows);
    }

    private void selectTab(int idx) {
        if (idx < 0 || idx > 2) return;
        activeTab = idx;
        styleTabs();
        if (rootScroll != null) rootScroll.scrollTo(0, 0);
        if (rootRows != null) {
            rootRows.removeAllViews();
            fillRoot(rootRows);
            PokeZTheme.applyTreeFont(activity, rootRows);
            PokeZTheme.makeClickablesInteractive(rootRows);
        }
    }

    private void styleTabs() {
        for (int i = 0; i < 3; i++) {
            Button b = tabButtons[i];
            if (b == null) continue;
            boolean sel = i == activeTab;
            if (sel) {
                b.setBackground(PokeZTheme.settingsSegmentActiveBg(activity));
                b.setTextColor(0xffffffff);
                b.setTypeface(Typeface.DEFAULT_BOLD);
            } else {
                b.setBackground(null);
                b.setTextColor(0xff94a3b8);
                b.setTypeface(Typeface.DEFAULT);
            }
        }
    }

    private TextView glassText(String msg, float sp, int color, boolean bold) {
        TextView tv = new TextView(activity);
        tv.setText(msg);
        tv.setTextColor(color);
        PokeZTheme.applyFont(activity, tv, sp, bold);
        if (bold && (color == 0xffffffff || color == 0xfff8fafc)) {
            PokeZTheme.applyTextShadow(activity, tv);
        }
        return tv;
    }

    private TextView glassSectionHeading(String titleText) {
        TextView tv = glassText(titleText, 11.5f, 0xff7dd3fc, true);
        tv.setLetterSpacing(0.08f);
        tv.setPadding(dp(2), dp(10), 0, dp(4));
        return tv;
    }

    private LinearLayout glassOptionCard(String titleText, String helpText, View rightControl) {
        LinearLayout card = new LinearLayout(activity);
        card.setOrientation(LinearLayout.HORIZONTAL);
        card.setGravity(Gravity.CENTER_VERTICAL);
        card.setBackground(PokeZTheme.settingsOptionCardBg(activity));
        card.setPadding(dp(14), dp(11), dp(14), dp(11));

        LinearLayout textCol = new LinearLayout(activity);
        textCol.setOrientation(LinearLayout.VERTICAL);
        TextView titleTv = glassText(titleText, 14f, 0xffffffff, true);
        textCol.addView(titleTv);
        if (helpText != null && !helpText.isEmpty()) {
            TextView subTv = glassText(helpText, 11.5f, 0xff94a3b8, false);
            subTv.setPadding(0, dp(2), 0, 0);
            textCol.addView(subTv);
        }
        LinearLayout.LayoutParams tlp = new LinearLayout.LayoutParams(0, -2, 1f);
        if (rightControl != null) tlp.setMarginEnd(dp(12));
        card.addView(textCol, tlp);

        if (rightControl != null) card.addView(rightControl);
        LinearLayout.LayoutParams clp = new LinearLayout.LayoutParams(-1, -2);
        clp.topMargin = dp(7);
        card.setLayoutParams(clp);
        card.setTag("card");
        return card;
    }

    private Switch cyanSwitch(boolean checked, boolean enabled) {
        Switch sw = new Switch(activity);
        sw.setChecked(checked);
        sw.setEnabled(enabled);
        PokeZTheme.styleKalosSwitch(activity, sw);
        if (!enabled) sw.setAlpha(0.45f);
        return sw;
    }

    private String presetValueText(boolean pack) {
        int now = settings.preset(pack);
        return now < 0 ? "Custom" : GameSettings.PRESETS[now];
    }

    /** Populates the active tab content inside rootRows. */
    private void fillRoot(LinearLayout rows) {
        if (activeTab == 0) fillGraphicsTab(rows);
        else if (activeTab == 1) fillEmulationTab(rows);
        else fillAudioSystemTab(rows);
    }

    private void fillGraphicsTab(LinearLayout rows) {
        // Notice banner matching media_1796846577672_55286206.jpg
        LinearLayout notice = new LinearLayout(activity);
        notice.setBackground(PokeZTheme.settingsNoticeBannerBg(activity));
        notice.setPadding(dp(14), dp(10), dp(14), dp(10));
        String noticeMsg = defaults
                ? "Every game uses these defaults unless its own settings override them."
                : inGame
                        ? "Changes apply after Save & restart. In-game saves are preserved; unsaved progress restarts. Clock and battery switch without a restart."
                        : "Settings are saved for this game and apply the next time you play. Settings marked Changed differ from All games.";
        notice.addView(glassText(noticeMsg, 12f, 0xffcbd5e1, false));
        rows.addView(notice, new LinearLayout.LayoutParams(-1, -2));

        final boolean pack = !defaults && GameSettings.hasTextures(version, settings.id);

        // 1. Preset Inline Stepper Card (< [Balanced] >)
        LinearLayout presetStepper = new LinearLayout(activity);
        presetStepper.setOrientation(LinearLayout.HORIZONTAL);
        presetStepper.setGravity(Gravity.CENTER_VERTICAL);
        presetStepper.setBackground(PokeZTheme.settingsSegmentTrackBg(activity));
        presetStepper.setPadding(dp(3), dp(3), dp(3), dp(3));

        final TextView presetValTv = glassText(presetValueText(pack), 13f, 0xffffffff, true);
        presetValTv.setGravity(Gravity.CENTER);
        presetValTv.setBackground(PokeZTheme.settingsSegmentActiveBg(activity));
        presetValTv.setPadding(dp(16), dp(6), dp(16), dp(6));

        TextView prevArrow = glassText("◀", 11.5f, 0xffcbd5e1, true);
        prevArrow.setPadding(dp(10), dp(6), dp(10), dp(6));
        prevArrow.setOnClickListener(v -> {
            int cur = settings.preset(pack);
            int next = cur < 0 ? 1 : (cur + 2) % GameSettings.PRESETS.length;
            settings.preset(next);
            refreshRoot();
        });

        TextView nextArrow = glassText("▶", 11.5f, 0xffcbd5e1, true);
        nextArrow.setPadding(dp(10), dp(6), dp(10), dp(6));
        nextArrow.setOnClickListener(v -> {
            int cur = settings.preset(pack);
            int next = cur < 0 ? 1 : (cur + 1) % GameSettings.PRESETS.length;
            settings.preset(next);
            refreshRoot();
        });

        presetValTv.setOnClickListener(v -> {
            String[] shown = {
                "Battery · 1×, 30 FPS, original textures",
                "Balanced · 2×, 60 FPS, HD textures",
                "Quality · 3×, 60 FPS, HD textures"
            };
            int now = settings.preset(pack);
            AlertDialog list = new AlertDialog.Builder(activity, p.dialogTheme()).setTitle("Preset")
                    .setSingleChoiceItems(shown, now, (d, which) -> {
                        settings.preset(which); d.dismiss(); refreshRoot();
                    }).setNegativeButton("Cancel", null).create();
            choices(list, now);
        });

        presetStepper.addView(prevArrow);
        presetStepper.addView(presetValTv);
        presetStepper.addView(nextArrow);
        LinearLayout presetCard = glassOptionCard(
                "Preset",
                "Sets resolution, HD textures, frame rate cap, and frame interpolation at once. Change any of them afterwards.",
                presetStepper);
        presetCard.setTag("preset");
        rows.addView(presetCard);

        // 2. Rendering resolution Segmented Pill Card (0.5x | 1x | 2x • Changed | 3x | 4x | 5x)
        LinearLayout resStrip = new LinearLayout(activity);
        resStrip.setOrientation(LinearLayout.HORIZONTAL);
        resStrip.setGravity(Gravity.CENTER_VERTICAL);
        resStrip.setBackground(PokeZTheme.settingsSegmentTrackBg(activity));
        resStrip.setPadding(dp(3), dp(3), dp(3), dp(3));

        final int[] resVals = {0, 1, 2, 3, 4, 5};
        final TextView[] resPills = new TextView[resVals.length];
        Runnable styleResPills = () -> {
            for (int i = 0; i < resVals.length; i++) {
                boolean sel = settings.resolution == resVals[i];
                String base = GameSettings.resolutionName(resVals[i]);
                resPills[i].setText(sel && settings.changedResolution() ? base + " • Changed" : base);
                if (sel) {
                    resPills[i].setBackground(PokeZTheme.settingsSegmentActiveBg(activity));
                    resPills[i].setTextColor(0xffffffff);
                    resPills[i].setTypeface(Typeface.DEFAULT_BOLD);
                } else {
                    resPills[i].setBackground(null);
                    resPills[i].setTextColor(0xffcbd5e1);
                    resPills[i].setTypeface(Typeface.DEFAULT);
                }
            }
        };
        for (int i = 0; i < resVals.length; i++) {
            final int val = resVals[i];
            TextView pill = glassText(GameSettings.resolutionName(val), 12f, 0xffcbd5e1, false);
            pill.setGravity(Gravity.CENTER);
            pill.setPadding(dp(10), dp(6), dp(10), dp(6));
            pill.setOnClickListener(v -> {
                settings.resolution = val;
                styleResPills.run();
                presetValTv.setText(presetValueText(pack));
            });
            resPills[i] = pill;
            resStrip.addView(pill);
        }
        styleResPills.run();
        LinearLayout resCard = glassOptionCard(
                "Rendering resolution",
                "4× and 5× need much more GPU memory and can slow the game.",
                resStrip);
        resCard.setTag("resolution");
        rows.addView(resCard);

        // 3. HD texture pack (optional)
        if (!defaults) {
            Switch packSw = cyanSwitch(pack && settings.textures, pack);
            packSw.setOnCheckedChangeListener((b, checked) -> {
                settings.textures = checked;
                presetValTv.setText(presetValueText(pack));
            });
            LinearLayout packCard = glassOptionCard(
                    "HD texture pack (optional)",
                    pack ? "Uses the imported pack. Higher resolutions and large textures use more GPU memory."
                         : "No texture pack attached. Original textures are used. Import a pack under Game files if you want one.",
                    packSw);
            packCard.setAlpha(pack ? 1f : 0.72f);
            if (pack) packCard.setOnClickListener(v -> packSw.toggle());
            rows.addView(packCard);
        }

        // 4. Primary On-screen HUD Switches (Show FPS, Show battery level, Show clock)
        for (String key : new String[]{"show_fps", "show_battery", "show_clock"}) {
            GameSettings.Setting s = findSetting(key);
            if (s != null) addGlassControlCard(rows, settings, s, presetValTv, pack);
        }

        // 5. Remaining non-hidden Display settings
        rows.addView(glassSectionHeading("MORE DISPLAY & PICTURE"));
        for (GameSettings.Setting s : GameSettings.ALL) {
            if (!"Display".equals(s.group) || HIDDEN_SETTINGS.contains(s.key) || GRAPHICS_PRIMARY_KEYS.contains(s.key)) {
                continue;
            }
            addGlassControlCard(rows, settings, s, presetValTv, pack);
        }
        updateConditionalVisibility(rows, settings);
    }

    private void fillEmulationTab(LinearLayout rows) {
        rows.addView(glassSectionHeading("PERFORMANCE & FRAME PACING"));
        for (GameSettings.Setting s : GameSettings.ALL) {
            if (!"Performance".equals(s.group) || HIDDEN_SETTINGS.contains(s.key)) continue;
            if (defaults && "custom_driver".equals(s.key)) continue;
            addGlassControlCard(rows, settings, s, null, false);
            if ("frame_generation_flow".equals(s.key)) {
                if (activity instanceof Launcher) {
                    addGlassActionCard(rows, "Import your Lossless.dll…", losslessState(),
                            () -> ((Launcher) activity).importLossless());
                } else {
                    addGlassActionCard(rows, "Lossless Scaling",
                            "Import Lossless.dll from the game's Settings in the launcher. " + losslessState(), null);
                }
            }
        }
        if (!defaults) {
            addGlassActionCard(rows, "Select Vulkan driver…",
                    settings.driver.isEmpty() ? "Using system Vulkan driver (unless custom selected below)" : "Selected driver ID: " + settings.driver.substring(0, 8),
                    () -> pickVulkanDriver(settings));
        }

        rows.addView(glassSectionHeading("CONTROLS & BUTTON MAPPING"));
        for (GameSettings.Setting s : GameSettings.ALL) {
            if (!"Controls".equals(s.group) || HIDDEN_SETTINGS.contains(s.key)) continue;
            addGlassControlCard(rows, settings, s, null, false);
        }
        addGlassActionCard(rows, "Controller button mapping…",
                settings.changedBindings() ? "Custom controller mappings active" : "Customize physical controller button bindings",
                () -> group("Button mapping"));
        addGlassActionCard(rows, "Reset touch controls to defaults",
                "Restore show/hide touch controls defaults",
                () -> {
                    for (GameSettings.Setting s : GameSettings.ALL) {
                        if ("touch_controls".equals(s.key) || "touch_auto_hide".equals(s.key)) {
                            settings.values.put(s.key, settings.inherited(s));
                        }
                    }
                    refreshRoot();
                    Toast.makeText(activity, "Touch-control defaults restored in this draft", Toast.LENGTH_SHORT).show();
                });

        rows.addView(glassSectionHeading("DEVICE MOTION & GYROSCOPE"));
        for (GameSettings.Setting s : GameSettings.ALL) {
            if (!"Motion".equals(s.group) || HIDDEN_SETTINGS.contains(s.key)) continue;
            addGlassControlCard(rows, settings, s, null, false);
        }
        updateConditionalVisibility(rows, settings);
    }

    private void fillAudioSystemTab(LinearLayout rows) {
        rows.addView(glassSectionHeading("AUDIO"));
        for (GameSettings.Setting s : GameSettings.ALL) {
            if (!"Audio".equals(s.group) || HIDDEN_SETTINGS.contains(s.key)) continue;
            addGlassControlCard(rows, settings, s, null, false);
        }

        rows.addView(glassSectionHeading("SYSTEM & GAME IDENTITY"));
        for (GameSettings.Setting s : GameSettings.ALL) {
            if (!"System".equals(s.group) || HIDDEN_SETTINGS.contains(s.key)) continue;
            addGlassControlCard(rows, settings, s, null, false);
        }
        if (!defaults) {
            LinearLayout nameCard = new LinearLayout(activity);
            nameCard.setOrientation(LinearLayout.VERTICAL);
            nameCard.setBackground(PokeZTheme.settingsOptionCardBg(activity));
            nameCard.setPadding(dp(14), dp(11), dp(14), dp(11));
            nameCard.addView(glassText("Game name", 14f, 0xffffffff, true));
            nameCard.addView(glassText("Game ID: " + settings.id, 11.5f, 0xff93c5fd, false));

            EditText nameField = new EditText(activity);
            nameField.setText(draftName);
            nameField.setSingleLine(true);
            nameField.setTextColor(0xffffffff);
            nameField.setHintTextColor(0xff64748b);
            nameField.setTextSize(15f);
            nameField.setMinHeight(dp(44));
            nameField.setPadding(dp(10), dp(6), dp(10), dp(6));
            nameField.setBackground(PokeZTheme.settingsSegmentTrackBg(activity));
            nameField.setContentDescription("Game name");
            nameField.setFilters(new InputFilter[]{new InputFilter.LengthFilter(100)});
            nameField.addTextChangedListener(new android.text.TextWatcher() {
                public void beforeTextChanged(CharSequence s, int start, int count, int after) {}
                public void onTextChanged(CharSequence s, int start, int before, int count) {}
                public void afterTextChanged(android.text.Editable s) { draftName = s.toString(); }
            });
            LinearLayout.LayoutParams nlp = new LinearLayout.LayoutParams(-1, -2);
            nlp.topMargin = dp(8);
            nameCard.addView(nameField, nlp);

            LinearLayout.LayoutParams clp = new LinearLayout.LayoutParams(-1, -2);
            clp.topMargin = dp(7);
            rows.addView(nameCard, clp);

            enhancementsGlass(rows, settings);
        }

        rows.addView(glassSectionHeading("SAVE LOCATION & PKFORGE"));
        boolean hasExtFolder = !PokeZConfig.load(activity).externalSaveUri.isEmpty();
        String extSub = hasExtFolder
                ? "Public folder: " + SaveManager.describeSyncedPath(activity, defaults ? null : settings.id)
                : "Internal storage (private) · Pick a public folder for easy PKForge access";
        addGlassActionCard(rows, "Save location folder…", extSub,
                () -> SaveManager.showSaveLocationDialog(
                        activity, p, defaults ? null : settings.id, inGame, SettingsDialog::refreshSaveFolder));

        rows.addView(glassSectionHeading("FILES, CHEATS & ADVANCED"));
        if (!inGame && !defaults) {
            addGlassActionCard(rows, "Game files…",
                    "Import texture packs, mods, cheats, DLC updates, native title.so & Vulkan drivers",
                    this::files);
        }
        if (inGame && version != null && GameImport.cheatsFile(version, settings.id).isFile()) {
            addGlassActionCard(rows, "Cheats…", "Enable, disable, or add cheat codes", this::cheats);
        }
        addGlassActionCard(rows, "Advanced engine settings…",
                "Shader compiler, texture decode, GPU workarounds & low-level timing",
                () -> group("Advanced"));
        if (!defaults) {
            addGlassActionCard(rows, "Use defaults for this game",
                    "Drops this game's overrides so it follows All games defaults",
                    () -> {
                        settings.useDefaults();
                        refreshRoot();
                        Toast.makeText(activity, "This game now follows All games. Save to keep it.", Toast.LENGTH_LONG).show();
                    });
        }
    }

    private static GameSettings.Setting findSetting(String key) {
        for (GameSettings.Setting s : GameSettings.ALL) if (s.key.equals(key)) return s;
        return null;
    }

    private void addGlassActionCard(LinearLayout parent, String titleText, String helpText, Runnable onClick) {
        TextView arrow = null;
        if (onClick != null) {
            arrow = glassText("Open ▸", 12.5f, 0xff93c5fd, true);
            arrow.setBackground(PokeZTheme.settingsSegmentTrackBg(activity));
            arrow.setPadding(dp(12), dp(6), dp(12), dp(6));
        }
        LinearLayout card = glassOptionCard(titleText, helpText, arrow);
        if (onClick != null) {
            card.setFocusable(true);
            card.setOnClickListener(v -> onClick.run());
        }
        parent.addView(card);
    }

    private void addGlassControlCard(
            LinearLayout parent, GameSettings draft, GameSettings.Setting setting,
            TextView presetBadgeTv, boolean hasPack) {
        Object value = draft.values.get(setting.key);
        String helpText = interpreterOnly(setting)
                ? "This game has no native code, so it runs in the interpreter. Add native code under Game files to run it at full speed."
                : setting.help;
        LinearLayout card;

        if (value instanceof Boolean) {
            Switch sw = cyanSwitch((Boolean) value, !interpreterOnly(setting));
            sw.setTag(setting.key);
            card = glassOptionCard(name(draft, setting), helpText, sw);
            if (!interpreterOnly(setting)) {
                card.setFocusable(true);
                card.setOnClickListener(v -> sw.toggle());
                sw.setOnCheckedChangeListener((btn, checked) -> {
                    draft.values.put(setting.key, checked);
                    String rival = "frame_generation".equals(setting.key) ? "interpolate"
                            : "interpolate".equals(setting.key) ? "frame_generation" : null;
                    if (checked && rival != null) {
                        draft.values.put(rival, false);
                        Switch other = parent.findViewWithTag(rival);
                        if (other != null) other.setChecked(false);
                    }
                    if (presetBadgeTv != null) presetBadgeTv.setText(presetValueText(hasPack));
                });
            } else {
                card.setAlpha(0.55f);
            }
        } else if (setting.choices != null) {
            TextView valBtn = glassText(label(setting, (String) value) + " ▾", 12.5f, 0xff93c5fd, true);
            valBtn.setBackground(PokeZTheme.settingsSegmentTrackBg(activity));
            valBtn.setPadding(dp(12), dp(6), dp(12), dp(6));
            card = glassOptionCard(name(draft, setting), helpText, valBtn);
            card.setFocusable(true);
            card.setOnClickListener(v -> {
                String[] names = Arrays.stream(setting.choices).map(choice -> label(setting, choice)).toArray(String[]::new);
                String[] shown = names.clone();
                for (int i = 0; i < shown.length; i++) if (setting.choices[i].equals(draft.inherited(setting))) shown[i] += " (default)";
                int checked = Arrays.asList(setting.choices).indexOf(draft.values.get(setting.key));
                AlertDialog list = new AlertDialog.Builder(activity, p.dialogTheme()).setTitle(setting.label)
                        .setSingleChoiceItems(shown, checked, (d, which) -> {
                            draft.values.put(setting.key, setting.choices[which]);
                            valBtn.setText(names[which] + " ▾");
                            d.dismiss();
                            updateConditionalVisibility(parent, draft);
                        }).setNegativeButton("Cancel", null).create();
                choices(list, checked);
            });
        } else if (isDiscreteNumberSetting(setting.key)) {
            float[] values = discreteValues(setting.key);
            String[] names = discreteNames(setting.key);
            int index = -1;
            for (int i = 0; i < values.length; i++) if (Math.abs(values[i] - draft.number(setting.key)) < 0.01f) index = i;
            TextView valBtn = glassText((index >= 0 ? names[index] : String.valueOf(draft.values.get(setting.key))) + " ▾", 12.5f, 0xff93c5fd, true);
            valBtn.setBackground(PokeZTheme.settingsSegmentTrackBg(activity));
            valBtn.setPadding(dp(12), dp(6), dp(12), dp(6));
            card = glassOptionCard(name(draft, setting), helpText, valBtn);
            card.setFocusable(true);
            card.setOnClickListener(v -> {
                float current = draft.number(setting.key);
                int selected = -1;
                for (int i = 0; i < values.length; i++) if (Math.abs(values[i] - current) < 0.01f) selected = i;
                float initial = ((Number) draft.inherited(setting)).floatValue();
                String[] shown = names.clone();
                for (int i = 0; i < values.length; i++) if (Math.abs(values[i] - initial) < 0.01f) shown[i] += " (default)";
                AlertDialog list = new AlertDialog.Builder(activity, p.dialogTheme()).setTitle(setting.label)
                        .setSingleChoiceItems(shown, selected, (d, which) -> {
                            draft.values.put(setting.key, setting.normalize(values[which]));
                            valBtn.setText(names[which] + " ▾");
                            if (presetBadgeTv != null) presetBadgeTv.setText(presetValueText(hasPack));
                            d.dismiss();
                        }).setNegativeButton("Cancel", null).create();
                choices(list, selected);
            });
        } else if (value instanceof String) {
            card = new LinearLayout(activity);
            card.setOrientation(LinearLayout.VERTICAL);
            card.setBackground(PokeZTheme.settingsOptionCardBg(activity));
            card.setPadding(dp(14), dp(11), dp(14), dp(11));
            card.addView(glassText(name(draft, setting), 14f, 0xffffffff, true));
            if (helpText != null) card.addView(glassText(helpText, 11.5f, 0xff94a3b8, false));
            EditText field = new EditText(activity);
            field.setText((String) value);
            field.setSingleLine(true);
            field.setTextColor(0xffffffff);
            field.setTextSize(14.5f);
            field.setMinHeight(dp(44));
            field.setPadding(dp(10), dp(6), dp(10), dp(6));
            field.setBackground(PokeZTheme.settingsSegmentTrackBg(activity));
            field.setFilters(new InputFilter[]{new InputFilter.LengthFilter(64)});
            if ("room_password".equals(setting.key)) {
                field.setInputType(android.text.InputType.TYPE_CLASS_TEXT | android.text.InputType.TYPE_TEXT_VARIATION_PASSWORD);
            }
            field.addTextChangedListener(new android.text.TextWatcher() {
                public void beforeTextChanged(CharSequence s, int start, int count, int after) {}
                public void onTextChanged(CharSequence s, int start, int before, int count) {}
                public void afterTextChanged(android.text.Editable s) { draft.values.put(setting.key, s.toString()); }
            });
            LinearLayout.LayoutParams flp = new LinearLayout.LayoutParams(-1, -2);
            flp.topMargin = dp(8);
            card.addView(field, flp);
            if ("background_hex".equals(setting.key)) {
                TextView pickBtn = glassText("Pick colour", 12.5f, 0xffffffff, true);
                pickBtn.setPadding(dp(12), dp(7), dp(12), dp(7));
                pickBtn.setBackground(PokeZTheme.glossButton(activity, 0xff2563eb, 0xff1d4ed8, 0xff60a5fa, 8));
                pickBtn.setOnClickListener(v -> pickColour(field));
                LinearLayout.LayoutParams plp = new LinearLayout.LayoutParams(-2, -2);
                plp.topMargin = dp(8);
                card.addView(pickBtn, plp);
            }
            LinearLayout.LayoutParams clp = new LinearLayout.LayoutParams(-1, -2);
            clp.topMargin = dp(7);
            card.setLayoutParams(clp);
        } else {
            float step = setting.max <= 1 ? 0.05f : setting.max - setting.min >= 10 ? 1f : "cursor_speed".equals(setting.key) ? 0.1f : 0.25f;
            card = new LinearLayout(activity);
            card.setOrientation(LinearLayout.VERTICAL);
            card.setBackground(PokeZTheme.settingsOptionCardBg(activity));
            card.setPadding(dp(14), dp(11), dp(14), dp(11));
            LinearLayout hdr = new LinearLayout(activity);
            hdr.setGravity(Gravity.CENTER_VERTICAL);
            hdr.addView(glassText(name(draft, setting), 14f, 0xffffffff, true), new LinearLayout.LayoutParams(0, -2, 1f));
            TextView valTv = glassText(format(setting, draft.number(setting.key)), 13f, 0xff7dd3fc, true);
            hdr.addView(valTv);
            card.addView(hdr);
            if (helpText != null) card.addView(glassText(helpText, 11.5f, 0xff94a3b8, false));

            SeekBar slider = new SeekBar(activity);
            slider.setProgressTintList(ColorStateList.valueOf(0xff38bdf8));
            slider.setProgressBackgroundTintList(ColorStateList.valueOf(0xff334155));
            slider.setThumbTintList(ColorStateList.valueOf(0xffe0f2fe));
            slider.setMax(Math.round((setting.max - setting.min) / step));
            slider.setProgress(Math.round((draft.number(setting.key) - setting.min) / step));
            slider.setKeyProgressIncrement(1);
            slider.setOnSeekBarChangeListener(new SeekBar.OnSeekBarChangeListener() {
                public void onProgressChanged(SeekBar bar, int progress, boolean user) {
                    if (!user) return;
                    float number = Math.min(setting.max, setting.min + progress * step);
                    draft.values.put(setting.key, number);
                    valTv.setText(format(setting, number));
                }
                public void onStartTrackingTouch(SeekBar bar) {}
                public void onStopTrackingTouch(SeekBar bar) {}
            });
            LinearLayout.LayoutParams slp = new LinearLayout.LayoutParams(-1, -2);
            slp.topMargin = dp(6);
            card.addView(slider, slp);
            LinearLayout.LayoutParams clp = new LinearLayout.LayoutParams(-1, -2);
            clp.topMargin = dp(7);
            card.setLayoutParams(clp);
        }

        card.setTag("card:" + setting.key);
        parent.addView(card);
    }

    private void updateConditionalVisibility(LinearLayout container, GameSettings draft) {
        for (int i = 0; i < container.getChildCount(); i++) {
            View child = container.getChildAt(i);
            Object tag = child.getTag();
            if (tag instanceof String && ((String) tag).startsWith("card:")) {
                String key = ((String) tag).substring(5);
                child.setVisibility(GameSettings.visible(key, draft.values) ? View.VISIBLE : View.GONE);
            }
        }
    }

    private void pickVulkanDriver(GameSettings draft) {
        File home = new File(activity.getFilesDir(), "drivers");
        File[] folders = home.listFiles(f -> f.isDirectory() && f.getName().matches("[0-9a-fA-F-]{36}"));
        List<String> ids = new ArrayList<>(), names = new ArrayList<>();
        if (folders != null) for (File folder : folders) try {
            String library = GameSettings.driverLibrary(folder);
            ids.add(folder.getName());
            JSONObject meta = new JSONObject(new String(java.nio.file.Files.readAllBytes(new File(folder, "meta.json").toPath()), java.nio.charset.StandardCharsets.UTF_8));
            names.add(meta.optString("name", library) + " · " + folder.getName().substring(0, 8));
        } catch (Exception ignored) {}
        if (ids.isEmpty()) {
            Toast.makeText(activity, "Import a Vulkan driver ZIP under Game files in the launcher first.", Toast.LENGTH_LONG).show();
            return;
        }
        AlertDialog picker = new AlertDialog.Builder(activity, p.dialogTheme()).setTitle("Vulkan driver")
                .setSingleChoiceItems(names.toArray(new String[0]), ids.indexOf(draft.driver), (d, which) -> {
                    draft.driver = ids.get(which);
                    d.dismiss();
                    refreshRoot();
                }).setNegativeButton("Cancel", null).create();
        choices(picker, ids.indexOf(draft.driver));
    }

    private void enhancementsGlass(LinearLayout parent, GameSettings draft) {
        File metadata = version == null ? null : new File(version, "data/available-enhancements.json");
        if (metadata == null || !metadata.isFile()) return;
        try (InputStream input = new FileInputStream(metadata)) {
            byte[] bytes = new byte[65537];
            int used = 0, n;
            while (used < bytes.length && (n = input.read(bytes, used, bytes.length - used)) != -1) used += n;
            if (used > 65536) throw new IOException("Enhancement metadata is too large");
            JSONArray entries = new JSONArray(new String(bytes, 0, used, java.nio.charset.StandardCharsets.UTF_8));
            if (entries.length() > 32 || entries.length() == 0) return;
            parent.addView(glassSectionHeading("GAME ENHANCEMENTS"));
            for (int i = 0; i < entries.length(); i++) {
                JSONObject entry = entries.getJSONObject(i);
                String eName = entry.getString("name");
                if (eName.isEmpty() || eName.length() > 120) continue;
                Switch sw = cyanSwitch(draft.enhancements.contains(eName), true);
                sw.setOnCheckedChangeListener((btn, checked) -> {
                    if (checked) draft.enhancements.add(eName);
                    else draft.enhancements.remove(eName);
                });
                LinearLayout card = glassOptionCard(eName, entry.optString("note", ""), sw);
                card.setOnClickListener(v -> sw.toggle());
                parent.addView(card);
            }
        } catch (IOException | JSONException ignored) {}
    }

    private static boolean isDiscreteNumberSetting(String key) {
        return "top_width".equals(key) || "frame_cap".equals(key) || "speed_limit".equals(key)
                || "fast_forward_speed".equals(key) || "region".equals(key) || "language".equals(key)
                || "frame_generation_multiplier".equals(key) || "frame_generation_flow".equals(key);
    }

    private static float[] discreteValues(String key) {
        switch (key) {
            case "top_width": return new float[]{400, 426.66666f, 560};
            case "frame_cap": return new float[]{0, 30, 60, 90, 120, 144, 240};
            case "fast_forward_speed":
            case "speed_limit": return new float[]{0, 100, 150, 200, 300, 400};
            case "frame_generation_multiplier": return new float[]{2, 4};
            case "frame_generation_flow": return new float[]{25, 50, 75, 100};
            case "region": return new float[]{-1, 0, 1, 2, 3, 4, 5, 6};
            default: return new float[]{0, 1, 2, 3, 4, 5, 6, 7, 8, 9, 10, 11};
        }
    }

    private static String[] discreteNames(String key) {
        switch (key) {
            case "top_width": return new String[]{"Original · 5:3", "16:9", "21:9"};
            case "frame_cap": return new String[]{"Unlimited", "30 FPS", "60 FPS", "90 FPS", "120 FPS", "144 FPS", "240 FPS"};
            case "fast_forward_speed":
            case "speed_limit": return new String[]{"Unlimited", "Normal · 100%", "1.5× · 150%", "2× · 200%", "3× · 300%", "4× · 400%"};
            case "frame_generation_multiplier": return new String[]{"2×", "4×"};
            case "frame_generation_flow": return new String[]{"25%", "50%", "75%", "100%"};
            case "region": return new String[]{"Automatic", "Japan", "USA", "Europe", "Australia", "China", "Korea", "Taiwan"};
            default: return new String[]{"Japanese", "English", "French", "German", "Italian", "Spanish", "Chinese (Simplified)", "Korean", "Dutch", "Portuguese", "Russian", "Chinese (Traditional)"};
        }
    }

    private static SettingsDialog activeRoot;

    static void refreshSaveFolder() {
        SettingsDialog d = activeRoot;
        if (d != null && d.rootDialog != null && d.rootDialog.isShowing() && !d.activity.isFinishing()) {
            d.activity.runOnUiThread(() -> {
                if (activeRoot == d && d.rootDialog != null && d.rootDialog.isShowing()) {
                    d.refreshRoot();
                }
            });
        }
    }

    /** Rebuilds the active tab after a sub-dialog changed the draft, keeping scroll where it was. */
    private void refreshRoot() {
        if (rootRows == null) return;
        int scrollY = rootScroll != null ? rootScroll.getScrollY() : 0;
        rootRows.removeAllViews();
        fillRoot(rootRows);
        PokeZTheme.applyTreeFont(activity, rootRows);
        PokeZTheme.makeClickablesInteractive(rootRows);
        if (rootScroll != null) rootScroll.post(() -> rootScroll.scrollTo(0, scrollY));
    }

    private AlertDialog filesDialog;
    private static SettingsDialog open;
    /** Rebuilds an open Game files page so a fresh import shows. */
    static void refreshFiles() { SettingsDialog d = open; if (d != null && d.filesDialog != null && d.filesDialog.isShowing()) { d.filesDialog.dismiss(); d.files(); } }
    private void closeAll() { if (filesDialog != null) filesDialog.dismiss(); if (rootDialog != null) rootDialog.dismiss(); }

    /** Texture pack, mods, native code, saves, shader cache and driver: launcher only. */
    private void files() {
        LinearLayout content = column(); content.addView(legend("A Open · B Back · L/R Page"));
        if (version != null) {
            if (textures != null) {
                Button attach = button("Import texture pack…"); attach.setOnClickListener(v -> textures.run()); addButton(content, attach);
                content.addView(text("Optional. Attach a pack without copying your game again.", true));
            }
            if (mods != null) {
                Button mod = button("Import mod…"); mod.setOnClickListener(v -> importMod()); addButton(content, mod);
                content.addView(text("Optional. Choose a Luma3DS or Citra mod folder. You can add it to the current mods or replace them. A mod that changes game code runs best with a title.so built with it, and only one code mod can be active.", true));
                if (GameImport.hasMods(version, settings.id)) {
                    Button manage = button("Mods…"); manage.setOnClickListener(v -> mods()); addButton(content, manage);
                    content.addView(text("What this game's mods change, with their size. Remove one part, such as a code patch, or all of them. Its texture pack, ROM and saves stay.", true));
                }
            }
            if (activity instanceof Launcher) {
                Button cheats = button("Import cheats…"); cheats.setOnClickListener(v -> { if (!cheatsBlocked()) ((Launcher) activity).importCheats(settings.id); }); addButton(content, cheats);
                content.addView(text("Optional. Choose one text file of cheats in the common text cheat format. It replaces the cheats imported before, and is kept when the game is imported again. Cheats change game memory and can break a save: back it up first.", true));
                Button add = button("Add cheat…"); add.setOnClickListener(v -> { if (!cheatsBlocked()) addCheat(null); }); addButton(content, add);
                content.addView(text("Type a cheat's name and its code lines. It is added to this game's cheat file, switched on.", true));
                if (GameImport.cheatsFile(version, settings.id).isFile()) {
                    Button list = button("Cheats…"); list.setOnClickListener(v -> cheats()); addButton(content, list);
                    content.addView(text("Switch the imported cheats on or off.", true));
                    Button remove = button("Remove cheats"); remove.setOnClickListener(v -> removeCheats()); addButton(content, remove);
                    content.addView(text("Deletes the imported cheat file. Its mods, texture pack, ROM and saves stay.", true));
                }
                Button addon = button("Import update or DLC…"); addon.setOnClickListener(v -> { if (!cheatsBlocked()) ((Launcher) activity).importAddon(settings.id); }); addButton(content, addon);
                content.addView(text("Optional. Choose one decrypted .cia: the game's update, a DLC, or its Download Play child. The newest update is used. An update that changes game code needs a title.so built with it, or the game runs in the interpreter.", true));
                List<String> addons = GameImport.addonNames(activity, settings.id);
                if (!addons.isEmpty()) {
                    content.addView(text("Imported: " + String.join(", ", addons.subList(0, Math.min(addons.size(), 20))) + (addons.size() > 20 ? " and " + (addons.size() - 20) + " more" : ""), true));
                    Button remove = button("Remove updates and DLC"); remove.setOnClickListener(v -> removeAddons()); addButton(content, remove);
                }
                Button camera = button("Camera picture…"); camera.setOnClickListener(v -> ((Launcher) activity).importCamera(settings.id)); addButton(content, camera);
                content.addView(text("Optional. A picture the game's cameras see instead of black, such as a QR code. It applies the next time the game starts.", true));
                if (GameImport.cameraFile(activity, settings.id).isFile()) {
                    Button drop = button("Remove camera picture"); drop.setOnClickListener(v -> {
                        Toast.makeText(activity, GameImport.cameraFile(activity, settings.id).delete() ? "Camera picture removed. The cameras see black from the next start." : "Could not remove the picture.", Toast.LENGTH_LONG).show(); closeAll(); });
                    addButton(content, drop);
                }
            }
            if (repair != null) {
                Button replace = button("Add or replace native game code…"); replace.setOnClickListener(v -> repair.run()); addButton(content, replace);
                content.addView(text("Choose a trusted Android ABI 8 title.so (ABI 4 to 7 still run). The ROM, textures and saves stay in place.", true));
            }
        }
        if (activity instanceof Launcher) {
            Button saves = button("Manage saves…");
            saves.setOnClickListener(v -> { closeAll(); ((Launcher)activity).saves(settings.id); }); addButton(content, saves);
            Button shaders = button("Clear shader cache");
            shaders.setOnClickListener(v -> {
                AlertDialog confirm = new AlertDialog.Builder(activity, p.dialogTheme()).setTitle("Clear shader cache for " + title + "?")
                    .setMessage("Removes compiled GPU shaders for this game. The next play recompiles them, which can cause brief stutters.")
                    .setPositiveButton("Clear", (d, w) -> {
                        String id = settings.id.toUpperCase(Locale.ROOT);
                        long bytes = 0; boolean any = false;
                        for (String file : new String[] {"pipelines/" + id + ".bin", "pipelines/" + id + ".keys", "programs/" + id + ".bin"}) {
                            File cache = new File(activity.getFilesDir(), "cache/zakuro/" + file);
                            long length = cache.length();
                            if (cache.isFile() && cache.delete()) { bytes += length; any = true; }
                        }
                        Toast.makeText(activity, any ? "Shader cache cleared (" + (bytes + 1023) / 1024 + " KB)." : "No shader cache to clear.", Toast.LENGTH_SHORT).show();
                    }).setNegativeButton("Cancel", null).create(); show(confirm, null, true);
                focusCancel(confirm);
            }); addButton(content, shaders);
            content.addView(text("Removes compiled GPU shaders for this game. The next play recompiles them, which can cause brief stutters.", true));
            Button driver = button("Import Vulkan driver ZIP…");
            driver.setOnClickListener(v -> {
                AlertDialog trust=new AlertDialog.Builder(activity, p.dialogTheme()).setTitle("Import a trusted driver for " + title + "?")
                    .setMessage("A custom Vulkan driver runs native code inside this app and can access its games and saves. Only choose a ZIP from a source you trust.")
                    .setPositiveButton("Choose ZIP",(d,w) -> { closeAll(); ((Launcher)activity).importDriver(settings.id); })
                    .setNegativeButton("Cancel",null).create(); show(trust);
                focusCancel(trust);
            }); addButton(content,driver);
            content.addView(text("Only import drivers you trust: they run native code inside this app. Driver support must be included in the app build.",true));
        }
        filesDialog = dialog("Game files", content).setNegativeButton("Back", null).create();
        filesDialog.setOnDismissListener(d -> { if (filesDialog == d) { filesDialog = null; if (open == this) open = null; } });
        open = this;
        show(filesDialog); focusFirst(content);
    }

    private String bindingLabel(GameSettings draft, String target) {
        List<String> keys=new ArrayList<>();
        for (Map.Entry<String,String> entry:draft.controllerBindings.entrySet())
            if(entry.getValue().equals(target)) keys.add(KeyEvent.keyCodeToString(Integer.parseInt(entry.getKey())).replace("KEYCODE_", "").replaceFirst("^BUTTON_", "").replace('_', ' '));
        return label(target) + " · " + (keys.isEmpty() ? "Default / unassigned" : String.join(", ",keys));
    }
    private void refreshBindings(LinearLayout content, GameSettings draft) {
        for(int i=0;i<content.getChildCount();i++) {
            View child=content.getChildAt(i);
            if(child instanceof Button && child.getTag() instanceof String) ((Button)child).setText(bindingLabel(draft,(String)child.getTag()));
        }
    }
    private static String resolutionLabel(GameSettings draft) { return "Rendering resolution" + (draft.changedResolution() ? " · changed" : ""); }
    private void picture(LinearLayout content, GameSettings draft) {
        Button resolution = button(resolutionLabel(draft) + " · " + GameSettings.resolutionName(draft.resolution)); resolution.setTag("resolution");
        resolution.setOnClickListener(v -> numbers(draft, resolution, null, "Rendering resolution", new float[]{0, 1, 2, 3, 4, 5}, new String[]{"0.5× · Lowest GPU load, blurrier", "1× · Best performance", "2× · Sharper picture", "3× · Highest detail", "4× · Needs a strong GPU", "5× · Needs a strong GPU"}));
        addButton(content, resolution);
        content.addView(text("4× and 5× need much more GPU memory and can slow the game.", true));
        if (defaults) return;
        boolean pack = GameSettings.hasTextures(version, settings.id);
        Switch use = toggle("HD texture pack (optional)", pack && draft.textures);
        use.setEnabled(pack);
        use.setOnCheckedChangeListener((button, checked) -> { draft.textures = checked; }); content.addView(use);
        content.addView(text(pack ? "Uses the imported pack. Higher resolutions and large textures use more GPU memory." : "No texture pack attached. Original textures are used. Import a pack under Game files if you want one.", true));
    }

    private final Map<View, String> rowOf = new WeakHashMap<>();
    private void showRows(LinearLayout content, GameSettings draft, View changed) {
        View focused = content.findFocus();
        for (int i = 0; i < content.getChildCount(); i++) {
            View row = content.getChildAt(i); String key = rowOf.get(row);
            if (key != null) row.setVisibility(GameSettings.visible(key, draft.values) ? View.VISIBLE : View.GONE);
        }
        if (focused != null && focused.getVisibility() != View.VISIBLE && changed != null) changed.requestFocusFromTouch();
    }

    private void group(String group) {
        GameSettings draft = settings.copy(); LinearLayout content = column();
        String start = snapshot(draft, draft.name);
        content.addView(legend(group.equals("Button mapping") ? "A Change · B Back · X Clears · Start Done · L/R Page" : "A Change · B Back · Start Done · L/R Page"));
        if (group.equals("Display")) {
            content.addView(heading("Picture quality"));
            picture(content, draft);
        }
        for (GameSettings.Setting setting : GameSettings.ALL) if (setting.group.equals(group)) {
            if (HIDDEN_SETTINGS.contains(setting.key)) continue;
            if (defaults && setting.key.equals("custom_driver")) continue;
            if (setting.key.startsWith("room_") && !GameImport.nightly(activity)) continue;
            int rowStart = content.getChildCount();
            String section;
            switch (setting.key) {
                case "orientation": section = "Display"; break;
                case "filter": section = "Scaling & shape"; break;
                case "show_fps": section = "On-screen info"; break;
                case "background": section = "Background"; break;
                case "stereo": section = "3D"; break;
                case "speed_limit": section = "Everyday"; break;
                case "frame_generation": section = "Frame generation"; break;
                case "warm_before_start": section = "Shader warm-up · fewer stutters"; break;
                case "custom_driver": section = "Custom Vulkan driver"; break;
                case "touch_controls": section = "Touch screen"; break;
                case "motion_enabled": section = "Device motion"; break;
                case "stick_motion": section = "Right stick as motion"; break;
                case "vsync_pacing": section = "For testing · leave at defaults"; break;
                case "hardware_renderer": section = "Core · leave at defaults unless troubleshooting"; break;
                case "shader_mode": section = "Shaders"; break;
                case "fast_texture_decode": section = "HD texture loading"; break;
                case "gpu_readback": section = "Driver workarounds"; break;
                case "room_mode": section = "Local wireless · nightly"; break;
                default: section = null;
            }
            if (section != null) content.addView(heading(section));
            control(content, draft, setting);
            for (int i = rowStart; i < content.getChildCount(); i++) rowOf.put(content.getChildAt(i), setting.key);
        }
        showRows(content, draft, null);
        if (group.equals("Button mapping")) {
            content.addView(heading("Controller bindings" + (draft.changedBindings() ? " · changed" : "")));
            content.addView(text("Select an action, then press a physical controller button. Back cancels capture. Press X on an action here (or hold it) to clear its custom bindings; while capturing, choose Clear binding. Touch buttons keep their printed actions. Fast-forward restores normal speed when released.", true));
            for (String target : GameSettings.BINDING_TARGETS) {
                if (HIDDEN_BINDINGS.contains(target)) continue;
                Button bind = button(bindingLabel(draft,target));
                bind.setOnClickListener(v -> {
                    AlertDialog capture = new AlertDialog.Builder(activity, p.dialogTheme()).setTitle("Bind " + label(target))
                            .setMessage("Press a physical controller button. Back cancels.").setNegativeButton("Cancel", null)
                            .setNeutralButton("Clear binding", (d, w) -> { draft.controllerBindings.values().removeIf(target::equals); refreshBindings(content,draft); }).create();
                    show(capture);
                    capture.setOnKeyListener((d, code, event) -> {
                        if (code == KeyEvent.KEYCODE_BACK || code < 0 || code > 1024) return false;
                        if ((event.getSource() & android.view.InputDevice.SOURCE_GAMEPAD) != android.view.InputDevice.SOURCE_GAMEPAD
                                && (event.getSource() & android.view.InputDevice.SOURCE_DPAD) != android.view.InputDevice.SOURCE_DPAD) return false;
                        if (event.getAction() == KeyEvent.ACTION_UP) {
                            draft.controllerBindings.put(Integer.toString(code),target);
                            refreshBindings(content,draft); d.dismiss();
                        }
                        return true;
                    });
                });
                bind.setOnLongClickListener(v -> { draft.controllerBindings.values().removeIf(target::equals); refreshBindings(content,draft); return true; });
                bind.setTag(target); addButton(content,bind);
            }
            Button reset = button("Reset controller bindings");
            reset.setOnClickListener(v -> { draft.controllerBindings.clear(); draft.controllerBindings.putAll(draft.inheritedBindings()); refreshBindings(content,draft); Toast.makeText(activity,"Default controller bindings restored in this draft",Toast.LENGTH_SHORT).show(); }); addButton(content,reset);
        }
        AlertDialog dialog = dialog(group, content).setNegativeButton("Cancel", null).setPositiveButton("Done", (d, which) -> {
            settings.driver=draft.driver;
            settings.controllerBindings.clear(); settings.controllerBindings.putAll(draft.controllerBindings);
            settings.values.clear(); settings.values.putAll(draft.values); settings.resolution = draft.resolution; settings.textures = draft.textures;
            settings.enhancements.clear(); settings.enhancements.addAll(draft.enhancements);
            refreshRoot();
        }).create(); show(dialog, () -> !start.equals(snapshot(draft, draft.name)));
        focusFirst(content);
    }

    private String losslessState() {
        return LosslessImport.ready(activity.getFilesDir()) ? "Shaders imported. They apply to every game with Frame generation on." : "Not imported yet. Copy Lossless.dll from your own Lossless Scaling folder to this device and choose it here. It is translated on the device and the app keeps no copy of the file.";
    }
    private Switch toggle(String label, boolean checked) {
        Switch view = new Switch(activity); view.setText(label); view.setTextColor(p.ink);
        PokeZTheme.applyFont(activity, view, 15f, false);
        view.setMinHeight(dp(56)); view.setPadding(dp(8), dp(8), dp(8), dp(8)); view.setChecked(checked); focusRing(view);
        PokeZTheme.styleKalosSwitch(activity, view); return view;
    }
    private static String label(GameSettings.Setting setting, String value) {
        return (setting.key.equals("layout") || setting.key.equals("background")) && value.equals("custom") ? "Custom" : label(value);
    }
    private static String label(String value) {
        switch (value) {
            case "fast_forward": return "Fast-forward (hold)";
            case "fast_forward_toggle": return "Fast-forward (toggle)";
            case "gpu": return "GPU";
            case "cpu": return "CPU";
            case "async": return "Asynchronous";
            case "wait": return "Wait for compilation";
            case "stacked": return "Top over bottom";
            case "side_by_side": return "Side by side";
            case "large_top": return "Large top, small bottom";
            case "hybrid": return "Hybrid";
            case "top_only": return "Top screen only";
            case "bottom_only": return "Bottom screen only";
            case "clockwise": return "Upright (90° clockwise)";
            case "counterclockwise": return "Upright (counter-clockwise)";
            case "circle_pad": return "Circle Pad";
            case "circle_up": return "Circle Pad up"; case "circle_down": return "Circle Pad down";
            case "circle_left": return "Circle Pad left"; case "circle_right": return "Circle Pad right";
            case "c_up": return "C-stick up"; case "c_down": return "C-stick down";
            case "c_left": return "C-stick left"; case "c_right": return "C-stick right";
            case "turbo": return "Turbo A/B/X/Y (hold)"; case "blow": return "Blow into microphone (hold)";
            case "device": return "Handheld microphone";
            case "c_stick": return "C-stick";
            case "cursor": return "Touch cursor";
            case "half_side_by_side": return "Side by side, half width";
            case "anaglyph": return "Red/cyan glasses";
            case "custom": return "Custom shader (shaders folder)";
            default: return Character.toUpperCase(value.charAt(0)) + value.substring(1).replace('_', ' ');
        }
    }
    private static String name(GameSettings draft, GameSettings.Setting setting) { return setting.label + (draft.changed(setting) ? " · changed" : ""); }
    private void control(LinearLayout content, GameSettings draft, GameSettings.Setting setting) {
        Object value = draft.values.get(setting.key);
        if (value instanceof Boolean) {
            Switch toggle = toggle(name(draft, setting), (Boolean) value);
            toggle.setTag(setting.key);
            if (interpreterOnly(setting)) toggle.setEnabled(false);
            toggle.setOnCheckedChangeListener((button, checked) -> {
                draft.values.put(setting.key, checked); toggle.setText(name(draft, setting));
                String rival = setting.key.equals("frame_generation") ? "interpolate" : setting.key.equals("interpolate") ? "frame_generation" : null;
                if (checked && rival != null) {
                    draft.values.put(rival, false); Switch other = content.findViewWithTag(rival);
                    if (other != null) other.setChecked(false);
                }
            }); content.addView(toggle);
        } else if (setting.choices != null) {
            Button choose = button(name(draft, setting) + " · " + label(setting, (String) value)); choose.setTag(setting.key);
            choose.setOnClickListener(v -> {
                String[] names = Arrays.stream(setting.choices).map(choice -> label(setting, choice)).toArray(String[]::new), shown = names.clone();
                for (int i = 0; i < shown.length; i++) if (setting.choices[i].equals(draft.inherited(setting))) shown[i] += " (default)";
                int checked = Arrays.asList(setting.choices).indexOf(draft.values.get(setting.key));
                AlertDialog list = new AlertDialog.Builder(activity, p.dialogTheme()).setTitle(setting.label)
                        .setSingleChoiceItems(shown, checked, (d, which) -> {
                            draft.values.put(setting.key, setting.choices[which]); choose.setText(name(draft, setting) + " · " + names[which]); d.dismiss();
                            showRows(content, draft, choose);
                        }).setNegativeButton("Cancel", null).create(); choices(list, checked);
            }); addButton(content, choose);
        } else if (isDiscreteNumberSetting(setting.key)) {
            float[] values = discreteValues(setting.key);
            String[] names = discreteNames(setting.key);
            int index = -1; for (int i = 0; i < values.length; i++) if (Math.abs(values[i] - draft.number(setting.key)) < 0.01f) index = i;
            Button choose = button(name(draft, setting) + " · " + (index >= 0 ? names[index] : draft.values.get(setting.key))); choose.setTag(setting.key);
            choose.setOnClickListener(v -> numbers(draft, choose, setting, setting.label, values, names)); addButton(content, choose);
        } else if (value instanceof String) {
            content.addView(text(name(draft, setting), false));
            EditText field = new EditText(activity); field.setText((String) value); field.setTag(setting.key);
            field.setSingleLine(true); field.setTextColor(p.ink); field.setMinHeight(dp(48)); field.setTextSize(17);
            field.setContentDescription(setting.label); field.setFilters(new InputFilter[]{new InputFilter.LengthFilter(64)});
            if (setting.key.equals("room_password")) field.setInputType(android.text.InputType.TYPE_CLASS_TEXT | android.text.InputType.TYPE_TEXT_VARIATION_PASSWORD);
            field.addTextChangedListener(new android.text.TextWatcher() {
                public void beforeTextChanged(CharSequence text, int start, int count, int after) {}
                public void onTextChanged(CharSequence text, int start, int before, int count) {}
                public void afterTextChanged(android.text.Editable text) { draft.values.put(setting.key, text.toString()); }
            }); content.addView(field);
            if (setting.key.equals("background_hex")) {
                Button pick = button("Pick colour"); pick.setOnClickListener(v -> pickColour(field)); addButton(content, pick);
            }
        } else {
            float step = setting.max <= 1 ? 0.05f : setting.max - setting.min >= 10 ? 1f : setting.key.equals("cursor_speed") ? 0.1f : 0.25f;
            TextView caption = text(name(draft, setting) + " · " + format(setting, draft.number(setting.key)), false); content.addView(caption);
            SeekBar slider = new SeekBar(activity); slider.setTag(setting.key); slider.setMinHeight(dp(48)); slider.setPadding(dp(16), 0, dp(16), 0); focusRing(slider); slider.setProgressTintList(ColorStateList.valueOf(p.accent)); slider.setProgressBackgroundTintList(ColorStateList.valueOf(p.border));
            slider.setThumbTintList(ColorStateList.valueOf(p.accent)); slider.setMax(Math.round((setting.max - setting.min) / step));
            slider.setProgress(Math.round((draft.number(setting.key) - setting.min) / step)); slider.setKeyProgressIncrement(1);
            slider.setContentDescription(caption.getText()); slider.setOnSeekBarChangeListener(new SeekBar.OnSeekBarChangeListener() {
                public void onProgressChanged(SeekBar bar, int progress, boolean user) {
                    if (!user) return;
                    float number = Math.min(setting.max, setting.min + progress * step); draft.values.put(setting.key, number);
                    caption.setText(name(draft, setting) + " · " + format(setting, number)); bar.setContentDescription(caption.getText());
                }
                public void onStartTrackingTouch(SeekBar bar) {}
                public void onStopTrackingTouch(SeekBar bar) {}
            }); content.addView(slider, new LinearLayout.LayoutParams(-1, -2));
        }
        content.addView(text(interpreterOnly(setting) ? "This game has no native code, so it runs in the interpreter. Add native code under Game files to run it at full speed." : setting.help, true));
    }

    private void pickColour(EditText field) {
        int[] rgb = GameSettings.hexRgb(field.getText().toString().trim());
        LinearLayout box = column(); View swatch = new View(activity); box.addView(swatch, new LinearLayout.LayoutParams(-1, dp(48)));
        String[] names = {"Red", "Green", "Blue"};
        Runnable paint = () -> swatch.setBackgroundColor(android.graphics.Color.rgb(rgb[0], rgb[1], rgb[2]));
        paint.run();
        for (int i = 0; i < 3; i++) {
            int channel = i; TextView caption = text(names[i] + " · " + rgb[i], false); box.addView(caption);
            SeekBar slider = new SeekBar(activity); slider.setMax(255); slider.setProgress(rgb[i]); slider.setKeyProgressIncrement(1);
            slider.setMinHeight(dp(48)); slider.setPadding(dp(16), 0, dp(16), 0); focusRing(slider); slider.setContentDescription(names[i]); if (i == 0) slider.setTag("red");
            slider.setProgressTintList(ColorStateList.valueOf(p.accent)); slider.setProgressBackgroundTintList(ColorStateList.valueOf(p.border)); slider.setThumbTintList(ColorStateList.valueOf(p.accent));
            slider.setOnSeekBarChangeListener(new SeekBar.OnSeekBarChangeListener() {
                public void onProgressChanged(SeekBar bar, int progress, boolean user) { rgb[channel] = progress; caption.setText(names[channel] + " · " + progress); paint.run(); }
                public void onStartTrackingTouch(SeekBar bar) {}
                public void onStopTrackingTouch(SeekBar bar) {}
            }); box.addView(slider, new LinearLayout.LayoutParams(-1, -2));
        }
        ScrollView scroll = new ScrollView(activity); scroll.addView(box);
        AlertDialog dialog = new AlertDialog.Builder(activity, p.dialogTheme()).setTitle("Background colour").setView(scroll)
            .setPositiveButton("OK", (d, w) -> field.setText(GameSettings.rgbHex(rgb[0], rgb[1], rgb[2]))).setNegativeButton("Cancel", null).create();
        show(dialog); box.findViewWithTag("red").post(() -> box.findViewWithTag("red").requestFocusFromTouch());
    }
    private boolean interpreterOnly(GameSettings.Setting setting) { return setting.key.equals("aot") && version != null && !GameSettings.hasNativeCode(version); }
    private static String format(GameSettings.Setting setting, float value) {
        return setting.max <= 1 ? Math.round(value * 100) + "%" : setting.max - setting.min >= 10 ? String.valueOf(Math.round(value)) : String.format(Locale.getDefault(), "%.2f", value);
    }
    private void numbers(GameSettings draft, Button button, GameSettings.Setting setting, String heading, float[] values, String[] names) {
        float current = setting == null ? draft.resolution : draft.number(setting.key);
        int selected = -1; for (int i = 0; i < values.length; i++) if (Math.abs(values[i] - current) < 0.01f) selected = i;
        float initial = setting == null ? draft.inheritedResolution() : ((Number) draft.inherited(setting)).floatValue();
        String[] shown = names.clone();
        for (int i = 0; i < values.length; i++) if (Math.abs(values[i] - initial) < 0.01f) shown[i] += " (default)";
        AlertDialog list = new AlertDialog.Builder(activity, p.dialogTheme()).setTitle(heading).setSingleChoiceItems(shown, selected, (d, which) -> {
            if (setting == null) draft.resolution = (int) values[which];
            else draft.values.put(setting.key, setting.normalize(values[which]));
            button.setText((setting == null ? resolutionLabel(draft) : name(draft, setting)) + " · " + names[which]); d.dismiss();
        }).setNegativeButton("Cancel", null).create(); choices(list, selected);
    }
}
