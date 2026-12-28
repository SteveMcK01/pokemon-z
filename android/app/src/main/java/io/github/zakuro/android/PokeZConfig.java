package io.github.zakuro.android;

import android.app.Activity;
import android.app.AlertDialog;
import android.content.Context;
import android.view.View;
import android.view.ViewGroup;
import android.widget.ArrayAdapter;
import android.widget.Button;
import android.widget.CheckBox;
import android.widget.LinearLayout;
import android.widget.RadioButton;
import android.widget.RadioGroup;
import android.widget.ScrollView;
import android.widget.SeekBar;
import android.widget.Spinner;
import android.widget.TextView;
import android.widget.Toast;
import java.io.ByteArrayOutputStream;
import java.io.File;
import java.io.FileInputStream;
import java.io.FileOutputStream;
import java.io.IOException;
import java.nio.charset.StandardCharsets;
import org.json.JSONObject;

/**
 * Shared persistent settings for Pokémon Z (theme, virtual 3DS controller,
 * fast-forward speed, PiP toggle, and external PKForge save folder).
 * Stored in <filesDir>/pokexy_settings.json so both Java UI and Rust runtime read/write it.
 */
final class PokeZConfig {
    static final String FILE_NAME = "pokexy_settings.json";
    static final String[] THEME_NAMES = {"Gen 1 Kanto Pokédex", "Classic Slate"};
    static final String[] FF_SPEED_NAMES = {"2x", "3x", "4x", "Max"};
    static final String[] CPU_CLOCK_NAMES = {"100% (Default)", "150% Boost", "200% Boost"};
    static final String[] SUB_STYLE_NAMES = {"Floating Sheet", "Large Top Split", "Full Swap"};
    static final String[] CLOCK_NAMES = {"System Clock", "Morning (08:00)", "Day (14:00)", "Evening (18:00)", "Mega Hour (20:30)", "Night (22:00)"};
    static final String[] SHINY_ODDS_NAMES = {
        "Normal (1/4096)", "2× (1/2048)", "4× (1/1024)", "8× (1/512)", "16× (1/256)", "64× (1/64)", "Always Shiny"
    };
    static final String[] REPEL_MODE_NAMES = {
        "Off (Vanilla)", "Quick Prompt (≤5 steps)", "Auto-Renew (Seamless)"
    };
    static final String[] WILD_DENSITY_NAMES = {
        "1 (Sparse)", "2 (Light)", "3 (Balanced)", "4 (Standard)", "5 (Lively)", "6 (Dense)"
    };
    static final String[] EXP_SHARE_MODE_NAMES = {
        "Vanilla (Key Item)",
        "Always On (Modern)",
        "Always Off (Classic)"
    };
    static final String[] SKATEBOARD_BOARD_COLOR_NAMES = {
        "Crimson Red", "Cobalt Blue", "Forest Green", "Golden Yellow", "Royal Purple",
        "Blaze Orange", "Sakura Pink", "Ice Cyan", "Natural Maple", "Stealth Black"
    };
    static final int[] SKATEBOARD_BOARD_COLOR_ARGB = {
        0xFFD6333B, 0xFF2563EB, 0xFF1E824C, 0xFFEAB308, 0xFF7C3AED,
        0xFFEA580C, 0xFFEC4899, 0xFF06B6D4, 0xFFC8924A, 0xFF262932
    };
    static final String[] SKATEBOARD_WHEEL_COLOR_NAMES = {
        "Classic Cream", "Crimson Red", "Electric Blue", "Neon Green", "Solar Yellow",
        "Violet Purple", "Tangerine Orange", "Hot Pink", "Aqua Cyan", "Midnight Black"
    };
    static final int[] SKATEBOARD_WHEEL_COLOR_ARGB = {
        0xFFF2EFE4, 0xFFE03B44, 0xFF2D72F6, 0xFF22C55E, 0xFFFACC15,
        0xFF9333EA, 0xFFF97316, 0xFFF43F8E, 0xFF22D3EE, 0xFF2C303A
    };

    int uiTheme = 0; // 0 = Gen 1 Kanto Pokedex (default), 1 = Classic Slate
    boolean touchVisible = true;
    int touchScale = 100; // 70..140
    int touchOpacity = 85; // 20..100
    int fastForwardSpeed = 1; // 0=2x, 1=3x, 2=4x, 3=Max
    boolean fastForwardFrameSkip = true;
    int cpuClockMode = 0; // 0=100%, 1=150%, 2=200%
    boolean oneScreenMode = true;
    int oneScreenSubStyle = 0; // 0=Floating Sheet, 1=Large Top Split, 2=Full Swap
    boolean fullScreen3d = true;
    boolean battleAutoHide = true;
    boolean nativeGen6Ui = true;
    int clockOverride = 0; // 0..5
    boolean tradeEvoFixes = true;
    boolean catchEmAll = true;
    int shinyOddsMode = 0; // 0..6
    boolean disableShinyLock = false;
    boolean noRandomEncounters = false;
    boolean alwaysBiteFishing = true;
    boolean hardLevelCap = false;
    int expShareMode = 0; // 0=Vanilla, 1=Always On (Modern), 2=Always Off (Classic)
    int repelMode = 1; // 0..2
    boolean hmFreedom = true;
    boolean flyAnywhere = true;
    boolean noOutlines = false;
    boolean fastMovement = false;
    boolean grayscaleCustomBoy = true;
    boolean unlockAllClothes = false;
    boolean customTrainerPortrait = true;
    boolean skateboardMode = true;
    int skateboardBoardColor = 0; // 0..9
    int skateboardWheelColor = 0; // 0..9
    boolean followingPokemon = true;
    boolean overworldWilds = true;
    int overworldWildDensity = 4;
    int lastPokeballId = 4;
    boolean pipEnabled = true;
    boolean pipCollapsed = true;
    String externalSaveUri = "";
    String externalSaveLabel = "";

    private void clamp() {
        uiTheme = (uiTheme == 1) ? 1 : 0;
        touchScale = Math.max(70, Math.min(140, touchScale));
        touchOpacity = Math.max(20, Math.min(100, touchOpacity));
        fastForwardSpeed = Math.max(0, Math.min(3, fastForwardSpeed));
        cpuClockMode = Math.max(0, Math.min(2, cpuClockMode));
        oneScreenSubStyle = Math.max(0, Math.min(2, oneScreenSubStyle));
        clockOverride = Math.max(0, Math.min(5, clockOverride));
        shinyOddsMode = Math.max(0, Math.min(6, shinyOddsMode));
        expShareMode = Math.max(0, Math.min(2, expShareMode));
        repelMode = Math.max(0, Math.min(2, repelMode));
        skateboardBoardColor = Math.max(0, Math.min(9, skateboardBoardColor));
        skateboardWheelColor = Math.max(0, Math.min(9, skateboardWheelColor));
        overworldWildDensity = Math.max(1, Math.min(6, overworldWildDensity));
        if (lastPokeballId <= 0 || lastPokeballId > 750) lastPokeballId = 4;
        if (externalSaveUri == null) externalSaveUri = "";
        if (externalSaveLabel == null) externalSaveLabel = "";
    }

    static PokeZConfig load(Context context) {
        PokeZConfig cfg = new PokeZConfig();
        File file = new File(context.getFilesDir(), FILE_NAME);
        if (!file.isFile()) {
            cfg.clamp();
            return cfg;
        }
        try (FileInputStream in = new FileInputStream(file)) {
            ByteArrayOutputStream buf = new ByteArrayOutputStream();
            byte[] chunk = new byte[4096];
            int n;
            while ((n = in.read(chunk)) > 0 && buf.size() < 65536) {
                buf.write(chunk, 0, n);
            }
            JSONObject obj = new JSONObject(buf.toString("UTF-8"));
            cfg.uiTheme = obj.optInt("ui_theme", cfg.uiTheme);
            cfg.touchVisible = obj.optBoolean("touch_visible", cfg.touchVisible);
            cfg.touchScale = obj.optInt("touch_scale", cfg.touchScale);
            cfg.touchOpacity = obj.optInt("touch_opacity", cfg.touchOpacity);
            cfg.fastForwardSpeed = obj.optInt("fast_forward_speed", cfg.fastForwardSpeed);
            cfg.fastForwardFrameSkip = obj.optBoolean("fast_forward_frame_skip", cfg.fastForwardFrameSkip);
            cfg.cpuClockMode = obj.optInt("cpu_clock_mode", cfg.cpuClockMode);
            cfg.oneScreenMode = obj.optBoolean("one_screen_mode", cfg.oneScreenMode);
            cfg.oneScreenSubStyle = obj.optInt("one_screen_sub_style", cfg.oneScreenSubStyle);
            cfg.fullScreen3d = obj.optBoolean("full_screen_3d", cfg.fullScreen3d);
            cfg.battleAutoHide = obj.optBoolean("battle_auto_hide", cfg.battleAutoHide);
            cfg.nativeGen6Ui = obj.optBoolean("native_gen6_ui", cfg.nativeGen6Ui);
            cfg.clockOverride = obj.optInt("clock_override", cfg.clockOverride);
            cfg.tradeEvoFixes = obj.optBoolean("trade_evo_fixes", cfg.tradeEvoFixes);
            cfg.catchEmAll = obj.optBoolean("catch_em_all", cfg.catchEmAll);
            cfg.shinyOddsMode = obj.optInt("shiny_odds_mode", cfg.shinyOddsMode);
            cfg.disableShinyLock = obj.optBoolean("disable_shiny_lock", cfg.disableShinyLock);
            cfg.noRandomEncounters = obj.optBoolean("no_random_encounters", cfg.noRandomEncounters);
            cfg.alwaysBiteFishing = obj.optBoolean("always_bite_fishing", cfg.alwaysBiteFishing);
            cfg.hardLevelCap = obj.optBoolean("hard_level_cap", cfg.hardLevelCap);
            cfg.expShareMode = obj.optInt("exp_share_mode", cfg.expShareMode);
            cfg.repelMode = obj.optInt("repel_mode", cfg.repelMode);
            cfg.hmFreedom = obj.optBoolean("hm_freedom", cfg.hmFreedom);
            cfg.flyAnywhere = obj.optBoolean("fly_anywhere", cfg.flyAnywhere);
            cfg.noOutlines = obj.optBoolean("no_outlines", cfg.noOutlines);
            cfg.fastMovement = obj.optBoolean("fast_movement", cfg.fastMovement);
            cfg.grayscaleCustomBoy = obj.optBoolean("grayscale_custom_boy", cfg.grayscaleCustomBoy);
            cfg.unlockAllClothes = obj.optBoolean("unlock_all_clothes", cfg.unlockAllClothes);
            cfg.customTrainerPortrait = obj.optBoolean("custom_trainer_portrait", cfg.customTrainerPortrait);
            cfg.skateboardMode = obj.optBoolean("skateboard_mode", cfg.skateboardMode);
            cfg.skateboardBoardColor = obj.optInt("skateboard_board_color", cfg.skateboardBoardColor);
            cfg.skateboardWheelColor = obj.optInt("skateboard_wheel_color", cfg.skateboardWheelColor);
            cfg.followingPokemon = obj.optBoolean("following_pokemon", cfg.followingPokemon);
            cfg.overworldWilds = obj.optBoolean("overworld_wilds", cfg.overworldWilds);
            cfg.overworldWildDensity = obj.optInt("overworld_wild_density", cfg.overworldWildDensity);
            cfg.lastPokeballId = obj.optInt("last_pokeball_id", cfg.lastPokeballId);
            cfg.pipEnabled = obj.optBoolean("pip_enabled", cfg.pipEnabled);
            cfg.pipCollapsed = obj.optBoolean("pip_collapsed", cfg.pipCollapsed);
            cfg.externalSaveUri = obj.optString("external_save_uri", "");
            cfg.externalSaveLabel = obj.optString("external_save_label", "");
        } catch (Exception ignored) {
        }
        cfg.clamp();
        return cfg;
    }

    void save(Context context) throws IOException {
        clamp();
        String encoded;
        JSONObject obj = new JSONObject();
        try {
            obj.put("ui_theme", uiTheme);
            obj.put("touch_visible", touchVisible);
            obj.put("touch_scale", touchScale);
            obj.put("touch_opacity", touchOpacity);
            obj.put("fast_forward_speed", fastForwardSpeed);
            obj.put("fast_forward_frame_skip", fastForwardFrameSkip);
            obj.put("cpu_clock_mode", cpuClockMode);
            obj.put("one_screen_mode", oneScreenMode);
            obj.put("one_screen_sub_style", oneScreenSubStyle);
            obj.put("full_screen_3d", fullScreen3d);
            obj.put("battle_auto_hide", battleAutoHide);
            obj.put("native_gen6_ui", nativeGen6Ui);
            obj.put("clock_override", clockOverride);
            obj.put("trade_evo_fixes", tradeEvoFixes);
            obj.put("catch_em_all", catchEmAll);
            obj.put("shiny_odds_mode", shinyOddsMode);
            obj.put("disable_shiny_lock", disableShinyLock);
            obj.put("no_random_encounters", noRandomEncounters);
            obj.put("always_bite_fishing", alwaysBiteFishing);
            obj.put("hard_level_cap", hardLevelCap);
            obj.put("exp_share_mode", expShareMode);
            obj.put("repel_mode", repelMode);
            obj.put("hm_freedom", hmFreedom);
            obj.put("fly_anywhere", flyAnywhere);
            obj.put("no_outlines", noOutlines);
            obj.put("fast_movement", fastMovement);
            obj.put("grayscale_custom_boy", grayscaleCustomBoy);
            obj.put("unlock_all_clothes", unlockAllClothes);
            obj.put("custom_trainer_portrait", customTrainerPortrait);
            obj.put("skateboard_mode", skateboardMode);
            obj.put("skateboard_board_color", skateboardBoardColor);
            obj.put("skateboard_wheel_color", skateboardWheelColor);
            obj.put("following_pokemon", followingPokemon);
            obj.put("overworld_wilds", overworldWilds);
            obj.put("overworld_wild_density", overworldWildDensity);
            obj.put("last_pokeball_id", lastPokeballId);
            obj.put("pip_enabled", pipEnabled);
            obj.put("pip_collapsed", pipCollapsed);
            obj.put("external_save_uri", externalSaveUri);
            obj.put("external_save_label", externalSaveLabel);
            encoded = obj.toString(2);
        } catch (Exception e) {
            throw new IOException("Cannot encode Pokémon Z settings", e);
        }
        File dir = context.getFilesDir();
        File target = new File(dir, FILE_NAME);
        File tmp = new File(dir, FILE_NAME + ".tmp");
        try (FileOutputStream out = new FileOutputStream(tmp)) {
            out.write(encoded.getBytes(StandardCharsets.UTF_8));
            out.getFD().sync();
        }
        if (!tmp.renameTo(target)) {
            throw new IOException("Cannot save " + FILE_NAME);
        }
    }

    static void showSettingsDialog(
            Activity activity,
            Palette p,
            Runnable onSaved,
            Runnable onCancel,
            Runnable onPickSaveFolder,
            Runnable onResetSaveFolder) {
        PokeZConfig cfg = load(activity);

        LinearLayout content = new LinearLayout(activity);
        content.setOrientation(LinearLayout.VERTICAL);
        content.setPadding(p.dp(20), p.dp(12), p.dp(20), p.dp(12));

        CheckBox showPad = new CheckBox(activity);
        showPad.setText("Show virtual 3DS controller");
        showPad.setTextColor(p.ink);
        showPad.setChecked(cfg.touchVisible);
        showPad.setMinHeight(p.dp(48));
        content.addView(showPad);

        TextView scaleLabel = new TextView(activity);
        scaleLabel.setText("Controller scale: " + cfg.touchScale + "%");
        scaleLabel.setTextColor(p.ink);
        content.addView(scaleLabel);

        SeekBar scaleBar = new SeekBar(activity);
        scaleBar.setMax(70); // 70..140
        scaleBar.setProgress(cfg.touchScale - 70);
        scaleBar.setOnSeekBarChangeListener(new SeekBar.OnSeekBarChangeListener() {
            public void onProgressChanged(SeekBar sb, int progress, boolean user) {
                scaleLabel.setText("Controller scale: " + (70 + progress) + "%");
            }
            public void onStartTrackingTouch(SeekBar sb) {}
            public void onStopTrackingTouch(SeekBar sb) {}
        });
        content.addView(scaleBar);

        TextView opacityLabel = new TextView(activity);
        opacityLabel.setText("Controller opacity: " + cfg.touchOpacity + "%");
        opacityLabel.setTextColor(p.ink);
        opacityLabel.setPadding(0, p.dp(8), 0, 0);
        content.addView(opacityLabel);

        SeekBar opacityBar = new SeekBar(activity);
        opacityBar.setMax(80); // 20..100
        opacityBar.setProgress(cfg.touchOpacity - 20);
        opacityBar.setOnSeekBarChangeListener(new SeekBar.OnSeekBarChangeListener() {
            public void onProgressChanged(SeekBar sb, int progress, boolean user) {
                opacityLabel.setText("Controller opacity: " + (20 + progress) + "%");
            }
            public void onStartTrackingTouch(SeekBar sb) {}
            public void onStopTrackingTouch(SeekBar sb) {}
        });
        content.addView(opacityBar);

        TextView ffHeading = new TextView(activity);
        ffHeading.setText("Fast-Forward Speed (1x audio pitch)");
        ffHeading.setTextSize(15);
        ffHeading.setTextColor(p.ink);
        ffHeading.setPadding(0, p.dp(12), 0, p.dp(4));
        content.addView(ffHeading);

        RadioGroup ffGroup = new RadioGroup(activity);
        ffGroup.setOrientation(LinearLayout.HORIZONTAL);
        for (int i = 0; i < FF_SPEED_NAMES.length; i++) {
            RadioButton rb = new RadioButton(activity);
            rb.setId(0x2200 + i);
            rb.setText(FF_SPEED_NAMES[i]);
            rb.setTextColor(p.ink);
            rb.setPadding(0, 0, p.dp(12), 0);
            ffGroup.addView(rb);
        }
        ffGroup.check(0x2200 + cfg.fastForwardSpeed);
        content.addView(ffGroup);

        CheckBox ffFrameSkipCheck = new CheckBox(activity);
        ffFrameSkipCheck.setText("Fast-Forward Frame-Skip (faster Horde/heavy battles, live)");
        ffFrameSkipCheck.setTextColor(p.ink);
        ffFrameSkipCheck.setChecked(cfg.fastForwardFrameSkip);
        ffFrameSkipCheck.setMinHeight(p.dp(46));
        content.addView(ffFrameSkipCheck);

        Spinner cpuClockSpinner = addThemedSpinnerRow(
                activity, content, p, "3DS CPU Clock Boost (fixes native Horde lag, live)", CPU_CLOCK_NAMES, cfg.cpuClockMode);

        CheckBox battleAutoHideCheck = new CheckBox(activity);
        battleAutoHideCheck.setText("Auto-hide touch controls in battles");
        battleAutoHideCheck.setTextColor(p.ink);
        battleAutoHideCheck.setChecked(cfg.battleAutoHide);
        battleAutoHideCheck.setMinHeight(p.dp(46));
        content.addView(battleAutoHideCheck);

        TextView qolHeading = new TextView(activity);
        qolHeading.setText("Gameplay QoL");
        qolHeading.setTextSize(15);
        qolHeading.setTextColor(p.ink);
        qolHeading.setPadding(0, p.dp(10), 0, p.dp(2));
        content.addView(qolHeading);

        CheckBox tradeEvoCheck = new CheckBox(activity);
        tradeEvoCheck.setText("Trade Evolution Fixes (offline evolution, takes effect on launch)");
        tradeEvoCheck.setTextColor(p.ink);
        tradeEvoCheck.setChecked(cfg.tradeEvoFixes);
        tradeEvoCheck.setMinHeight(p.dp(46));
        content.addView(tradeEvoCheck);

        CheckBox catchAllCheck = new CheckBox(activity);
        catchAllCheck.setText("Gotta Catch 'Em All! (both versions + starters + mythicals, on launch)");
        catchAllCheck.setTextColor(p.ink);
        catchAllCheck.setChecked(cfg.catchEmAll);
        catchAllCheck.setMinHeight(p.dp(46));
        content.addView(catchAllCheck);

        CheckBox hmFreedomCheck = new CheckBox(activity);
        hmFreedomCheck.setText("HM Freedom (Quick Field Moves without move slots, live)");
        hmFreedomCheck.setTextColor(p.ink);
        hmFreedomCheck.setChecked(cfg.hmFreedom);
        hmFreedomCheck.setMinHeight(p.dp(46));
        content.addView(hmFreedomCheck);

        CheckBox flyAnywhereCheck = new CheckBox(activity);
        flyAnywhereCheck.setText("Fly Anywhere (open Fly Map from any Pokémon's Summary, live)");
        flyAnywhereCheck.setTextColor(p.ink);
        flyAnywhereCheck.setChecked(cfg.flyAnywhere);
        flyAnywhereCheck.setMinHeight(p.dp(46));
        content.addView(flyAnywhereCheck);

        CheckBox noOutlinesCheck = new CheckBox(activity);
        noOutlinesCheck.setText("HD No Outlines (remove black 3D cel outlines, live)");
        noOutlinesCheck.setTextColor(p.ink);
        noOutlinesCheck.setChecked(cfg.noOutlines);
        noOutlinesCheck.setMinHeight(p.dp(46));
        content.addView(noOutlinesCheck);

        CheckBox fastMoveCheck = new CheckBox(activity);
        fastMoveCheck.setText("Turbo Movement / Fast Skates (2× walk, run & skate speed, live)");
        fastMoveCheck.setTextColor(p.ink);
        fastMoveCheck.setChecked(cfg.fastMovement);
        fastMoveCheck.setMinHeight(p.dp(46));
        content.addView(fastMoveCheck);

        TextView customBoyHeading = new TextView(activity);
        customBoyHeading.setText("Grayscale 3D Custom Boy & Skateboard (Reload ROM to apply RomFS)");
        customBoyHeading.setTextSize(15);
        customBoyHeading.setTextColor(p.ink);
        customBoyHeading.setPadding(0, p.dp(10), 0, p.dp(2));
        content.addView(customBoyHeading);

        CheckBox grayscaleBoyCheck = new CheckBox(activity);
        grayscaleBoyCheck.setText("Grayscale Custom Boy (3D Beanie & Hoodie)");
        grayscaleBoyCheck.setTextColor(p.ink);
        grayscaleBoyCheck.setChecked(cfg.grayscaleCustomBoy);
        grayscaleBoyCheck.setMinHeight(p.dp(46));
        content.addView(grayscaleBoyCheck);

        CheckBox unlockClothesCheck = new CheckBox(activity);
        unlockClothesCheck.setText("Unlock All Wardrobe Clothes (Kalos Boutique items on launch)");
        unlockClothesCheck.setTextColor(p.ink);
        unlockClothesCheck.setChecked(cfg.unlockAllClothes);
        unlockClothesCheck.setMinHeight(p.dp(46));
        content.addView(unlockClothesCheck);

        CheckBox customPortraitCheck = new CheckBox(activity);
        customPortraitCheck.setText("Custom Trainer Card Portrait (Off = 3D full-body player model)");
        customPortraitCheck.setTextColor(p.ink);
        customPortraitCheck.setChecked(cfg.customTrainerPortrait);
        customPortraitCheck.setMinHeight(p.dp(46));
        content.addView(customPortraitCheck);

        CheckBox skateboardCheck = new CheckBox(activity);
        skateboardCheck.setText("3D Skateboard (Replaces Bicycle + Text)");
        skateboardCheck.setTextColor(p.ink);
        skateboardCheck.setChecked(cfg.skateboardMode);
        skateboardCheck.setMinHeight(p.dp(46));
        content.addView(skateboardCheck);

        Spinner boardColorSpinner = addThemedSpinnerRow(
                activity, content, p, "Skateboard Board Color", SKATEBOARD_BOARD_COLOR_NAMES, cfg.skateboardBoardColor);
        Spinner wheelColorSpinner = addThemedSpinnerRow(
                activity, content, p, "Skateboard Wheel Color", SKATEBOARD_WHEEL_COLOR_NAMES, cfg.skateboardWheelColor);

        CheckBox followerCheck = new CheckBox(activity);
        followerCheck.setText("3D Following Pokémon (Gen 1–6 lead party follower, live)");
        followerCheck.setTextColor(p.ink);
        followerCheck.setChecked(cfg.followingPokemon);
        followerCheck.setMinHeight(p.dp(46));
        content.addView(followerCheck);

        CheckBox wildsCheck = new CheckBox(activity);
        wildsCheck.setText("3D Overworld Wild Pokémon (roaming route spawns, live)");
        wildsCheck.setTextColor(p.ink);
        wildsCheck.setChecked(cfg.overworldWilds);
        wildsCheck.setMinHeight(p.dp(46));
        content.addView(wildsCheck);

        TextView wildDensityLabel = new TextView(activity);
        wildDensityLabel.setText("Overworld Wild Spawn Density (1–6)");
        wildDensityLabel.setTextSize(14);
        wildDensityLabel.setTextColor(p.ink);
        wildDensityLabel.setPadding(0, p.dp(4), 0, p.dp(2));
        content.addView(wildDensityLabel);

        Spinner wildDensitySpinner = new Spinner(activity);
        ArrayAdapter<String> wildDensityAdapter = new ArrayAdapter<String>(
                activity, android.R.layout.simple_spinner_dropdown_item, WILD_DENSITY_NAMES) {
            @Override
            public View getView(int pos, View conv, ViewGroup parent) {
                TextView tv = (TextView) super.getView(pos, conv, parent);
                tv.setTextColor(p.ink);
                return tv;
            }
        };
        wildDensitySpinner.setAdapter(wildDensityAdapter);
        wildDensitySpinner.setSelection(Math.max(0, Math.min(5, cfg.overworldWildDensity - 1)));
        wildDensitySpinner.setMinimumHeight(p.dp(44));
        content.addView(wildDensitySpinner);

        CheckBox levelCapCheck = new CheckBox(activity);
        levelCapCheck.setText("Hard Badge Level Caps (Kalos Gym Ace caps, live)");
        levelCapCheck.setTextColor(p.ink);
        levelCapCheck.setChecked(cfg.hardLevelCap);
        levelCapCheck.setMinHeight(p.dp(46));
        content.addView(levelCapCheck);

        TextView expShareLabel = new TextView(activity);
        expShareLabel.setText("Modern Exp. Share (live)");
        expShareLabel.setTextSize(14);
        expShareLabel.setTextColor(p.ink);
        expShareLabel.setPadding(0, p.dp(4), 0, p.dp(2));
        content.addView(expShareLabel);

        Spinner expShareSpinner = new Spinner(activity);
        ArrayAdapter<String> expShareAdapter = new ArrayAdapter<String>(
                activity, android.R.layout.simple_spinner_dropdown_item, EXP_SHARE_MODE_NAMES) {
            @Override
            public View getView(int pos, View conv, ViewGroup parent) {
                TextView tv = (TextView) super.getView(pos, conv, parent);
                tv.setTextColor(p.ink);
                return tv;
            }
        };
        expShareSpinner.setAdapter(expShareAdapter);
        expShareSpinner.setSelection(Math.max(0, Math.min(2, cfg.expShareMode)));
        content.addView(expShareSpinner);

        CheckBox noEncCheck = new CheckBox(activity);
        noEncCheck.setText("No Random Encounters (invisible only; 3D wilds still battle)");
        noEncCheck.setTextColor(p.ink);
        noEncCheck.setChecked(cfg.noRandomEncounters);
        noEncCheck.setMinHeight(p.dp(46));
        content.addView(noEncCheck);

        CheckBox shinyLockCheck = new CheckBox(activity);
        shinyLockCheck.setText("Remove Shiny Locks (legendaries & gifts, live)");
        shinyLockCheck.setTextColor(p.ink);
        shinyLockCheck.setChecked(cfg.disableShinyLock);
        shinyLockCheck.setMinHeight(p.dp(46));
        content.addView(shinyLockCheck);

        TextView shinyLabel = new TextView(activity);
        shinyLabel.setText("Shiny Odds Multiplier (live)");
        shinyLabel.setTextSize(14);
        shinyLabel.setTextColor(p.ink);
        shinyLabel.setPadding(0, p.dp(6), 0, p.dp(2));
        content.addView(shinyLabel);

        Spinner shinySpinner = new Spinner(activity);
        ArrayAdapter<String> shinyAdapter = new ArrayAdapter<String>(
                activity, android.R.layout.simple_spinner_dropdown_item, SHINY_ODDS_NAMES) {
            @Override
            public View getView(int pos, View conv, ViewGroup parent) {
                TextView tv = (TextView) super.getView(pos, conv, parent);
                tv.setTextColor(p.ink);
                return tv;
            }
        };
        shinySpinner.setAdapter(shinyAdapter);
        shinySpinner.setSelection(cfg.shinyOddsMode);
        content.addView(shinySpinner);

        TextView repelLabel = new TextView(activity);
        repelLabel.setText("Repel Helper");
        repelLabel.setTextSize(14);
        repelLabel.setTextColor(p.ink);
        repelLabel.setPadding(0, p.dp(6), 0, p.dp(2));
        content.addView(repelLabel);

        Spinner repelSpinner = new Spinner(activity);
        ArrayAdapter<String> repelAdapter = new ArrayAdapter<String>(
                activity, android.R.layout.simple_spinner_dropdown_item, REPEL_MODE_NAMES) {
            @Override
            public View getView(int pos, View conv, ViewGroup parent) {
                TextView tv = (TextView) super.getView(pos, conv, parent);
                tv.setTextColor(p.ink);
                return tv;
            }
        };
        repelSpinner.setAdapter(repelAdapter);
        repelSpinner.setSelection(cfg.repelMode);
        content.addView(repelSpinner);

        TextView clockHeading = new TextView(activity);
        clockHeading.setText("Live RTC Clock Override");
        clockHeading.setTextSize(14);
        clockHeading.setTextColor(p.ink);
        clockHeading.setPadding(0, p.dp(6), 0, p.dp(2));
        content.addView(clockHeading);

        RadioGroup clockGroup = new RadioGroup(activity);
        clockGroup.setOrientation(LinearLayout.VERTICAL);
        for (int i = 0; i < CLOCK_NAMES.length; i++) {
            RadioButton rb = new RadioButton(activity);
            rb.setId(0x2400 + i);
            rb.setText(CLOCK_NAMES[i]);
            rb.setTextColor(p.ink);
            rb.setMinHeight(p.dp(38));
            clockGroup.addView(rb);
        }
        clockGroup.check(0x2400 + cfg.clockOverride);
        content.addView(clockGroup);

        AlertDialog[] holder = new AlertDialog[1];
        if (onPickSaveFolder != null) {
            TextView saveHeading = new TextView(activity);
            saveHeading.setText("PKForge External Save Folder (raw main save)");
            saveHeading.setTextSize(15);
            saveHeading.setTextColor(p.ink);
            saveHeading.setPadding(0, p.dp(14), 0, p.dp(2));
            content.addView(saveHeading);

            TextView saveStatus = new TextView(activity);
            saveStatus.setText(cfg.externalSaveLabel.isEmpty()
                    ? "Default (internal storage only)"
                    : "Active: " + cfg.externalSaveLabel);
            saveStatus.setTextSize(13);
            saveStatus.setTextColor(p.muted);
            content.addView(saveStatus);

            LinearLayout folderBtns = new LinearLayout(activity);
            folderBtns.setOrientation(LinearLayout.HORIZONTAL);
            folderBtns.setPadding(0, p.dp(6), 0, 0);

            Button pickBtn = new Button(activity);
            pickBtn.setText("Choose Folder…");
            pickBtn.setAllCaps(false);
            pickBtn.setBackground(p.button(Palette.SECONDARY));
            pickBtn.setTextColor(p.label(p.ink));
            pickBtn.setOnClickListener(v -> {
                if (holder[0] != null) holder[0].dismiss();
                onPickSaveFolder.run();
            });
            folderBtns.addView(pickBtn, new LinearLayout.LayoutParams(0, ViewGroup.LayoutParams.WRAP_CONTENT, 1));

            Button resetBtn = new Button(activity);
            resetBtn.setText("Reset Default");
            resetBtn.setAllCaps(false);
            resetBtn.setBackground(p.button(Palette.SECONDARY));
            resetBtn.setTextColor(p.label(p.ink));
            resetBtn.setEnabled(!cfg.externalSaveUri.isEmpty());
            resetBtn.setOnClickListener(v -> {
                cfg.externalSaveUri = "";
                cfg.externalSaveLabel = "";
                try {
                    cfg.save(activity);
                    saveStatus.setText("Default (internal storage only)");
                    resetBtn.setEnabled(false);
                    if (onResetSaveFolder != null) onResetSaveFolder.run();
                } catch (IOException e) {
                    Toast.makeText(activity, e.getMessage(), Toast.LENGTH_LONG).show();
                }
            });
            LinearLayout.LayoutParams resetLp = new LinearLayout.LayoutParams(0, ViewGroup.LayoutParams.WRAP_CONTENT, 1);
            resetLp.setMargins(p.dp(8), 0, 0, 0);
            folderBtns.addView(resetBtn, resetLp);
            content.addView(folderBtns);
        }

        ScrollView scroll = new ScrollView(activity);
        scroll.addView(content);

        final boolean[] handled = {false};
        AlertDialog dialog = new AlertDialog.Builder(activity, p.dialogTheme())
                .setTitle("Pokémon Z Settings")
                .setView(scroll)
                .setPositiveButton("Save", (d, w) -> {
                    handled[0] = true;
                    cfg.touchVisible = showPad.isChecked();
                    cfg.touchScale = 70 + scaleBar.getProgress();
                    cfg.touchOpacity = 20 + opacityBar.getProgress();
                    int checkedFf = ffGroup.getCheckedRadioButtonId() - 0x2200;
                    cfg.fastForwardSpeed = Math.max(0, Math.min(3, checkedFf));
                    cfg.fastForwardFrameSkip = ffFrameSkipCheck.isChecked();
                    cfg.cpuClockMode = Math.max(0, Math.min(2, cpuClockSpinner.getSelectedItemPosition()));
                    cfg.battleAutoHide = battleAutoHideCheck.isChecked();
                    cfg.tradeEvoFixes = tradeEvoCheck.isChecked();
                    cfg.catchEmAll = catchAllCheck.isChecked();
                    cfg.hmFreedom = hmFreedomCheck.isChecked();
                    cfg.flyAnywhere = flyAnywhereCheck.isChecked();
                    cfg.noOutlines = noOutlinesCheck.isChecked();
                    cfg.fastMovement = fastMoveCheck.isChecked();
                    cfg.grayscaleCustomBoy = grayscaleBoyCheck.isChecked();
                    cfg.unlockAllClothes = unlockClothesCheck.isChecked();
                    cfg.customTrainerPortrait = customPortraitCheck.isChecked();
                    cfg.skateboardMode = skateboardCheck.isChecked();
                    cfg.skateboardBoardColor = Math.max(0, Math.min(9, boardColorSpinner.getSelectedItemPosition()));
                    cfg.skateboardWheelColor = Math.max(0, Math.min(9, wheelColorSpinner.getSelectedItemPosition()));
                    cfg.followingPokemon = followerCheck.isChecked();
                    cfg.overworldWilds = wildsCheck.isChecked();
                    cfg.overworldWildDensity = Math.max(1, Math.min(6, wildDensitySpinner.getSelectedItemPosition() + 1));
                    cfg.hardLevelCap = levelCapCheck.isChecked();
                    cfg.expShareMode = Math.max(0, Math.min(2, expShareSpinner.getSelectedItemPosition()));
                    cfg.noRandomEncounters = noEncCheck.isChecked();
                    cfg.disableShinyLock = shinyLockCheck.isChecked();
                    cfg.shinyOddsMode = Math.max(0, Math.min(6, shinySpinner.getSelectedItemPosition()));
                    cfg.repelMode = Math.max(0, Math.min(2, repelSpinner.getSelectedItemPosition()));
                    int checkedClock = clockGroup.getCheckedRadioButtonId() - 0x2400;
                    cfg.clockOverride = Math.max(0, Math.min(5, checkedClock));
                    try {
                        cfg.save(activity);
                        if (onSaved != null) onSaved.run();
                    } catch (IOException e) {
                        Toast.makeText(activity, e.getMessage(), Toast.LENGTH_LONG).show();
                        if (onCancel != null) onCancel.run();
                    }
                })
                .setNegativeButton("Cancel", (d, w) -> {
                    handled[0] = true;
                    if (onCancel != null) onCancel.run();
                })
                .create();
        dialog.setOnCancelListener(d -> {
            if (!handled[0] && onCancel != null) onCancel.run();
        });
        holder[0] = dialog;
        dialog.show();
        p.dialog(dialog, false);
    }

    private static Spinner addThemedSpinnerRow(
            Activity activity,
            LinearLayout parent,
            Palette p,
            String labelText,
            String[] names,
            int selected) {
        TextView lbl = new TextView(activity);
        lbl.setText(labelText);
        lbl.setTextSize(14);
        lbl.setTextColor(p.ink);
        lbl.setPadding(0, p.dp(4), 0, p.dp(2));
        parent.addView(lbl);

        Spinner spinner = new Spinner(activity);
        ArrayAdapter<String> adapter = new ArrayAdapter<String>(
                activity, android.R.layout.simple_spinner_dropdown_item, names) {
            @Override
            public View getView(int pos, View conv, ViewGroup parentView) {
                TextView tv = (TextView) super.getView(pos, conv, parentView);
                tv.setTextColor(p.ink);
                return tv;
            }
        };
        spinner.setAdapter(adapter);
        spinner.setSelection(Math.max(0, Math.min(names.length - 1, selected)));
        spinner.setMinimumHeight(p.dp(44));
        parent.addView(spinner);
        return spinner;
    }
}
