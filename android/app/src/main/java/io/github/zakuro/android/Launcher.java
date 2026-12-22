package io.github.zakuro.android;

import android.app.*;
import android.content.*;
import android.content.pm.ShortcutInfo;
import android.content.pm.ShortcutManager;
import android.content.res.ColorStateList;
import android.content.res.Configuration;
import android.graphics.Bitmap;
import android.graphics.Outline;
import android.graphics.Typeface;
import android.graphics.drawable.ColorDrawable;
import android.graphics.drawable.GradientDrawable;
import android.graphics.drawable.Icon;
import android.hardware.display.DisplayManager;
import android.net.Uri;
import android.os.*;
import android.text.*;
import android.text.format.DateUtils;
import android.view.*;
import android.widget.*;
import java.io.File;
import java.nio.charset.StandardCharsets;
import java.util.*;
import org.json.JSONArray;
import org.json.JSONObject;

/**
 * First-Time Setup + Screen 09 Main Menu Launcher for Pokémon Z.
 * - No ROM imported: renders the emerald-navy tech circuit First-Time Setup screen.
 * - ROM imported: automatically opens Screen 09 (Pokémon Z Splash + Glass Continue Card + New Game / Options / Settings).
 */
public final class Launcher extends Activity {
    private static final int IMPORT = 1, REPLACE_CODE = 2, REPLACE_TEXTURES = 3, IMPORT_DRIVER = 4, EXPORT_SAVE = 5, RESTORE_SAVE = 6, EXPORT_FRONTEND = 7, READ_IISU = 8, WRITE_IISU = 9, REPLACE_MODS = 10, IMPORT_LOSSLESS = 11, EXPORT_DIAGNOSTICS = 12, EXPORT_SETTINGS = 13, IMPORT_SETTINGS = 14, IMPORT_CHEATS = 15, IMPORT_ADDON = 16, IMPORT_CAMERA = 17, BUILD_ROM = 18, EXPORT_CODE = 20;
    private String pendingSaveId;
    private Uri pendingIisu;
    private String pendingCodeId, pendingTextureId, pendingModId, pendingDriverId, pendingCheatId, pendingAddonId, pendingCameraId, pendingExportCodeId;
    private boolean pendingIncludeTextures;
    private int pendingBuildJobs = 1;

    private FrameLayout rootHost;
    private int insetL, insetT, insetR, insetB;
    private LinearLayout saveSummaryHost;
    private Button primaryCtaBtn;
    private Button continuePlayBtn;
    private TextView status;
    private ProgressBar progress;

    // Library scan cache: showLibrary() rescans.
    private List<String> ids = new ArrayList<>();
    private final Map<String, String> names = new HashMap<>(), summaries = new HashMap<>();
    private final Map<String, Long> lastPlayed = new HashMap<>(), playMs = new HashMap<>();
    private final Set<String> interpreted = new HashSet<>(); // imported without native code (title.so)
    private String focused; // active ROM shown on Main Menu and external second display
    private Presentation second;
    private final DisplayManager.DisplayListener displayWatch = new DisplayManager.DisplayListener() {
        public void onDisplayAdded(int display) { showSecond(); }
        public void onDisplayRemoved(int display) { showSecond(); }
        public void onDisplayChanged(int display) { }
    };
    private static final Map<String, Bitmap> icons = new HashMap<>();
    private ImportTask task;
    Palette p;

    @Override public void onCreate(Bundle state) {
        Diagnostics.installCrashHandler(this);
        setTheme(android.R.style.Theme_Material_NoActionBar);
        super.onCreate(state);
        if (state != null) {
            String iisu = state.getString("pendingIisu");
            if (iisu != null) pendingIisu = Uri.parse(iisu);
            pendingCodeId = state.getString("pendingCodeId");
            pendingTextureId = state.getString("pendingTextureId");
            pendingModId = state.getString("pendingModId");
            pendingCheatId = state.getString("pendingCheatId");
            pendingAddonId = state.getString("pendingAddonId");
            pendingCameraId = state.getString("pendingCameraId");
            pendingDriverId = state.getString("pendingDriverId");
            pendingSaveId = state.getString("pendingSaveId");
            pendingExportCodeId = state.getString("pendingExportCodeId");
            pendingIncludeTextures = state.getBoolean("pendingIncludeTextures", false);
            pendingBuildJobs = state.getInt("pendingBuildJobs", 1);
        }
        p = new Palette(this);
        getWindow().setBackgroundDrawable(new ColorDrawable(0xff060d18));
        getWindow().setSoftInputMode(WindowManager.LayoutParams.SOFT_INPUT_ADJUST_RESIZE);
        getWindow().setDecorFitsSystemWindows(false);
        WindowManager.LayoutParams wlp = getWindow().getAttributes();
        wlp.layoutInDisplayCutoutMode = WindowManager.LayoutParams.LAYOUT_IN_DISPLAY_CUTOUT_MODE_ALWAYS;
        getWindow().setAttributes(wlp);

        rootHost = new FrameLayout(this);
        rootHost.setBackgroundColor(0xff060d18);
        rootHost.setOnApplyWindowInsetsListener((view, insets) -> {
            android.graphics.Insets bars = insets.getInsets(
                    WindowInsets.Type.systemBars() | WindowInsets.Type.displayCutout() | WindowInsets.Type.ime());
            boolean changed = bars.left != insetL || bars.top != insetT || bars.right != insetR || bars.bottom != insetB;
            insetL = bars.left;
            insetT = bars.top;
            insetR = bars.right;
            insetB = bars.bottom;
            if (changed) applyInsetsPadding();
            return insets;
        });
        setContentView(rootHost);
        rootHost.requestApplyInsets();

        WindowInsetsController controller = getWindow().getInsetsController();
        if (controller != null) {
            controller.setSystemBarsAppearance(
                    0,
                    WindowInsetsController.APPEARANCE_LIGHT_STATUS_BARS
                            | WindowInsetsController.APPEARANCE_LIGHT_NAVIGATION_BARS);
        }

        task = (ImportTask) getFragmentManager().findFragmentByTag("import");
        if (task == null) {
            task = new ImportTask();
            getFragmentManager().beginTransaction().add(task, "import").commit();
        }
        if (!task.busy) LosslessImport.clean(getFilesDir());

        showLibrary();
        update();
        if (state == null && Updater.due(this)) task.checkUpdate(getApplicationContext(), false);
    }

    private void applyInsetsPadding() {
        View shell = rootHost != null ? rootHost.findViewWithTag("inset_shell") : null;
        if (shell != null) {
            shell.setPadding(insetL, insetT, insetR, insetB);
        }
    }

    private View heldA; // the view that had focus when A went down: A clicks that one on release
    private void clickHeld(KeyEvent event, View focus) {
        if (event.getAction() == KeyEvent.ACTION_DOWN) { if (event.getRepeatCount() == 0) heldA = focus; return; }
        View view = heldA; heldA = null;
        if (event.getAction() == KeyEvent.ACTION_UP && view != null && view.isAttachedToWindow() && view.isEnabled()) view.performClick();
    }
    private static ScrollView firstScroll(View view) {
        if (!view.isShown()) return null;
        if (view instanceof ScrollView) return (ScrollView) view;
        if (view instanceof ViewGroup) for (int i = 0; i < ((ViewGroup) view).getChildCount(); i++) { ScrollView found = firstScroll(((ViewGroup) view).getChildAt(i)); if (found != null) return found; }
        return null;
    }
    int dp(int value) { return Math.round(value * getResources().getDisplayMetrics().density); }
    int dp(float value) { return Math.round(value * getResources().getDisplayMetrics().density); }

    @Override public boolean dispatchKeyEvent(KeyEvent event) {
        if (event.getKeyCode() == KeyEvent.KEYCODE_BUTTON_A) {
            clickHeld(event, getCurrentFocus());
            return true;
        }
        if (event.getKeyCode() == KeyEvent.KEYCODE_BUTTON_B) {
            if (event.getAction() == KeyEvent.ACTION_UP) hideKeyboard(getWindow());
            return true;
        }
        int code = event.getKeyCode();
        String activeId = resolveActiveRomId();
        if (activeId != null && (code == KeyEvent.KEYCODE_BUTTON_Y || code == KeyEvent.KEYCODE_BUTTON_X)) {
            if (event.getAction() == KeyEvent.ACTION_UP) {
                if (code == KeyEvent.KEYCODE_BUTTON_Y) options(activeId);
                else openStandaloneOptions(activeId);
            }
            return true;
        }
        if (code == KeyEvent.KEYCODE_BUTTON_START) {
            if (event.getAction() == KeyEvent.ACTION_UP) tools();
            return true;
        }
        return super.dispatchKeyEvent(event);
    }

    private boolean hideKeyboard(Window window) {
        WindowInsets insets = window.getDecorView().getRootWindowInsets();
        if (insets != null && insets.isVisible(WindowInsets.Type.ime()) && window.getInsetsController() != null) {
            window.getInsetsController().hide(WindowInsets.Type.ime()); return true;
        }
        return false;
    }

    private AlertDialog controllerDialog(AlertDialog dialog) { return controllerDialog(dialog, false); }
    AlertDialog controllerDialog(AlertDialog dialog, boolean cancelFocused) {
        dialog.setOnShowListener(window -> {
            p.dialog(dialog, false);
            dialog.getWindow().getDecorView().post(() -> {
                View now = dialog.getCurrentFocus(); if (now instanceof Button && now.getTag() != null) return;
                Button first = dialog.getButton(cancelFocused ? DialogInterface.BUTTON_NEGATIVE : DialogInterface.BUTTON_POSITIVE), cancel = dialog.getButton(DialogInterface.BUTTON_NEGATIVE);
                if ((first == null || !first.requestFocusFromTouch()) && cancel != null) cancel.requestFocusFromTouch();
            });
        });
        dialog.setOnKeyListener((window, code, event) -> {
            if (code == KeyEvent.KEYCODE_BUTTON_A) {
                clickHeld(event, dialog.getCurrentFocus());
                return true;
            }
            if (code == KeyEvent.KEYCODE_BUTTON_L1 || code == KeyEvent.KEYCODE_BUTTON_R1) {
                ScrollView page = firstScroll(dialog.getWindow().getDecorView());
                if (page == null) return false;
                if (event.getAction() == KeyEvent.ACTION_UP) page.smoothScrollBy(0, (code == KeyEvent.KEYCODE_BUTTON_L1 ? -1 : 1) * (page.getHeight() - page.getPaddingTop() - page.getPaddingBottom()));
                return true;
            }
            if (code == KeyEvent.KEYCODE_BUTTON_B) {
                if (event.getAction() == KeyEvent.ACTION_UP && !hideKeyboard(dialog.getWindow())) dialog.cancel();
                return true;
            }
            return false;
        });
        return dialog;
    }

    LinearLayout column() { LinearLayout layout = new LinearLayout(this); layout.setOrientation(LinearLayout.VERTICAL); return layout; }
    TextView text(String value, int size, int color) { return text(this, value, size, color); }
    static TextView text(Context context, String value, int size, int color) {
        TextView text = new TextView(context); text.setText(value); text.setTextSize(size); text.setTextColor(color);
        if (size >= 20) { text.setTypeface(Typeface.create("sans-serif-medium", Typeface.NORMAL)); text.setAccessibilityHeading(true); } return text;
    }
    static TextView styledText(Context context, String value, float sp, int color, boolean bold) {
        TextView tv = new TextView(context);
        tv.setText(value);
        tv.setTextSize(sp);
        tv.setTextColor(color);
        if (bold) tv.setTypeface(Typeface.DEFAULT_BOLD);
        return tv;
    }
    Button button(String label, boolean primary, String tag) {
        Button button = new Button(this); button.setText(label); button.setAllCaps(false); button.setTextSize(15); button.setTag(tag);
        button.setBackground(p.button(primary ? Palette.PRIMARY : Palette.SECONDARY)); button.setTextColor(p.label(p.ink));
        button.setMinHeight(dp(62)); button.setMinWidth(dp(98)); button.setPadding(dp(23), dp(15), dp(23), dp(15)); return button;
    }

    @Override protected void onResume() { super.onResume(); if (rootHost != null) { showLibrary(); update(); } }

    @Override protected void onActivityResult(int request, int result, Intent intent) {
        super.onActivityResult(request, result, intent);
        if (PokeZFashionDialog.handleActivityResult(this, request, result, intent)) return;
        if (PokeZHookTrackerDialog.handleActivityResult(this, request, result, intent)) return;
        if (SaveManager.handleActivityResult(this, request, result, intent)) return;
        if (request == READ_IISU && result == RESULT_OK && intent != null && intent.getData() != null) {
            pendingIisu = intent.getData();
            try {
                getContentResolver().takePersistableUriPermission(pendingIisu, Intent.FLAG_GRANT_READ_URI_PERMISSION);
                Intent output = new Intent(Intent.ACTION_CREATE_DOCUMENT).setType("application/json").addCategory(Intent.CATEGORY_OPENABLE);
                output.putExtra(Intent.EXTRA_TITLE, "emuladores-zakuro.json"); startActivityForResult(output, WRITE_IISU);
            } catch (Exception e) { pendingIisu = null; task.errorTitle = "Choosing the iiSU catalog failed"; task.error = "Cannot retain access to the selected catalog: " + e.getMessage(); update(); }
        }
        if (request == WRITE_IISU) {
            Uri input = pendingIisu; pendingIisu = null;
            if (result == RESULT_OK && input != null && intent != null && intent.getData() != null)
                task.prepareIisu(getApplicationContext(), input, intent.getData());
            else if (input != null) try { getContentResolver().releasePersistableUriPermission(input, Intent.FLAG_GRANT_READ_URI_PERMISSION); } catch (Exception ignored) { }
        }
        if (request == EXPORT_FRONTEND && result == RESULT_OK && intent != null && intent.getData() != null)
            task.exportFrontend(getApplicationContext(), intent.getData());
        if (request == EXPORT_SAVE || request == RESTORE_SAVE) {
            String id = pendingSaveId; pendingSaveId = null;
            if (result == RESULT_OK && id != null && intent != null && intent.getData() != null) {
                Uri uri = intent.getData();
                if (request == EXPORT_SAVE) task.transferSave(getApplicationContext(), id, uri, false);
                else controllerDialog(new AlertDialog.Builder(this, p.dialogTheme()).setTitle("Restore saves for " + name(id) + "?")
                        .setMessage("This replaces this game's in-game saves with the selected backup. Your current saves are kept as a local recovery copy. Close the game first. Quick save states are not included; start the game normally afterward.")
                        .setPositiveButton("Restore", (d, w) -> task.transferSave(getApplicationContext(), id, uri, true))
                        .setNegativeButton("Cancel", null).create(), true).show();
            }
        }
        if (request == IMPORT && result == RESULT_OK && intent != null && intent.getData() != null)
            task.start(getApplicationContext(), intent.getData(), pendingIncludeTextures);
        if (request == BUILD_ROM && result == RESULT_OK && intent != null && intent.getData() != null)
            launchRomBuild(intent.getData());
        if (request == IMPORT_DRIVER) {
            String id = pendingDriverId; pendingDriverId = null;
            if (result == RESULT_OK && id != null && intent != null && intent.getData() != null)
                task.importDriver(getApplicationContext(), id, intent.getData());
        }
        if (request == IMPORT_LOSSLESS && result == RESULT_OK && intent != null && intent.getData() != null)
            task.importLossless(getApplicationContext(), intent.getData());
        if (result == RESULT_OK && intent != null && intent.getData() != null) {
            if (request == EXPORT_DIAGNOSTICS) task.exportDiagnostics(getApplicationContext(), intent.getData());
            if (request == EXPORT_SETTINGS) task.exportSettings(getApplicationContext(), intent.getData());
            if (request == IMPORT_SETTINGS) task.importSettings(getApplicationContext(), intent.getData());
        }
        if (request == REPLACE_CODE) {
            String id = pendingCodeId; pendingCodeId = null;
            if (result == RESULT_OK && id != null && intent != null && intent.getData() != null)
                task.replaceCode(getApplicationContext(), id, intent.getData());
        }
        if (request == REPLACE_TEXTURES) {
            String id = pendingTextureId; pendingTextureId = null;
            if (result == RESULT_OK && id != null && intent != null && intent.getData() != null)
                task.replaceTextures(getApplicationContext(), id, intent.getData());
        }
        if (request == REPLACE_MODS) {
            String id = pendingModId; pendingModId = null;
            if (result == RESULT_OK && id != null && intent != null && intent.getData() != null)
                task.replaceMods(getApplicationContext(), id, intent.getData());
        }
        if (request == IMPORT_CHEATS) {
            String id = pendingCheatId; pendingCheatId = null;
            if (result == RESULT_OK && id != null && intent != null && intent.getData() != null)
                task.importCheats(getApplicationContext(), id, intent.getData());
        }
        if (request == IMPORT_ADDON) {
            String id = pendingAddonId; pendingAddonId = null;
            if (result == RESULT_OK && id != null && intent != null && intent.getData() != null)
                task.importAddon(getApplicationContext(), id, intent.getData());
        }
        if (request == IMPORT_CAMERA) {
            String id = pendingCameraId; pendingCameraId = null;
            if (result == RESULT_OK && id != null && intent != null && intent.getData() != null)
                task.importCamera(getApplicationContext(), id, intent.getData());
        }
        if (request == EXPORT_CODE) {
            String id = pendingExportCodeId; pendingExportCodeId = null;
            if (result == RESULT_OK && id != null && intent != null && intent.getData() != null) {
                Uri destUri = intent.getData();
                new Thread(() -> {
                    String msg;
                    try {
                        long bytes = SaveManager.exportNativeCode(getApplicationContext(), id, destUri);
                        msg = "Exported title.so (" + (bytes / 1024) + " KB)";
                    } catch (Exception e) {
                        msg = "Export failed: " + e.getMessage();
                    }
                    final String text = msg;
                    runOnUiThread(() -> Toast.makeText(Launcher.this, text, Toast.LENGTH_LONG).show());
                }, "pokez-export-so").start();
            }
        }
    }

    @Override protected void onSaveInstanceState(Bundle state) {
        if (pendingIisu != null) state.putString("pendingIisu", pendingIisu.toString());
        if (pendingDriverId != null) state.putString("pendingDriverId", pendingDriverId);
        if (pendingSaveId != null) state.putString("pendingSaveId", pendingSaveId);
        if (pendingCodeId != null) state.putString("pendingCodeId", pendingCodeId);
        if (pendingTextureId != null) state.putString("pendingTextureId", pendingTextureId);
        if (pendingModId != null) state.putString("pendingModId", pendingModId);
        if (pendingCheatId != null) state.putString("pendingCheatId", pendingCheatId);
        if (pendingAddonId != null) state.putString("pendingAddonId", pendingAddonId);
        if (pendingCameraId != null) state.putString("pendingCameraId", pendingCameraId);
        if (pendingExportCodeId != null) state.putString("pendingExportCodeId", pendingExportCodeId);
        state.putBoolean("pendingIncludeTextures", pendingIncludeTextures);
        state.putInt("pendingBuildJobs", pendingBuildJobs);
        super.onSaveInstanceState(state);
    }

    void importDriver(String id) {
        if (busyNotice()) return;
        pendingDriverId = id;
        Intent intent = new Intent(Intent.ACTION_OPEN_DOCUMENT).setType("application/zip").addCategory(Intent.CATEGORY_OPENABLE);
        intent.addFlags(Intent.FLAG_GRANT_READ_URI_PERMISSION);
        startActivityForResult(intent, IMPORT_DRIVER);
    }

    void importLossless() {
        if (busyNotice()) return;
        startActivityForResult(new Intent(Intent.ACTION_OPEN_DOCUMENT).setType("*/*").addCategory(Intent.CATEGORY_OPENABLE), IMPORT_LOSSLESS);
    }

    void focusFirst(AlertDialog dialog) {
        View decor = dialog.getWindow().getDecorView();
        decor.post(() -> {
            ArrayList<View> found = new ArrayList<>();
            decor.addFocusables(found, View.FOCUS_DOWN, View.FOCUSABLES_ALL);
            for (View view : found) if (view instanceof Button && view.getTag() != null) { view.requestFocusFromTouch(); return; }
            Button close = dialog.getButton(DialogInterface.BUTTON_NEGATIVE); if (close != null) close.requestFocusFromTouch();
        });
    }

    boolean busy() { return task != null && task.busy; }
    private boolean busyNotice() { if (!busy()) return false; Toast.makeText(this, "An import is running. Wait for it to finish.", Toast.LENGTH_LONG).show(); return true; }

    /** Tools / Menu chooser (also Start). */
    private void tools() {
        String[][] items = {
            {"Build ROM on-device (.3ds / .cci)…", "Compile a decrypted Pokémon X or Pokémon Y ROM directly on your phone (no PC required)."},
            {"Import pre-built game folder…", "Import an already-built folder containing your ROM and title.so."},
            {"Gameplay Options / QoL Toggles…", "Standalone virtual controller, movement speed, Progression & Sun/Moon 3D settings."},
            {"Default settings…", "Settings every game starts with until you change them in that game's Settings."},
            {"Setup help", "What a game folder needs, and how to play."},
            {"Frontends…", "Export launch files so another game frontend can start your games."},
            {"Storage…", "See free space and delete old imports and backups you no longer need."},
            {"Export diagnostics…", "Save a text file with app, device, crash and builder log details to attach to a bug report."},
            {"Hook Test Tracker & Export…", "Inspect verified CRO hook progress, hit counts & timestamps, and export a Markdown checklist."},
            {"Export settings…", "Save every game's settings and controller mapping to a file."},
            {"Import settings…", "Load a file saved with Export settings. If anything in it is invalid, nothing is changed."},
            {"Check for updates…", "Look for a newer Pokémon Z on GitHub, and choose whether to check when the app opens."}};
        String activeId = resolveActiveRomId();
        chooser("Tools & Setup", GameImport.nightly(this) ? items : Arrays.copyOf(items, 11),
            new Runnable[]{
                this::startBuildRom,
                () -> help(true),
                () -> openStandaloneOptions(activeId != null ? activeId : ""),
                () -> SettingsDialog.show(this, GameSettings.DEFAULTS, null, "All games", false, this::showLibrary, null, null, null, null),
                () -> help(false),
                this::frontends,
                () -> StorageDialog.show(this),
                this::exportDiagnostics,
                () -> PokeZHookTrackerDialog.show(this, p),
                this::exportSettings,
                this::importSettings,
                this::updates});
    }

    private void openStandaloneOptions(String id) {
        PokeZCompanion.showStandaloneGameplayOptions(
                this,
                p,
                id,
                false,
                this::pickSaveFolder,
                () -> Toast.makeText(this, "External save folder reset to default", Toast.LENGTH_SHORT).show(),
                null,
                () -> {
                    String active = resolveActiveRomId();
                    if (active != null && saveSummaryHost != null) loadMainMenuSaveAsync(active);
                });
    }

    private void updates() {
        SharedPreferences prefs = Updater.preferences(this);
        LinearLayout content = column(); content.setPadding(dp(24), dp(8), dp(24), dp(12));
        content.addView(text("This is version " + Updater.installed(this) + ". Checking contacts GitHub and sends nothing about you or your games. "
                + "An update installs over this app; your games, saves and settings stay.", 16, p.ink));
        CheckBox auto = new CheckBox(this); auto.setText("Check for updates when the app opens"); auto.setTextColor(p.ink); auto.setMinHeight(dp(56));
        auto.setChecked(prefs.getBoolean("auto", true)); auto.setOnCheckedChangeListener((v, on) -> prefs.edit().putBoolean("auto", on).apply()); content.addView(auto);
        ScrollView scroll = new ScrollView(this); scroll.addView(content);
        controllerDialog(new AlertDialog.Builder(this, p.dialogTheme()).setTitle("Updates").setView(scroll)
                .setPositiveButton("Check now", (d, w) -> task.checkUpdate(getApplicationContext(), true)).setNegativeButton("Close", null).create()).show();
    }

    private void offer(Updater.Release update) {
        controllerDialog(new AlertDialog.Builder(this, p.dialogTheme()).setTitle("Version " + update.version() + " is available")
                .setMessage(update.name + "\n\nInstalling replaces this app in place: your games, saves and settings stay. Exit a running game to the library first. "
                        + "Android may ask you to allow installs from Zakuroishi and to confirm the update.")
                .setPositiveButton("Install", (d, w) -> task.install(getApplicationContext(), update.file))
                .setNegativeButton("Later", (d, w) -> update.file.delete()).setOnCancelListener(d -> update.file.delete()).create(), true).show();
    }

    private void chooser(String title, String[][] items, Runnable[] actions) {
        LinearLayout content = column(); content.setPadding(dp(24), dp(8), dp(24), dp(12));
        AlertDialog[] dialog = new AlertDialog[1];
        for (int i = 0; i < items.length; i++) {
            Runnable action = actions[i];
            Button b = button(items[i][0], false, "choice." + i); b.setOnClickListener(v -> { dialog[0].dismiss(); action.run(); });
            LinearLayout.LayoutParams size = new LinearLayout.LayoutParams(-1, -2); size.setMargins(0, dp(i == 0 ? 0 : 8), 0, 0); content.addView(b, size);
            content.addView(text(items[i][1], 14, p.muted));
        }
        ScrollView scroll = new ScrollView(this); scroll.addView(content);
        dialog[0] = controllerDialog(new AlertDialog.Builder(this, p.dialogTheme()).setTitle(title).setView(scroll).setNegativeButton("Close", null).create());
        dialog[0].show(); focusFirst(dialog[0]);
    }

    private void pin(String id) {
        Bitmap art = icons.get(id);
        ShortcutInfo info = new ShortcutInfo.Builder(this, id).setShortLabel(names.get(id)).setLongLabel(names.get(id))
                .setIcon(art != null ? Icon.createWithBitmap(art) : Icon.createWithResource(this, getApplicationInfo().icon))
                .setIntent(new Intent(Intent.ACTION_VIEW, Uri.parse("zakuro://game/" + id)).setPackage(getPackageName())).build();
        try { getSystemService(ShortcutManager.class).requestPinShortcut(info, null); }
        catch (IllegalStateException e) { Toast.makeText(this, "The home screen can't add a shortcut right now.", Toast.LENGTH_LONG).show(); }
    }

    private void pickDocument(boolean create, String type, String title, int request) {
        if (busyNotice()) return;
        Intent intent = new Intent(create ? Intent.ACTION_CREATE_DOCUMENT : Intent.ACTION_OPEN_DOCUMENT).addCategory(Intent.CATEGORY_OPENABLE).setType(type);
        if (create) intent.putExtra(Intent.EXTRA_TITLE, title + "-" + new java.text.SimpleDateFormat("yyyyMMdd-HHmmss", Locale.ROOT).format(new Date()) + (type.equals("text/plain") ? ".txt" : ".json"));
        try { startActivityForResult(intent, request); }
        catch (ActivityNotFoundException e) { Toast.makeText(this, "No document picker is available on this device.", Toast.LENGTH_LONG).show(); }
    }
    private void exportDiagnostics() { pickDocument(true, "text/plain", "PokemonZ-diagnostics", EXPORT_DIAGNOSTICS); }
    private void exportSettings() { pickDocument(true, "application/json", "PokemonZ-settings", EXPORT_SETTINGS); }
    private void importSettings() { pickDocument(false, "*/*", null, IMPORT_SETTINGS); }

    void saves(String id) {
        if (busyNotice()) return;
        boolean hasExt = !PokeZConfig.load(this).externalSaveUri.isEmpty();
        String folderSub = hasExt
                ? "Active: " + SaveManager.describeSyncedPath(this, id) + " · Change folder, sync, or reset."
                : "Currently internal storage. Pick a public folder (e.g. Documents/PokemonZ) for easy PKForge access.";
        String[][] items = {
            {"Save Location Folder (PKForge)…", folderSub},
            {"Kalos Companion…", "Pokédex lookup, Gen 6 Type Checker, Route Radar, Egg/Day Care tracker & Box/Bag Auto-Sorter."},
            {"Wardrobe Studio…", "Customize Calem/Serena outfits, unlock all Kalos boutique clothes & toggle HD No Outlines / Fast Skates."},
            {"Backup / Restore Slots (1–3)…", "Save or restore raw PKForge-compatible main save snapshots in 3 local atomic slots."},
            {"Sync with PKForge Save Folder", "Manually push/pull raw 415 KB Gen 6 main save files with your chosen external folder."},
            {"Export Save ZIP…", "Package all in-game save files into a ZIP archive."},
            {"Restore Save ZIP…", "Restore in-game saves from a previously exported ZIP archive."}};
        chooser("Saves · " + name(id), items,
            new Runnable[]{
                () -> SaveManager.showSaveLocationDialog(this, p, id, false, () -> {
                    if (saveSummaryHost != null) loadMainMenuSaveAsync(id);
                }),
                () -> PokeZCompanion.show(this, p, id, false, null),
                () -> PokeZFashionDialog.show(this, p, id, false, null, null),
                () -> openSaveSlots(id),
                () -> syncExternalSaveNow(id),
                () -> pickSave(id, false),
                () -> pickSave(id, true)});
    }

    private void openPokeZSettings() {
        String activeId = resolveActiveRomId();
        openStandaloneOptions(activeId != null ? activeId : "");
    }

    private void pickSaveFolder() {
        String activeId = resolveActiveRomId();
        SaveManager.launchFolderPicker(this, activeId != null ? activeId : "", false, () -> {
            String current = resolveActiveRomId();
            if (current != null && saveSummaryHost != null) loadMainMenuSaveAsync(current);
        });
    }

    private void openSaveSlots(String id) {
        LinearLayout content = column();
        content.setPadding(dp(20), dp(12), dp(20), dp(12));
        content.addView(text("Raw decrypted 415 KB Gen 6 main saves — directly compatible with PKForge.", 13, p.muted));
        AlertDialog[] holder = new AlertDialog[1];
        for (int s = 1; s <= 3; s++) {
            final int slot = s;
            LinearLayout row = column();
            row.setPadding(0, dp(12), 0, dp(6));
            TextView lbl = text("Slot " + slot + " · " + SaveManager.slotInfo(this, id, slot), 15, p.ink);
            row.addView(lbl);

            LinearLayout btns = new LinearLayout(this);
            btns.setPadding(0, dp(6), 0, 0);
            Button saveBtn = button("Save Slot " + slot, false, "slot.save." + slot);
            saveBtn.setOnClickListener(v -> new Thread(() -> {
                String msg;
                try { msg = SaveManager.backupSlot(getApplicationContext(), id, slot); }
                catch (Exception e) { msg = e.getMessage(); }
                final String finalMsg = msg;
                runOnUiThread(() -> {
                    lbl.setText("Slot " + slot + " · " + SaveManager.slotInfo(Launcher.this, id, slot));
                    Toast.makeText(Launcher.this, finalMsg, Toast.LENGTH_LONG).show();
                });
            }, "pokez-slot-save").start());
            btns.addView(saveBtn, new LinearLayout.LayoutParams(0, -2, 1));

            Button restoreBtn = button("Restore", false, "slot.restore." + slot);
            restoreBtn.setOnClickListener(v -> new Thread(() -> {
                String msg;
                try { msg = SaveManager.restoreSlot(getApplicationContext(), id, slot); }
                catch (Exception e) { msg = e.getMessage(); }
                final String finalMsg = msg;
                runOnUiThread(() -> {
                    Toast.makeText(Launcher.this, finalMsg, Toast.LENGTH_LONG).show();
                    if (saveSummaryHost != null) loadMainMenuSaveAsync(id);
                });
            }, "pokez-slot-restore").start());
            LinearLayout.LayoutParams rlp = new LinearLayout.LayoutParams(0, -2, 1);
            rlp.setMargins(dp(8), 0, 0, 0);
            btns.addView(restoreBtn, rlp);
            row.addView(btns);
            content.addView(row);
        }
        ScrollView scroll = new ScrollView(this);
        scroll.addView(content);
        holder[0] = controllerDialog(new AlertDialog.Builder(this, p.dialogTheme())
                .setTitle("Backup Slots · " + name(id))
                .setView(scroll)
                .setNegativeButton("Close", null)
                .create());
        holder[0].show();
    }

    private void syncExternalSaveNow(String id) {
        PokeZConfig cfg = PokeZConfig.load(this);
        if (cfg.externalSaveUri.isEmpty()) {
            Toast.makeText(this, "Choose a PKForge External Save Folder first.", Toast.LENGTH_LONG).show();
            openPokeZSettings();
            return;
        }
        new Thread(() -> {
            String pulled = SaveManager.syncFromExternal(getApplicationContext(), id);
            String pushed = pulled == null ? SaveManager.syncToExternal(getApplicationContext(), id) : null;
            final String msg = pulled != null ? pulled : (pushed != null ? pushed : "External PKForge save already up to date.");
            runOnUiThread(() -> {
                Toast.makeText(Launcher.this, msg, Toast.LENGTH_LONG).show();
                if (saveSummaryHost != null) loadMainMenuSaveAsync(id);
            });
        }, "pokez-manual-sync").start();
    }

    private void exportCode(String id) {
        if (busyNotice()) return;
        File soFile;
        try {
            soFile = new File(GameImport.active(this, id), "code/title.so");
        } catch (Exception e) {
            Toast.makeText(this, e.getMessage(), Toast.LENGTH_LONG).show();
            return;
        }
        if (!soFile.isFile() || soFile.length() == 0) {
            Toast.makeText(this, "No built title.so found for this game.", Toast.LENGTH_LONG).show();
            return;
        }
        pendingExportCodeId = id;
        Intent intent = new Intent(Intent.ACTION_CREATE_DOCUMENT)
                .addCategory(Intent.CATEGORY_OPENABLE)
                .setType("application/octet-stream");
        intent.putExtra(Intent.EXTRA_TITLE, "title-" + id + ".so");
        try {
            startActivityForResult(intent, EXPORT_CODE);
        } catch (ActivityNotFoundException e) {
            pendingExportCodeId = null;
            Toast.makeText(this, "No document picker is available on this device.", Toast.LENGTH_LONG).show();
        }
    }

    private void pickSave(String id, boolean restore) {
        if (busyNotice()) return;
        try (SaveArchive.Guard ignored = SaveArchive.lock(getFilesDir(), id)) {
            SaveArchive.recover(getFilesDir(), id);
        } catch (Exception e) {
            controllerDialog(new AlertDialog.Builder(this, p.dialogTheme()).setTitle("Saves unavailable").setMessage(e.getMessage()).setPositiveButton("OK", null).create()).show();
            return;
        }
        Intent intent = new Intent(restore ? Intent.ACTION_OPEN_DOCUMENT : Intent.ACTION_CREATE_DOCUMENT)
                .addCategory(Intent.CATEGORY_OPENABLE).setType(restore ? "*/*" : "application/zip");
        intent.addFlags(restore ? Intent.FLAG_GRANT_READ_URI_PERMISSION : Intent.FLAG_GRANT_WRITE_URI_PERMISSION);
        if (!restore) intent.putExtra(Intent.EXTRA_TITLE, "PokemonZ-" + id + "-" + new java.text.SimpleDateFormat("yyyyMMdd-HHmmss", Locale.ROOT).format(new Date()) + ".zip");
        pendingSaveId = id;
        try { startActivityForResult(intent, restore ? RESTORE_SAVE : EXPORT_SAVE); }
        catch (ActivityNotFoundException e) { pendingSaveId = null; Toast.makeText(this, "No document picker is available on this device.", Toast.LENGTH_LONG).show(); }
    }

    private void replaceCode(String id) {
        if (busyNotice()) return;
        pendingCodeId = id;
        Intent intent = new Intent(Intent.ACTION_OPEN_DOCUMENT);
        intent.setType("*/*"); intent.addCategory(Intent.CATEGORY_OPENABLE);
        intent.addFlags(Intent.FLAG_GRANT_READ_URI_PERMISSION);
        startActivityForResult(intent, REPLACE_CODE);
    }
    private void replaceTextures(String id) {
        if (busyNotice()) return;
        pendingTextureId = id;
        Intent intent = new Intent(Intent.ACTION_OPEN_DOCUMENT_TREE);
        intent.addFlags(Intent.FLAG_GRANT_READ_URI_PERMISSION | Intent.FLAG_GRANT_PREFIX_URI_PERMISSION);
        startActivityForResult(intent, REPLACE_TEXTURES);
    }
    void importCheats(String id) {
        if (busyNotice()) return;
        pendingCheatId = id;
        Intent intent = new Intent(Intent.ACTION_OPEN_DOCUMENT).setType("*/*").addCategory(Intent.CATEGORY_OPENABLE);
        intent.addFlags(Intent.FLAG_GRANT_READ_URI_PERMISSION);
        try { startActivityForResult(intent, IMPORT_CHEATS); }
        catch (ActivityNotFoundException e) { pendingCheatId = null; Toast.makeText(this, "No document picker is available on this device.", Toast.LENGTH_LONG).show(); }
    }
    void importCamera(String id) {
        if (busyNotice()) return;
        pendingCameraId = id;
        Intent intent = new Intent(Intent.ACTION_OPEN_DOCUMENT).setType("image/*").addCategory(Intent.CATEGORY_OPENABLE);
        intent.addFlags(Intent.FLAG_GRANT_READ_URI_PERMISSION);
        try { startActivityForResult(intent, IMPORT_CAMERA); }
        catch (ActivityNotFoundException e) { pendingCameraId = null; Toast.makeText(this, "No document picker is available on this device.", Toast.LENGTH_LONG).show(); }
    }
    void importAddon(String id) {
        if (busyNotice()) return;
        pendingAddonId = id;
        Intent intent = new Intent(Intent.ACTION_OPEN_DOCUMENT).setType("*/*").addCategory(Intent.CATEGORY_OPENABLE);
        intent.addFlags(Intent.FLAG_GRANT_READ_URI_PERMISSION);
        try { startActivityForResult(intent, IMPORT_ADDON); }
        catch (ActivityNotFoundException e) { pendingAddonId = null; Toast.makeText(this, "No document picker is available on this device.", Toast.LENGTH_LONG).show(); }
    }
    private void replaceMods(String id) {
        if (busyNotice()) return;
        pendingModId = id;
        Intent intent = new Intent(Intent.ACTION_OPEN_DOCUMENT_TREE);
        intent.addFlags(Intent.FLAG_GRANT_READ_URI_PERMISSION | Intent.FLAG_GRANT_PREFIX_URI_PERMISSION);
        startActivityForResult(intent, REPLACE_MODS);
    }

    private SharedPreferences settings() { return GameSettings.preferences(this); }
    private String name(String id) {
        if (id == null || id.isEmpty()) return "Pokémon Z";
        String saved = settings().getString(id + ".name", "").trim(); if (!saved.isEmpty()) return saved;
        try { return GameMetadata.name(GameImport.active(this, id), id); } catch (Exception e) { return "Game " + (id.length() > 8 ? id.substring(8) : id); }
    }

    private void startBuildRom() {
        if (busyNotice()) return;
        String verdict = Builder.judge();
        String[] parts = verdict.split("\n", 3);
        String tier = parts.length > 0 ? parts[0] : "warned";
        int jobs = 1;
        try { if (parts.length > 1) jobs = Math.max(1, Integer.parseInt(parts[1].trim())); } catch (NumberFormatException ignored) {}
        String why = parts.length > 2 ? parts[2].trim() : "";
        final int chosenJobs = jobs;
        if ("fine".equals(tier)) {
            pickRomToBuild(chosenJobs);
            return;
        }
        String title = "blocked".equals(tier) ? "Device warning" : "ROM build notice";
        String msg = (why.isEmpty() ? "Compiling a 3DS ROM takes a few minutes and a few GB of free storage." : why)
                + "\n\nKeep the device plugged in or screen active until the notification finishes.";
        controllerDialog(new AlertDialog.Builder(this, p.dialogTheme())
                .setTitle(title)
                .setMessage(msg)
                .setPositiveButton("blocked".equals(tier) ? "Try anyway" : "Choose ROM…", (d, w) -> pickRomToBuild("blocked".equals(tier) ? 1 : chosenJobs))
                .setNegativeButton("Cancel", null)
                .create()).show();
    }

    private void pickRomToBuild(int jobs) {
        pendingBuildJobs = Math.max(1, jobs);
        if (Build.VERSION.SDK_INT >= 33 && checkSelfPermission("android.permission.POST_NOTIFICATIONS") != android.content.pm.PackageManager.PERMISSION_GRANTED) {
            requestPermissions(new String[]{"android.permission.POST_NOTIFICATIONS"}, 101);
        }
        Intent intent = new Intent(Intent.ACTION_OPEN_DOCUMENT).setType("*/*").addCategory(Intent.CATEGORY_OPENABLE);
        intent.addFlags(Intent.FLAG_GRANT_READ_URI_PERMISSION);
        try { startActivityForResult(intent, BUILD_ROM); }
        catch (ActivityNotFoundException e) { Toast.makeText(this, "No document picker is available on this device.", Toast.LENGTH_LONG).show(); }
    }

    private void launchRomBuild(Uri romUri) {
        if (busyNotice()) return;
        String pickedName = "game.3ds";
        try (android.database.Cursor c = getContentResolver().query(romUri, new String[]{android.provider.OpenableColumns.DISPLAY_NAME}, null, null, null)) {
            if (c != null && c.moveToFirst() && c.getString(0) != null) pickedName = c.getString(0);
        } catch (Exception ignored) {}
        final String lower = pickedName.toLowerCase(Locale.ROOT);
        if (!lower.endsWith(".3ds") && !lower.endsWith(".cci")) {
            controllerDialog(new AlertDialog.Builder(this, p.dialogTheme())
                    .setTitle("Unsupported ROM file")
                    .setMessage("Choose a decrypted .3ds or .cci ROM (such as Pokémon X or Pokémon Y).")
                    .setPositiveButton("OK", null).create()).show();
            return;
        }
        task.busy = true;
        task.error = null;
        task.errorTitle = "On-device ROM build failed";
        task.message = "Starting on-device compiler for " + pickedName + "…";
        if (progress != null) progress.setIndeterminate(true);
        update();

        ResultReceiver receiver = new ResultReceiver(new Handler(Looper.getMainLooper())) {
            @Override protected void onReceiveResult(int code, Bundle data) {
                if (isFinishing()) return;
                if (code == Builder.PROGRESS) {
                    int done = data.getInt("done", 0), of = data.getInt("of", 0);
                    String note = data.getString("note", "");
                    task.message = note == null || note.isEmpty() ? "Building ROM…" : note;
                    if (progress != null) {
                        if (of > 0) {
                            progress.setIndeterminate(false);
                            progress.setMax(of);
                            progress.setProgress(done);
                        } else {
                            progress.setIndeterminate(true);
                        }
                    }
                    update();
                } else if (code == Builder.GAME_DONE) {
                    String err = data.getString("error");
                    String titleId = data.getString("titleId");
                    if (err != null && !err.isEmpty()) {
                        task.errorTitle = "On-device ROM build failed";
                        task.error = err + "\n\nCheck Tools → Export diagnostics for the full compiler log.";
                    } else if (titleId != null) {
                        setActiveRomId(titleId);
                        try {
                            File codeFile = new File(GameImport.active(Launcher.this, titleId), "code/title.so");
                            if (codeFile.isFile()) {
                                task.errorTitle = "Game built on-device";
                                task.error = GameImport.codeReport(codeFile);
                            }
                        } catch (Exception ignored) {}
                    }
                } else if (code == Builder.FINISHED) {
                    task.busy = false;
                    if (progress != null) progress.setIndeterminate(true);
                    if (data.getInt("built", 0) > 0) {
                        task.message = "Game built and added. You're ready to play.";
                        showLibrary();
                    } else {
                        task.message = "ROM build failed. See details or Export diagnostics.";
                    }
                    update();
                }
            }
        };

        Intent svc = new Intent(this, Builder.class)
                .putExtra("rom", romUri.toString())
                .putExtra("name", pickedName)
                .putExtra("jobs", pendingBuildJobs)
                .putExtra("receiver", receiver);
        startForegroundService(svc);
    }

    private void help(boolean importing) {
        String folder = GameImport.nightly(this)
                ? "Choose a decrypted .3ds / .cci ROM to compile title.so directly on your device, or import an already-built game folder."
                : "Choose Build from ROM (.3ds / .cci) to compile native game code directly on your phone (no PC needed), or import a prebuilt folder containing your ROM and matching title.so.";
        String body = importing ? folder + "\n\nOnly add games you trust. Setup help in Tools has the details."
                : "1. " + folder + "\n\n"
                + "2. Texture packs are optional. Leave Include texture pack off to add just the game. You can attach a pack later from Settings.\n\n"
                + "3. Add or build the ROM, then select Tap to Continue. Reimporting keeps this app's saves.\n\n"
                + "Native game code must be built for Pokémon Z / Zakuroishi Android ABI 8 (ABI 4 to 7 code still runs; rebuilding it runs faster).\n\n"
                + "Native library interface documentation:\nhttps://github.com/fearkov/3dsrecomp/blob/730fbac3b104a904d1a3d2faab8b3c903fad7a09/docs/interface.md";
        LinearLayout content = column(); content.setPadding(dp(24), dp(8), dp(24), dp(12));
        TextView instructions = text(body, 16, p.ink);
        android.text.util.Linkify.addLinks(instructions, java.util.regex.Pattern.compile("https://\\S+"), null);
        instructions.setMovementMethod(android.text.method.LinkMovementMethod.getInstance()); content.addView(instructions);
        CheckBox include = new CheckBox(this); include.setText("Include texture pack (optional, folder import)"); include.setTextColor(p.ink); include.setMinHeight(dp(56));
        include.setChecked(false); if (importing) content.addView(include);
        ScrollView scroll = new ScrollView(this); scroll.addView(content);
        AlertDialog.Builder dialog = new AlertDialog.Builder(this, p.dialogTheme()).setTitle(importing ? "Import Pokémon ROM / Folder" : "Getting started").setView(scroll);
        if (importing) dialog.setPositiveButton("Build from ROM…", (d, which) -> startBuildRom())
                .setNeutralButton("Import folder…", (d, which) -> {
                    pendingIncludeTextures = include.isChecked();
                    Intent intent = new Intent(Intent.ACTION_OPEN_DOCUMENT_TREE); intent.addFlags(Intent.FLAG_GRANT_READ_URI_PERMISSION | Intent.FLAG_GRANT_PREFIX_URI_PERMISSION); startActivityForResult(intent, IMPORT);
                }).setNegativeButton("Cancel", null); else dialog.setPositiveButton("Got it", null); controllerDialog(dialog.create()).show();
    }

    private void showLibrary() { scan(); render(); }

    private void scan() {
        File[] files = new File(getFilesDir(), "imports").listFiles(); Set<String> found = new HashSet<>();
        if (files != null) for (File file : files) if (file.getName().matches("[0-9A-F]{16}\\.active(\\.bak)?")) found.add(file.getName().substring(0, 16));
        DisplayManager displays = (DisplayManager) getSystemService(DISPLAY_SERVICE);
        boolean secondDisplay = displays != null && displays.getDisplays(DisplayManager.DISPLAY_CATEGORY_PRESENTATION).length > 0;
        ids = new ArrayList<>(found); names.clear(); summaries.clear(); lastPlayed.clear(); playMs.clear(); interpreted.clear();
        SharedPreferences played = getSharedPreferences("played", Context.MODE_MULTI_PROCESS);
        for (String id : ids) {
            names.put(id, name(id)); lastPlayed.put(id, played.getLong(id + ".last", 0)); playMs.put(id, played.getLong(id + ".ms", 0));
            summaries.put(id, summary(id, secondDisplay));
            try { if (!new File(GameImport.active(this, id), "code/title.so").isFile()) interpreted.add(id); } catch (Exception ignored) { }
            if (!icons.containsKey(id)) try {
                int[] pixels = GameMetadata.romIcon(new File(GameImport.active(this, id), "game/game.3ds"));
                icons.put(id, pixels == null ? null : Bitmap.createBitmap(pixels, GameMetadata.ICON, GameMetadata.ICON, Bitmap.Config.ARGB_8888));
            } catch (Exception e) { icons.put(id, null); }
        }
        ids = sorted(ids, names, lastPlayed, playMs, sortOrder());
        focused = resolveActiveRomId();
    }

    private String resolveActiveRomId() {
        if (ids.isEmpty()) return null;
        String pref = getSharedPreferences("launcher", MODE_PRIVATE).getString("active_rom", "");
        if (pref != null && ids.contains(pref)) return pref;
        if (ids.contains("0004000000055D00")) return "0004000000055D00";
        if (ids.contains("0004000000055E00")) return "0004000000055E00";
        return ids.get(0);
    }

    private void setActiveRomId(String id) {
        if (id == null || id.isEmpty()) return;
        getSharedPreferences("launcher", MODE_PRIVATE).edit().putString("active_rom", id).apply();
        focused = id;
    }

    static final String[] SORTS = {"Last played", "Name", "Play time"};
    /** The library order: 0 last played (never played last), 1 name A-Z, 2 play time (most first); ties by name. */
    static List<String> sorted(Collection<String> ids, Map<String, String> names, Map<String, Long> last, Map<String, Long> ms, int order) {
        java.text.Collator collator = java.text.Collator.getInstance(); collator.setStrength(java.text.Collator.SECONDARY);
        List<String> out = new ArrayList<>(ids);
        out.sort((a, b) -> {
            int by = order == 0 ? Long.compare(last.get(b), last.get(a)) : order == 2 ? Long.compare(ms.get(b), ms.get(a)) : 0;
            return by != 0 ? by : collator.compare(names.get(a), names.get(b));
        });
        return out;
    }
    private int sortOrder() { return Math.max(0, Math.min(SORTS.length - 1, getSharedPreferences("launcher", MODE_PRIVATE).getInt("sort", 0))); }

    private String summary(String id, boolean secondDisplay) {
        String summary = GameSettings.resolutionName(GameSettings.resolution(GameSettings.load(this, id).resolution)) + " resolution";
        try { if (new File(GameImport.active(this, id), "data/mods/" + id + "/textures").isDirectory()) summary += settings().getBoolean(id + ".textures", true) ? " · HD textures" : " · Original textures";
            else summary += " · Original textures";
        } catch (Exception e) { return "Files unavailable"; }
        return secondDisplay ? summary + (GameSettings.load(this, id).flag("dual_display") ? " · Second screen on" : "") : summary;
    }

    // =========================================================================
    // FIRST-TIME SETUP & SCREEN 09 MAIN MENU RENDERING
    // =========================================================================
    private void render() {
        if (rootHost == null) return;
        rootHost.removeAllViews();
        saveSummaryHost = null;
        continuePlayBtn = null;
        primaryCtaBtn = null;

        String activeId = resolveActiveRomId();
        focused = activeId;
        if (activeId == null) {
            renderFirstTimeSetup();
        } else {
            renderMainMenu(activeId);
        }
        secondScreen();
        update();
    }

    /** First-Time Setup screen matching media_1796846577667_80a4d847.jpg. */
    private void renderFirstTimeSetup() {
        rootHost.setBackground(PokeZTheme.firstTimeCircuitBackdrop(this));

        LinearLayout shell = new LinearLayout(this);
        shell.setOrientation(LinearLayout.VERTICAL);
        shell.setTag("inset_shell");
        shell.setPadding(insetL, insetT, insetR, insetB);

        // Top Header Bar
        LinearLayout topBar = new LinearLayout(this);
        topBar.setOrientation(LinearLayout.HORIZONTAL);
        topBar.setGravity(Gravity.CENTER_VERTICAL);
        topBar.setBackgroundColor(0xcc07121b);
        topBar.setPadding(dp(20), dp(10), dp(20), dp(10));

        LinearLayout brandCol = new LinearLayout(this);
        brandCol.setOrientation(LinearLayout.VERTICAL);
        brandCol.addView(styledText(this, "Pokémon Z", 18.5f, 0xffffffff, true));
        brandCol.addView(styledText(this, "First-Time Setup • No ROM Loaded", 11.5f, 0xff5eead4, false));
        topBar.addView(brandCol, new LinearLayout.LayoutParams(0, -2, 1f));

        FrameLayout gearBtn = iconTileButton(PokeZTheme.ICON_SETTINGS, 0xffe2e8f0, "Default Settings",
                () -> SettingsDialog.show(this, GameSettings.DEFAULTS, null, "All games", false, this::showLibrary, null, null, null, null));
        topBar.addView(gearBtn);

        FrameLayout helpBtn = textTileButton("?", 0xffe2e8f0, "Tools & Setup Help", this::tools);
        LinearLayout.LayoutParams hlp = new LinearLayout.LayoutParams(dp(38), dp(38));
        hlp.setMarginStart(dp(8));
        topBar.addView(helpBtn, hlp);

        TextView verTv = styledText(this, "v" + Updater.installed(this), 11.5f, 0xff94a3b8, false);
        LinearLayout.LayoutParams vlp = new LinearLayout.LayoutParams(-2, -2);
        vlp.setMarginStart(dp(12));
        topBar.addView(verTv, vlp);
        shell.addView(topBar);

        View divider = new View(this);
        divider.setBackgroundColor(0x443ee0bd);
        shell.addView(divider, new LinearLayout.LayoutParams(-1, Math.max(1, dp(1))));

        // Centered Scrollable Glass Card Container
        ScrollView scroll = new ScrollView(this);
        scroll.setFillViewport(true);
        scroll.setVerticalScrollBarEnabled(false);

        FrameLayout centerWrap = new FrameLayout(this);
        centerWrap.setPadding(dp(20), dp(16), dp(20), dp(16));

        android.util.DisplayMetrics dm = getResources().getDisplayMetrics();
        int cardW = Math.min(dp(640), Math.max(dp(300), dm.widthPixels - insetL - insetR - dp(40)));

        LinearLayout card = new LinearLayout(this);
        card.setOrientation(LinearLayout.VERTICAL);
        card.setGravity(Gravity.CENTER_HORIZONTAL);
        card.setBackground(PokeZTheme.firstTimeGlassCard(this));
        card.setPadding(dp(28), dp(22), dp(28), dp(20));

        TextView welcome = styledText(this, "WELCOME TO POKÉMON Z", 21f, 0xffffffff, true);
        welcome.setLetterSpacing(0.04f);
        welcome.setGravity(Gravity.CENTER);
        card.addView(welcome);

        TextView sub = styledText(this,
                "Import an authentic Pokémon X or Y ROM file to initialize live companion features, cartography, and radar tracking.",
                12.5f, 0xffcbd5e1, false);
        sub.setGravity(Gravity.CENTER);
        sub.setPadding(dp(8), dp(6), dp(8), dp(14));
        card.addView(sub);

        View emblem = PokeZTheme.zygardeHexEmblemView(this, 104);
        card.addView(emblem);

        TextView zTitle = styledText(this, "POKÉMON Z", 20f, 0xffffffff, true);
        zTitle.setLetterSpacing(0.06f);
        zTitle.setPadding(0, dp(8), 0, dp(6));
        card.addView(zTitle);

        TextView warnPill = styledText(this, "⚠ NO ROM LOADED", 11f, 0xfffcd34d, true);
        GradientDrawable warnBg = new GradientDrawable();
        warnBg.setColor(0x66452707);
        warnBg.setCornerRadius(dp(12));
        warnBg.setStroke(Math.max(1, dp(1)), 0xffd97706);
        warnPill.setBackground(warnBg);
        warnPill.setPadding(dp(12), dp(4), dp(12), dp(4));
        card.addView(warnPill);

        Button importBtn = new Button(this);
        importBtn.setText("IMPORT POKÉMON X OR Y ROM");
        importBtn.setAllCaps(false);
        importBtn.setTextSize(14.5f);
        importBtn.setTypeface(Typeface.DEFAULT_BOLD);
        importBtn.setTextColor(0xffffffff);
        importBtn.setStateListAnimator(null);
        importBtn.setMinimumHeight(dp(50));
        importBtn.setPadding(dp(26), dp(12), dp(26), dp(12));
        importBtn.setBackground(PokeZTheme.battleGlossCmd(this, 0xff34d399, 0xff10b981, 0xff059669, 0xffa7f3d0, 10));
        importBtn.setOnClickListener(v -> startBuildRom());
        importBtn.setFocusedByDefault(true);
        primaryCtaBtn = importBtn;
        LinearLayout.LayoutParams iblp = new LinearLayout.LayoutParams(-2, -2);
        iblp.topMargin = dp(16);
        card.addView(importBtn, iblp);

        TextView fileTypes = styledText(this, "Select .3ds, .cia, .zip, or .cxi file", 11.5f, 0xff94a3b8, false);
        fileTypes.setPadding(0, dp(6), 0, dp(2));
        card.addView(fileTypes);

        TextView folderLink = styledText(this, "Have a pre-built folder? Import folder…", 11.5f, 0xff5eead4, true);
        folderLink.setPadding(dp(8), dp(4), dp(8), dp(8));
        folderLink.setOnClickListener(v -> help(true));
        card.addView(folderLink);

        progress = new ProgressBar(this, null, android.R.attr.progressBarStyleHorizontal);
        progress.setIndeterminate(true);
        progress.setIndeterminateTintList(ColorStateList.valueOf(0xff34d399));
        progress.setVisibility(View.GONE);
        LinearLayout.LayoutParams plp = new LinearLayout.LayoutParams(-1, dp(4));
        plp.topMargin = dp(4);
        card.addView(progress, plp);

        status = styledText(this, "", 12f, 0xff93c5fd, false);
        status.setGravity(Gravity.CENTER);
        status.setFontFeatureSettings("tnum");
        status.setPadding(0, dp(6), 0, dp(4));
        status.setVisibility(View.GONE);
        card.addView(status);

        String[] bullets = {
            "• Live Map & Route Radar for Pokémon Z",
            "• Encounters, Spawns & Cellular Form Tracking",
            "• Zygarde, Xerneas, Yveltal & Mega Evolution Support"
        };
        LinearLayout bulletCol = new LinearLayout(this);
        bulletCol.setOrientation(LinearLayout.VERTICAL);
        bulletCol.setGravity(Gravity.CENTER_HORIZONTAL);
        bulletCol.setPadding(0, dp(8), 0, dp(10));
        for (String b : bullets) {
            TextView bt = styledText(this, b, 12f, 0xffe2e8f0, false);
            bt.setGravity(Gravity.CENTER);
            bt.setPadding(0, dp(2), 0, dp(2));
            bulletCol.addView(bt);
        }
        card.addView(bulletCol);

        TextView foot = styledText(this,
                "Supports decrypted 3DS ROM files. Companion data, wild encounters, and RomFS enhancements will configure automatically.",
                10.5f, 0xff94a3b8, false);
        foot.setGravity(Gravity.CENTER);
        card.addView(foot);

        centerWrap.addView(card, new FrameLayout.LayoutParams(cardW, -2, Gravity.CENTER));
        scroll.addView(centerWrap);
        shell.addView(scroll, new LinearLayout.LayoutParams(-1, 0, 1f));
        rootHost.addView(shell, new FrameLayout.LayoutParams(-1, -1));
        PokeZTheme.applyTreeFont(this, shell);
        PokeZTheme.applyTextShadow(this, importBtn);
        PokeZTheme.makeClickablesInteractive(shell);
        PokeZTheme.animateDialogEnter(centerWrap);
        importBtn.requestFocus();
    }

    /** Screen 09 (Master Spec Sheet 2): Pokémon Z Splash + Glass Continue Card + New Game / Options / Settings. */
    private void renderMainMenu(String activeId) {
        rootHost.setBackground(null);
        rootHost.setBackgroundColor(0xff060c18);

        ImageView splashBg = new ImageView(this);
        splashBg.setScaleType(ImageView.ScaleType.CENTER_CROP);
        splashBg.setImageDrawable(PokeZTheme.titleScreenSplashDrawable(this));
        splashBg.setImportantForAccessibility(View.IMPORTANT_FOR_ACCESSIBILITY_NO);
        rootHost.addView(splashBg, new FrameLayout.LayoutParams(-1, -1));

        // Subtle bottom readability gradient so the Continue Card & action pills stay crisp over artwork
        View vignette = new View(this);
        vignette.setBackground(new GradientDrawable(
                GradientDrawable.Orientation.TOP_BOTTOM,
                new int[]{0x00040914, 0xb8040914}));
        int vigH = Math.max(dp(180), Math.round(getResources().getDisplayMetrics().heightPixels * 0.45f));
        rootHost.addView(vignette, new FrameLayout.LayoutParams(-1, vigH, Gravity.BOTTOM));

        LinearLayout shell = new LinearLayout(this);
        shell.setOrientation(LinearLayout.VERTICAL);
        shell.setTag("inset_shell");
        shell.setPadding(insetL, insetT, insetR, insetB);

        // Top subtle floating utility bar
        LinearLayout topBar = new LinearLayout(this);
        topBar.setOrientation(LinearLayout.HORIZONTAL);
        topBar.setGravity(Gravity.CENTER_VERTICAL);
        topBar.setPadding(dp(18), dp(12), dp(18), dp(6));

        LinearLayout romChip = new LinearLayout(this);
        romChip.setOrientation(LinearLayout.HORIZONTAL);
        romChip.setGravity(Gravity.CENTER_VERTICAL);
        romChip.setBackground(PokeZTheme.glassPanel(this, 0xc80d1b32, 0xd807101f, 0x667dd3fc, 1, 10));
        romChip.setPadding(dp(10), dp(6), dp(12), dp(6));
        Bitmap romBmp = icons.get(activeId);
        if (romBmp != null) {
            ImageView iv = new ImageView(this);
            iv.setImageBitmap(romBmp);
            LinearLayout.LayoutParams ilp = new LinearLayout.LayoutParams(dp(22), dp(22));
            ilp.setMarginEnd(dp(8));
            romChip.addView(iv, ilp);
        }
        String chipLabel = names.get(activeId) + (ids.size() > 1 ? " ▾" : "");
        romChip.addView(styledText(this, chipLabel, 12.5f, 0xffe2e8f0, true));
        romChip.setOnClickListener(v -> openRomSwitcher(activeId));
        topBar.addView(romChip);

        topBar.addView(new View(this), new LinearLayout.LayoutParams(0, 1, 1f));

        TextView savesBtn = styledText(this, "Saves & Data", 12f, 0xffe2e8f0, true);
        savesBtn.setBackground(PokeZTheme.glassPanel(this, 0xc80d1b32, 0xd807101f, 0x667dd3fc, 1, 10));
        savesBtn.setPadding(dp(12), dp(7), dp(12), dp(7));
        savesBtn.setOnClickListener(v -> saves(activeId));
        topBar.addView(savesBtn);

        FrameLayout toolsBtn = textTileButton("⋯", 0xffe2e8f0, "Tools & Library", this::tools);
        LinearLayout.LayoutParams tlp = new LinearLayout.LayoutParams(dp(36), dp(36));
        tlp.setMarginStart(dp(8));
        topBar.addView(toolsBtn, tlp);
        shell.addView(topBar);

        // Optional Build/Import progress bar + status pill
        progress = new ProgressBar(this, null, android.R.attr.progressBarStyleHorizontal);
        progress.setIndeterminate(true);
        progress.setIndeterminateTintList(ColorStateList.valueOf(0xff38bdf8));
        progress.setVisibility(View.GONE);
        LinearLayout.LayoutParams plp = new LinearLayout.LayoutParams(-1, dp(4));
        plp.setMargins(dp(18), dp(2), dp(18), 0);
        shell.addView(progress, plp);

        status = styledText(this, "", 12f, 0xffbae6fd, false);
        status.setFontFeatureSettings("tnum");
        status.setGravity(Gravity.CENTER);
        status.setPadding(dp(18), dp(4), dp(18), dp(4));
        status.setVisibility(View.GONE);
        shell.addView(status);

        // Flexible spacer pushes the bottom deck over the splash artwork cleanly
        shell.addView(new View(this), new LinearLayout.LayoutParams(-1, 0, 1f));

        boolean wide = getResources().getConfiguration().screenWidthDp >= 560;
        LinearLayout bottomDeck = new LinearLayout(this);
        bottomDeck.setOrientation(wide ? LinearLayout.HORIZONTAL : LinearLayout.VERTICAL);
        bottomDeck.setGravity(wide ? Gravity.BOTTOM : Gravity.CENTER_HORIZONTAL);
        bottomDeck.setPadding(dp(20), dp(8), dp(20), dp(16));

        // 1. Bottom-Left Glass CONTINUE Card
        LinearLayout continueCard = new LinearLayout(this);
        continueCard.setOrientation(LinearLayout.VERTICAL);
        continueCard.setBackground(PokeZTheme.glassPanel(this, 0xd90b182e, 0xe8060f1e, 0x887dd3fc, 1, 14));
        continueCard.setPadding(dp(16), dp(14), dp(16), dp(14));

        LinearLayout cardHdr = new LinearLayout(this);
        cardHdr.setOrientation(LinearLayout.HORIZONTAL);
        cardHdr.setGravity(Gravity.CENTER_VERTICAL);
        cardHdr.addView(styledText(this, "▶ ", 12f, 0xff38bdf8, true));
        cardHdr.addView(styledText(this, "CONTINUE", 15f, 0xffffffff, true), new LinearLayout.LayoutParams(0, -2, 1f));
        String romShort = activeId.endsWith("5D00") ? "Pokémon X" : activeId.endsWith("5E00") ? "Pokémon Y" : "Gen 6";
        cardHdr.addView(styledText(this, romShort, 11f, 0xff93c5fd, true));
        continueCard.addView(cardHdr);

        saveSummaryHost = new LinearLayout(this);
        saveSummaryHost.setOrientation(LinearLayout.VERTICAL);
        saveSummaryHost.setPadding(0, dp(8), 0, dp(10));
        saveSummaryHost.addView(styledText(this, "Reading Kalos save file…", 12f, 0xff94a3b8, false));
        continueCard.addView(saveSummaryHost);

        continuePlayBtn = new Button(this);
        continuePlayBtn.setText("TAP TO CONTINUE");
        continuePlayBtn.setAllCaps(false);
        continuePlayBtn.setTextSize(14f);
        continuePlayBtn.setTypeface(Typeface.DEFAULT_BOLD);
        continuePlayBtn.setTextColor(0xffffffff);
        continuePlayBtn.setStateListAnimator(null);
        continuePlayBtn.setMinimumHeight(dp(44));
        continuePlayBtn.setBackground(PokeZTheme.battleGlossCmd(this, 0xff38bdf8, 0xff2563eb, 0xff1d4ed8, 0xffbae6fd, 10));
        continuePlayBtn.setOnClickListener(v -> play(
                activeId,
                SaveManager.findMainSaveFile(this, activeId).isFile()
                        ? GameLaunch.BOOT_CONTINUE : GameLaunch.BOOT_NEW_GAME));
        continuePlayBtn.setFocusedByDefault(true);
        PokeZTheme.applyTextShadow(this, continuePlayBtn);
        android.animation.ObjectAnimator pulse = android.animation.ObjectAnimator.ofFloat(
                continuePlayBtn, "alpha", 1f, 0.86f);
        pulse.setDuration(1150);
        pulse.setRepeatMode(android.animation.ValueAnimator.REVERSE);
        pulse.setRepeatCount(android.animation.ValueAnimator.INFINITE);
        pulse.start();
        primaryCtaBtn = continuePlayBtn;
        continueCard.addView(continuePlayBtn, new LinearLayout.LayoutParams(-1, -2));

        if (wide) {
            int cardWidth = Math.min(dp(370), Math.round(getResources().getDisplayMetrics().widthPixels * 0.44f));
            bottomDeck.addView(continueCard, new LinearLayout.LayoutParams(cardWidth, -2));
            bottomDeck.addView(new View(this), new LinearLayout.LayoutParams(0, 1, 1f));
        } else {
            bottomDeck.addView(continueCard, new LinearLayout.LayoutParams(-1, -2));
        }

        // 2. Bottom-Right Stacked Glossy Pills: NEW GAME | MYSTERY GIFT | OPTIONS | SETTINGS
        LinearLayout pillCol = new LinearLayout(this);
        pillCol.setOrientation(LinearLayout.VERTICAL);
        pillCol.setGravity(Gravity.CENTER_HORIZONTAL);
        if (!wide) pillCol.setPadding(0, dp(12), 0, 0);

        Button newGameBtn = mainMenuPill("NEW GAME",
                PokeZTheme.battleGlossCmd(this, 0xff3b82f6, 0xff2563eb, 0xff1d4ed8, 0xff93c5fd, 11),
                () -> confirmNewGame(activeId));
        pillCol.addView(newGameBtn, new LinearLayout.LayoutParams(-1, -2));

        Button mysteryGiftBtn = mainMenuPill("MYSTERY GIFT",
                PokeZTheme.battleGlossCmd(this, 0xfff59e0b, 0xffd97706, 0xffb45309, 0xfffde68a, 11),
                () -> launchMysteryGift(activeId));
        LinearLayout.LayoutParams mlp = new LinearLayout.LayoutParams(-1, -2);
        mlp.topMargin = dp(6);
        pillCol.addView(mysteryGiftBtn, mlp);

        Button optionsBtn = mainMenuPill("OPTIONS",
                PokeZTheme.battleGlossCmd(this, 0xff1b3a56, 0xff11283e, 0xff0b1c2d, 0xff34d399, 11),
                () -> openStandaloneOptions(activeId));
        LinearLayout.LayoutParams olp = new LinearLayout.LayoutParams(-1, -2);
        olp.topMargin = dp(6);
        pillCol.addView(optionsBtn, olp);

        Button settingsBtn = mainMenuPill("SETTINGS",
                PokeZTheme.battleGlossCmd(this, 0xff1b3a56, 0xff11283e, 0xff0b1c2d, 0xff38bdf8, 11),
                () -> options(activeId));
        LinearLayout.LayoutParams slp = new LinearLayout.LayoutParams(-1, -2);
        slp.topMargin = dp(6);
        pillCol.addView(settingsBtn, slp);

        TextView verCaption = styledText(this, "v" + Updater.installed(this) + " · Offline Complete Edition", 10.5f, 0xffcbd5e1, false);
        verCaption.setPadding(0, dp(6), 0, 0);
        pillCol.addView(verCaption);

        bottomDeck.addView(pillCol, new LinearLayout.LayoutParams(wide ? dp(224) : -1, -2));
        shell.addView(bottomDeck);
        rootHost.addView(shell, new FrameLayout.LayoutParams(-1, -1));

        PokeZTheme.applyTreeFont(this, shell);
        PokeZTheme.makeClickablesInteractive(shell);
        PokeZTheme.animateDialogEnter(bottomDeck);
        continuePlayBtn.requestFocus();
        loadMainMenuSaveAsync(activeId);
    }

    private Button mainMenuPill(String label, android.graphics.drawable.Drawable bg, Runnable onClick) {
        Button b = new Button(this);
        b.setText(label);
        b.setAllCaps(false);
        b.setTextSize(14.5f);
        b.setTypeface(Typeface.DEFAULT_BOLD);
        b.setTextColor(0xffffffff);
        b.setStateListAnimator(null);
        b.setMinimumHeight(dp(44));
        b.setBackground(bg);
        b.setOnClickListener(v -> onClick.run());
        PokeZTheme.applyTextShadow(this, b);
        return PokeZTheme.makeInteractive(b);
    }

    private FrameLayout iconTileButton(int iconId, int tint, String desc, Runnable onClick) {
        FrameLayout box = new FrameLayout(this);
        box.setBackground(PokeZTheme.glassPanel(this, 0xff122436, 0xff0b1826, 0xff3b687d, 1, 9));
        box.setContentDescription(desc);
        box.setOnClickListener(v -> onClick.run());
        ImageView iv = PokeZTheme.iconView(this, iconId, 20, tint);
        box.addView(iv, new FrameLayout.LayoutParams(dp(20), dp(20), Gravity.CENTER));
        box.setLayoutParams(new LinearLayout.LayoutParams(dp(38), dp(38)));
        return box;
    }

    private FrameLayout textTileButton(String glyph, int color, String desc, Runnable onClick) {
        FrameLayout box = new FrameLayout(this);
        box.setBackground(PokeZTheme.glassPanel(this, 0xff122436, 0xff0b1826, 0xff3b687d, 1, 9));
        box.setContentDescription(desc);
        box.setOnClickListener(v -> onClick.run());
        TextView tv = styledText(this, glyph, 16f, color, true);
        tv.setGravity(Gravity.CENTER);
        box.addView(tv, new FrameLayout.LayoutParams(-2, -2, Gravity.CENTER));
        box.setLayoutParams(new LinearLayout.LayoutParams(dp(38), dp(38)));
        return box;
    }

    private void openRomSwitcher(String activeId) {
        List<String[]> items = new ArrayList<>();
        List<Runnable> actions = new ArrayList<>();
        for (String id : ids) {
            String tag = id.equals(activeId) ? " (Active)" : "";
            items.add(new String[]{names.get(id) + tag, summaries.get(id) + " · " + playTime(id)});
            actions.add(() -> { setActiveRomId(id); render(); });
        }
        items.add(new String[]{"Build another ROM (.3ds / .cci)…", "Add Pokémon X, Y, or another compatible ROM on-device."});
        actions.add(this::startBuildRom);
        chooser("Active Game", items.toArray(new String[0][]), actions.toArray(new Runnable[0]));
    }

    private void launchMysteryGift(String id) {
        File main = SaveManager.findMainSaveFile(this, id);
        if (!main.isFile() || main.length() == 0) {
            android.widget.Toast.makeText(this, "Create a save file first before accessing Mystery Gift.", android.widget.Toast.LENGTH_SHORT).show();
            return;
        }
        play(id, GameLaunch.BOOT_MYSTERY_GIFT);
    }

    private void confirmNewGame(String id) {
        File main = SaveManager.findMainSaveFile(this, id);
        if (!main.isFile() || main.length() == 0) {
            SaveManager.markFreshNewGame(getApplicationContext(), id);
            play(id, GameLaunch.BOOT_NEW_GAME);
            return;
        }
        controllerDialog(new AlertDialog.Builder(this, p.dialogTheme())
                .setTitle("Start a New Game?")
                .setMessage("Your current Kalos save will be backed up locally before starting fresh so you never lose progress.")
                .setPositiveButton("Backup & Start Fresh", (d, w) -> {
                    new Thread(() -> {
                        String failure = null;
                        try (SaveArchive.Guard ignored = SaveArchive.lock(getFilesDir(), id)) {
                            SaveManager.prepareNewGameLocked(getApplicationContext(), id);
                        } catch (Exception e) {
                            failure = e.getMessage() != null ? e.getMessage() : e.getClass().getSimpleName();
                        }
                        final String err = failure;
                        runOnUiThread(() -> {
                            if (err != null) {
                                Toast.makeText(Launcher.this,
                                        "Cannot start New Game: " + err, Toast.LENGTH_LONG).show();
                            } else {
                                play(id, GameLaunch.BOOT_NEW_GAME);
                            }
                        });
                    }, "pokez-new-game").start();
                })
                .setNeutralButton("Launch Title Screen", (d, w) -> play(id, GameLaunch.BOOT_NORMAL))
                .setNegativeButton("Cancel", null).create(), true).show();
    }

    private void loadMainMenuSaveAsync(String id) {
        final LinearLayout target = saveSummaryHost;
        if (target == null) return;
        new Thread(() -> {
            JSONObject sum = null;
            JSONObject fashion = null;
            String zoneName = "Kalos Region";
            boolean hasMain = false;
            String importedNotice = null;
            try {
                if (!StorageDialog.gameRunning(this) && !PokeZConfig.load(this).externalSaveUri.isEmpty()) {
                    String pulled = SaveManager.syncFromExternal(getApplicationContext(), id);
                    if (pulled != null && pulled.startsWith("Imported")) {
                        importedNotice = pulled;
                    }
                }
                File main = SaveManager.findMainSaveFile(this, id);
                if (main.isFile() && main.length() > 0) {
                    hasMain = true;
                    String rawSum = PokeZCompanion.nativeInspectSaveJson(main.getAbsolutePath());
                    if (rawSum != null && !rawSum.isEmpty()) sum = new JSONObject(rawSum);
                    String rawFash = PokeZFashionDialog.nativeInspectSaveFashion(main.getAbsolutePath());
                    if (rawFash != null && !rawFash.isEmpty()) fashion = new JSONObject(rawFash);
                    if (sum != null) {
                        int zId = sum.optInt("current_zone", -1);
                        File cacheFile = new File(getFilesDir(), "companion/" + id + "/dex_cache.json");
                        if (zId >= 0 && cacheFile.isFile()) {
                            String dexStr = new String(java.nio.file.Files.readAllBytes(cacheFile.toPath()), StandardCharsets.UTF_8);
                            JSONArray zNames = new JSONObject(dexStr).optJSONArray("zone_names");
                            if (zNames != null && zId < zNames.length()) {
                                String z = zNames.optString(zId, "").trim();
                                if (!z.isEmpty()) zoneName = z;
                            }
                        }
                    }
                }
            } catch (Throwable ignored) {}

            final JSONObject fSum = sum;
            final JSONObject fFashion = fashion;
            final String fZone = zoneName;
            final boolean fHasMain = hasMain;
            final String fImportedNotice = importedNotice;
            runOnUiThread(() -> {
                if (saveSummaryHost != target || isFinishing()) return;
                if (fImportedNotice != null) {
                    Toast.makeText(Launcher.this, fImportedNotice, Toast.LENGTH_SHORT).show();
                }
                bindMainMenuSaveSummary(target, id, fHasMain, fSum, fFashion, fZone);
            });
        }, "pokez-menu-save").start();
    }

    private void bindMainMenuSaveSummary(
            LinearLayout host, String id, boolean hasMain, JSONObject sum, JSONObject fashion, String zoneName) {
        host.removeAllViews();
        if (!hasMain || sum == null) {
            host.addView(styledText(this, "No Kalos save file yet — begin a new journey!", 12.5f, 0xffe2e8f0, true));
            TextView sub = styledText(this, summaries.get(id) + " · " + playTime(id), 11.5f, 0xff94a3b8, false);
            sub.setPadding(0, dp(4), 0, 0);
            host.addView(sub);
            if (continuePlayBtn != null) continuePlayBtn.setText("START ADVENTURE");
            return;
        }
        if (continuePlayBtn != null) continuePlayBtn.setText("TAP TO CONTINUE");

        PokeZConfig cfg = PokeZConfig.load(this);
        String otName = sum.optString("ot_name", "").trim();
        if (otName.isEmpty()) otName = "Calem";
        int badges = sum.optInt("badges", 0);
        JSONArray caught = sum.optJSONArray("caught_ids");
        int dexCaught = caught != null ? caught.length() : 0;
        int hours = sum.optInt("played_hours", 0);
        int mins = sum.optInt("played_minutes", 0);

        LinearLayout topRow = new LinearLayout(this);
        topRow.setOrientation(LinearLayout.HORIZONTAL);
        topRow.setGravity(Gravity.CENTER_VERTICAL);

        int gender = fashion != null ? fashion.optInt("gender", sum.optInt("gender", 0)) : sum.optInt("gender", 0);
        int skin = fashion != null ? fashion.optInt("skin", 0) : 0;
        int hair = fashion != null ? fashion.optInt("hair_color", 1) : 1;
        int eye = fashion != null ? fashion.optInt("contact_color", 0) : 0;
        int hat = fashion != null ? fashion.optInt("hat_id", 1) : 1;
        int top = fashion != null ? fashion.optInt("top_id", 1) : 1;

        ImageView portrait = new ImageView(this);
        final float portraitRadius = dp(10);
        portrait.setOutlineProvider(new ViewOutlineProvider() {
            @Override
            public void getOutline(View view, Outline outline) {
                outline.setRoundRect(0, 0, view.getWidth(), view.getHeight(), portraitRadius);
            }
        });
        portrait.setClipToOutline(true);
        boolean useCustom = cfg.customTrainerPortrait && PokeZTheme.hasCustomTrainerPortrait(this);
        Bitmap cached3d = !useCustom ? PokeZSprites.cachedDiskTrainerPortraitBitmap(this) : null;
        if (cached3d != null) {
            portrait.setBackground(PokeZTheme.continueCardPortraitFrameDrawable(this));
            portrait.setPadding(dp(3), dp(4), dp(3), dp(2));
            PokeZTheme.bindBottomFitPortraitBitmap(portrait, cached3d);
        } else {
            portrait.setScaleType(ImageView.ScaleType.CENTER_CROP);
            portrait.setImageDrawable(PokeZTheme.trainerPortraitDrawable(
                    this, cfg.customTrainerPortrait, gender, skin, hair, eye, hat, top));
            portrait.setBackground(PokeZTheme.continueCardPortraitFrameDrawable(this));
            portrait.setPadding(dp(2), dp(2), dp(2), dp(2));
        }
        LinearLayout.LayoutParams pLp = new LinearLayout.LayoutParams(dp(58), dp(68));
        pLp.setMarginEnd(dp(12));
        topRow.addView(portrait, pLp);

        LinearLayout metaCol = new LinearLayout(this);
        metaCol.setOrientation(LinearLayout.VERTICAL);

        TextView playerTv = styledText(this, "Player: " + otName, 13f, 0xffffffff, true);
        metaCol.addView(playerTv);

        LinearLayout badgeRow = new LinearLayout(this);
        badgeRow.setOrientation(LinearLayout.HORIZONTAL);
        badgeRow.setGravity(Gravity.CENTER_VERTICAL);
        badgeRow.setPadding(0, dp(3), 0, dp(3));
        badgeRow.addView(styledText(this, "Badges: " + badges + " ", 11.5f, 0xffcbd5e1, false));
        for (int i = 0; i < 8; i++) {
            ImageView bIv = new ImageView(this);
            bIv.setImageDrawable(PokeZTheme.gymBadgeDrawable(this, i, i < badges));
            LinearLayout.LayoutParams blp = new LinearLayout.LayoutParams(dp(13), dp(13));
            blp.setMarginStart(dp(2));
            badgeRow.addView(bIv, blp);
        }
        metaCol.addView(badgeRow);

        TextView dexTimeTv = styledText(this,
                String.format(Locale.ROOT, "Pokédex: %d   ·   Time: %d:%02d", dexCaught, hours, mins),
                11.5f, 0xffcbd5e1, false);
        dexTimeTv.setFontFeatureSettings("tnum");
        metaCol.addView(dexTimeTv);

        TextView locTv = styledText(this, "Location: " + zoneName, 11.5f, 0xff93c5fd, true);
        locTv.setSingleLine(true);
        locTv.setEllipsize(TextUtils.TruncateAt.END);
        metaCol.addView(locTv);

        topRow.addView(metaCol, new LinearLayout.LayoutParams(0, -2, 1f));
        host.addView(topRow);

        JSONArray party = sum.optJSONArray("party");
        if (party != null && party.length() > 0) {
            LinearLayout partyRow = new LinearLayout(this);
            partyRow.setOrientation(LinearLayout.HORIZONTAL);
            partyRow.setGravity(Gravity.CENTER_VERTICAL);
            partyRow.setPadding(0, dp(8), 0, 0);
            int count = Math.min(6, party.length());
            for (int i = 0; i < count; i++) {
                JSONObject mon = party.optJSONObject(i);
                if (mon == null) continue;
                int sp = mon.optInt("species", 0);
                int lv = mon.optInt("level", 1);
                LinearLayout slot = new LinearLayout(this);
                slot.setOrientation(LinearLayout.VERTICAL);
                slot.setGravity(Gravity.CENTER);
                slot.setBackground(PokeZTheme.settingsSegmentTrackBg(this));
                slot.setPadding(dp(4), dp(4), dp(4), dp(3));

                ImageView icon = new ImageView(this);
                icon.setScaleType(ImageView.ScaleType.FIT_CENTER);
                Bitmap bmp = null;
                try { bmp = PokeZSprites.pokemonBitmap(sp); } catch (Throwable ignored) {}
                if (bmp != null) icon.setImageBitmap(bmp);
                else icon.setImageDrawable(new ColorDrawable(0));
                if (bmp == null) {
                    slot.addView(PokeZTheme.iconView(this, PokeZTheme.ICON_POKEBALL, 18, 0xff38bdf8));
                } else {
                    slot.addView(icon, new LinearLayout.LayoutParams(dp(24), dp(24)));
                }
                TextView lvTv = styledText(this, "Lv." + lv, 9f, 0xffe2e8f0, true);
                lvTv.setFontFeatureSettings("tnum");
                slot.addView(lvTv);
                LinearLayout.LayoutParams slp = new LinearLayout.LayoutParams(0, -2, 1f);
                if (i > 0) slp.setMarginStart(dp(4));
                partyRow.addView(slot, slp);
            }
            host.addView(partyRow);
        }
    }

    private static ImageView icon(Context c, Palette s, String id, int size) {
        ImageView icon = new ImageView(c); icon.setImportantForAccessibility(View.IMPORTANT_FOR_ACCESSIBILITY_NO);
        if (icons.get(id) != null) icon.setImageBitmap(icons.get(id)); else icon.setBackground(s.shape(s.soft, s.border, 1, 12));
        int radius = size / 7; icon.setClipToOutline(true);
        icon.setOutlineProvider(new ViewOutlineProvider() { public void getOutline(View v, android.graphics.Outline o) { o.setRoundRect(0, 0, v.getWidth(), v.getHeight(), radius); } });
        return icon;
    }

    private String playTime(String id) {
        long minutes = playMs.get(id) / 60000;
        return minutes == 0 ? (lastPlayed.get(id) == 0 ? "Not played yet" : "Under 1 min played") : (minutes >= 60 ? minutes / 60 + " h " : "") + minutes % 60 + " min played";
    }
    private String lastTime(String id) {
        long last = lastPlayed.get(id), now = System.currentTimeMillis();
        return last == 0 ? "" : now - last < 60000 ? "Played just now" : "Played " + DateUtils.getRelativeTimeSpanString(last, now, DateUtils.MINUTE_IN_MILLIS);
    }

    /** Finds the bottom (presentation) display the way Game does. */
    private void showSecond() {
        DisplayManager displays = getSystemService(DisplayManager.class); if (displays == null) return;
        int own = getDisplay() == null ? Display.DEFAULT_DISPLAY : getDisplay().getDisplayId(); Display target = null;
        for (Display candidate : displays.getDisplays(DisplayManager.DISPLAY_CATEGORY_PRESENTATION)) if (candidate.getDisplayId() != own && candidate.isValid()) { target = candidate; break; }
        if (target == null) for (Display candidate : displays.getDisplays()) if (candidate.getDisplayId() != own && candidate.isValid()) { target = candidate; break; }
        if (second != null && target != null && second.getDisplay().getDisplayId() == target.getDisplayId()) { secondScreen(); return; }
        if (second != null) { second.dismiss(); second = null; }
        if (target == null) return;
        second = new Presentation(this, target, android.R.style.Theme_Material_NoActionBar);
        second.getWindow().addFlags(WindowManager.LayoutParams.FLAG_NOT_FOCUSABLE); secondScreen();
        try { second.show(); } catch (WindowManager.InvalidDisplayException e) { second = null; }
    }

    private void secondScreen() {
        if (second == null) return;
        Context c = second.getContext(); Palette s = new Palette(c); String id = focused;
        LinearLayout page = new LinearLayout(c); page.setOrientation(LinearLayout.VERTICAL); page.setBackgroundColor(0xff060d18); page.setPadding(s.dp(32), s.dp(28), s.dp(32), s.dp(24));
        if (id == null || !names.containsKey(id)) {
            page.setGravity(Gravity.CENTER); page.addView(text(c, "Choose Import Pokémon X or Y ROM to begin.", 20, 0xffcbd5e1));
            second.setContentView(page); return;
        }
        LinearLayout top = new LinearLayout(c); top.setGravity(Gravity.CENTER_VERTICAL);
        LinearLayout.LayoutParams iconSize = new LinearLayout.LayoutParams(s.dp(112), s.dp(112)); iconSize.setMargins(0, 0, s.dp(20), 0); top.addView(icon(c, s, id, s.dp(112)), iconSize);
        LinearLayout info = new LinearLayout(c); info.setOrientation(LinearLayout.VERTICAL);
        TextView name = text(c, names.get(id), 26, 0xffffffff); name.setMaxLines(3); name.setEllipsize(TextUtils.TruncateAt.END); info.addView(name);
        info.addView(text(c, playTime(id), 18, 0xff94a3b8)); if (lastPlayed.get(id) != 0) info.addView(text(c, lastTime(id), 18, 0xff94a3b8));
        top.addView(info, new LinearLayout.LayoutParams(0, -2, 1)); page.addView(top);
        TextView summary = text(c, (interpreted.contains(id) ? "No native code: runs more slowly in the interpreter.\n" : "") + summaries.get(id), 16, 0xffcbd5e1); summary.setPadding(0, s.dp(16), 0, 0); page.addView(summary);
        page.addView(new View(c), new LinearLayout.LayoutParams(-1, 0, 1));
        LinearLayout buttons = new LinearLayout(c); String[] labels = {"Continue", "Options", "Settings"};
        Runnable[] actions = {() -> play(id, SaveManager.findMainSaveFile(this, id).isFile() ? GameLaunch.BOOT_CONTINUE : GameLaunch.BOOT_NEW_GAME), () -> openStandaloneOptions(id), () -> options(id)};
        for (int i = 0; i < labels.length; i++) {
            Button b = new Button(c); b.setText(labels[i]); b.setAllCaps(false); b.setTextSize(20); b.setTextColor(0xffffffff);
            b.setBackground(s.button(i == 0 ? Palette.PRIMARY : Palette.SECONDARY)); b.setMinHeight(s.dp(96)); Runnable action = actions[i]; b.setOnClickListener(v -> action.run()); b.setFocusable(false);
            buttons.addView(b, new LinearLayout.LayoutParams(0, -2, 1));
        }
        page.addView(buttons);
        second.setContentView(page);
    }

    @Override protected void onStart() {
        super.onStart(); getSystemService(DisplayManager.class).registerDisplayListener(displayWatch, null); showSecond();
    }
    @Override protected void onStop() {
        getSystemService(DisplayManager.class).unregisterDisplayListener(displayWatch);
        if (second != null) { second.dismiss(); second = null; } super.onStop();
    }

    private void options(String id) {
        try {
            SettingsDialog.show(this, id, GameImport.active(this, id), name(id), false,
                    this::showLibrary, null, () -> replaceCode(id), () -> replaceTextures(id), () -> replaceMods(id));
        } catch (Exception e) {
            controllerDialog(new AlertDialog.Builder(this, p.dialogTheme()).setTitle("Settings unavailable")
                    .setMessage(e.getMessage()).setPositiveButton("OK", null).create()).show();
        }
    }

    private void frontends() {
        controllerDialog(new AlertDialog.Builder(this, p.dialogTheme()).setTitle("Frontend library")
            .setMessage("Export a small launch file for each imported game to a folder that Cocoon, iiSU or another frontend can scan. Games, textures and saves stay in Zakuroishi.")
            .setPositiveButton("Export library…",(d,w)->{
                if(task.busy) return;
                Intent pick=new Intent(Intent.ACTION_OPEN_DOCUMENT_TREE);
                pick.addFlags(Intent.FLAG_GRANT_READ_URI_PERMISSION|Intent.FLAG_GRANT_WRITE_URI_PERMISSION|Intent.FLAG_GRANT_PREFIX_URI_PERMISSION);
                startActivityForResult(pick,EXPORT_FRONTEND);
            }).setNeutralButton("Prepare iiSU config…",(d,w)->{
                if(task.busy) return;
                controllerDialog(new AlertDialog.Builder(this, p.dialogTheme()).setTitle("Choose iiSU's emuladores.json")
                    .setMessage("Choose your current iiSU emulator catalog. Zakuroishi will save an edited copy.")
                    .setPositiveButton("Choose catalog…",(confirm,which)->{
                        Intent pick=new Intent(Intent.ACTION_OPEN_DOCUMENT).setType("*/*").addCategory(Intent.CATEGORY_OPENABLE);
                        pick.addFlags(Intent.FLAG_GRANT_READ_URI_PERMISSION|Intent.FLAG_GRANT_PERSISTABLE_URI_PERMISSION);
                        startActivityForResult(pick,READ_IISU);
                    }).setNegativeButton("Cancel",null).create()).show();
            }).setNegativeButton("Cancel",null).create()).show();
    }

    private void play(String id) {
        play(id, GameLaunch.BOOT_NORMAL);
    }

    private void play(String id, boolean autoContinue) {
        play(id, autoContinue ? GameLaunch.BOOT_CONTINUE : GameLaunch.BOOT_NORMAL);
    }

    private void play(String id, int bootMode) {
        if (busyNotice()) return;
        setActiveRomId(id);
        try {
            startActivity(GameLaunch.intent(this, id, bootMode));
        } catch (Exception e) { controllerDialog(new AlertDialog.Builder(this, p.dialogTheme()).setTitle("Couldn't open this game").setMessage("Open Settings to replace native game code without copying the ROM.\n\n" + e.getMessage()).setPositiveButton("OK", null).create()).show(); }
    }

    private void update() {
        if (task == null || status == null || progress == null) return;
        boolean arm64 = Arrays.asList(Build.SUPPORTED_64_BIT_ABIS).contains("arm64-v8a");
        if (primaryCtaBtn != null) primaryCtaBtn.setEnabled(!task.busy && arm64);
        progress.setVisibility(task.busy ? View.VISIBLE : View.GONE);
        status.setAccessibilityLiveRegion(task.busy ? View.ACCESSIBILITY_LIVE_REGION_NONE : View.ACCESSIBILITY_LIVE_REGION_POLITE);
        progress.setContentDescription(task.message);
        status.setText(!arm64 ? "Playing games requires an ARM64 Android device." : task.busy && task.message.length() > 0 ? task.message + " Keep the app open until it finishes." : task.message);
        status.setVisibility(status.getText().length() == 0 ? View.GONE : View.VISIBLE);
        if (task.error != null && !isFinishing()) {
            String error = task.error; task.error = null;
            String title = task.errorTitle == null ? "Couldn't complete the operation" : task.errorTitle; task.errorTitle = null;
            controllerDialog(new AlertDialog.Builder(this, p.dialogTheme()).setTitle(title).setMessage(error).setPositiveButton("OK", null).create()).show();
        }
        if (task.update != null && !task.busy && !isFinishing()) { Updater.Release ready = task.update; task.update = null; offer(ready); }
    }

    private static String installDriver(Context context, String id, Uri uri) throws Exception {
        String report = null;
        File home = new File(context.getFilesDir(),"drivers");
        if (!home.isDirectory() && !home.mkdirs()) throw new java.io.IOException("Cannot create driver storage");
        String key = UUID.randomUUID().toString();
        File stage = new File(home,key+".stage"), target = new File(home,key);
        if (!stage.mkdir()) throw new java.io.IOException("Cannot stage driver");
        boolean installed = false;
        try {
            try (java.io.InputStream input = context.getContentResolver().openInputStream(uri)) {
                if (input == null) throw new java.io.IOException("Cannot read driver ZIP");
                extractDriver(input,stage);
            }
            String library = GameSettings.driverLibrary(stage);
            try (java.io.InputStream input = new java.io.FileInputStream(new File(stage,library))) {
                byte[] header = GameImport.readUpTo(input, 64);
                if (!arm64Driver(header)) throw new java.io.IOException("Driver library must be an Android ARM64 shared library");
            }
            report = GameImport.identity("the driver library (" + library + ")", GameImport.sha256(new File(stage,library)));
            if (!stage.renameTo(target)) throw new java.io.IOException("Cannot install driver");
            installed = true;
            if (!GameSettings.preferences(context).edit().putString(id+".driver",key).putBoolean(id+".advanced.custom_driver",true).commit())
                throw new java.io.IOException("Driver imported but selection could not be saved. Choose it in Performance settings.");
        } finally {
            if (!installed) try (java.util.stream.Stream<java.nio.file.Path> paths = java.nio.file.Files.walk(stage.toPath())) {
                for (java.nio.file.Path path : (Iterable<java.nio.file.Path>)paths.sorted(Comparator.reverseOrder())::iterator) java.nio.file.Files.deleteIfExists(path);
            }
        }
        return report;
    }

    static boolean arm64Driver(byte[] h) {
        return h.length >= 64 && h[0]==127 && h[1]=='E' && h[2]=='L' && h[3]=='F'
                && h[4]==2 && h[5]==1 && h[16]==3 && h[17]==0 && (h[18]&255)==183 && h[19]==0;
    }

    static void extractDriver(java.io.InputStream input, File stage) throws java.io.IOException {
        String root = stage.getCanonicalPath()+File.separator;
        long total=0; int count=0; byte[] buffer=new byte[32768];
        try (java.util.zip.ZipInputStream zip = new java.util.zip.ZipInputStream(input)) {
            java.util.zip.ZipEntry entry;
            while ((entry=zip.getNextEntry())!=null) {
                String name=entry.getName();
                if (++count>512 || name.isEmpty() || name.startsWith("/") || name.contains("\\") || name.contains(":")) throw new java.io.IOException("Unsafe driver ZIP entry");
                File output=new File(stage,name);
                if (!output.getCanonicalPath().startsWith(root)) throw new java.io.IOException("Driver ZIP escapes its folder");
                if (entry.isDirectory()) { if(!output.isDirectory() && !output.mkdirs()) throw new java.io.IOException("Cannot create driver directory"); continue; }
                if (output.exists()) throw new java.io.IOException("Duplicate driver ZIP entry");
                if (!output.getParentFile().isDirectory() && !output.getParentFile().mkdirs()) throw new java.io.IOException("Cannot create driver directory");
                long size=0;
                try (java.io.FileOutputStream stream=new java.io.FileOutputStream(output)) {
                    if (!output.setReadOnly()) throw new java.io.IOException("Cannot protect imported driver file");
                    int n;
                    while ((n=zip.read(buffer))!=-1) {
                        total+=n; size+=n;
                        if (total>256L*1024*1024 || size>128L*1024*1024) throw new java.io.IOException("Driver ZIP exceeds size limits");
                        stream.write(buffer,0,n);
                    }
                    stream.getFD().sync();
                }
            }
        }
        if(count==0) throw new java.io.IOException("Driver ZIP is empty");
    }

    /** Rotation retains the worker, never the Activity or its views. */
    public static final class ImportTask extends Fragment {
        boolean busy; String message = "", error, errorTitle;
        private final Handler main = new Handler(Looper.getMainLooper());
        @Override public void onCreate(Bundle state) { super.onCreate(state); setRetainInstance(true); }
        void start(Context context, Uri uri) { start(context, uri, false); }
        void start(Context context, Uri uri, boolean includeTextures) { run(context, null, uri, 0, includeTextures); }
        void importDriver(Context context, String id, Uri uri) { run(context, id, uri, 3, false); }
        void replaceCode(Context context, String id, Uri uri) { run(context, id, uri, 1, false); }
        void replaceTextures(Context context, String id, Uri uri) { run(context, id, uri, 2, true); }
        void replaceMods(Context context, String id, Uri uri) { run(context, id, uri, 6, false); }
        void importLossless(Context context, Uri uri) { run(context, null, uri, 7, false); }
        void importCheats(Context context, String id, Uri uri) { run(context, id, uri, 8, false); }
        void importAddon(Context context, String id, Uri uri) { run(context, id, uri, 9, false); }
        void importCamera(Context context, String id, Uri uri) { run(context, id, uri, 10, false); }
        void transferSave(Context context, String id, Uri uri, boolean restore) { run(context, id, uri, restore ? 5 : 4, false); }
        Updater.Release update;
        private boolean checking, loud;

        void checkUpdate(Context context, boolean manual) {
            if (busy) return;
            if (manual) { busy = true; loud = true; error = null; errorTitle = "Checking for updates failed"; message = "Checking for updates…"; refresh(false); }
            if (checking) return; checking = true;
            Updater.preferences(context).edit().putLong("checked", System.currentTimeMillis()).apply();
            new Thread(() -> {
                Updater.Release found = null; String failure = null;
                try { found = Updater.check(context); }
                catch (java.net.UnknownHostException | java.net.SocketTimeoutException | java.net.ConnectException e) { failure = "Couldn't reach GitHub. Check the connection and try again."; }
                catch (Exception e) { failure = e.getMessage() == null ? e.getClass().getSimpleName() : e.getMessage(); }
                final Updater.Release result = found; final String problem = failure;
                main.post(() -> { checking = false; update = result;
                    if (loud) { loud = false; busy = false; message = "";
                        if (problem != null) error = problem;
                        else if (result == null) { errorTitle = "Up to date"; error = "Version " + Updater.installed(context) + " is the newest."; } }
                    refresh(false); });
            }, "update-check").start();
        }
        void install(Context context, File apk) {
            simple("Installing the update failed", "Preparing the update…", false, () -> { Updater.install(context, apk); return "Update handed to Android. Follow its prompt if one appears."; });
        }
        interface Job { String run() throws Exception; }
        private void simple(String failTitle, String working, boolean libraryChanged, Job job) {
            if (busy) return; busy = true; error = null; errorTitle = failTitle; message = working; refresh(false);
            new Thread(() -> {
                String failure = null, done = "";
                try { done = job.run(); }
                catch (Exception e) { failure = e.getMessage() == null ? e.getClass().getSimpleName() : e.getMessage(); }
                final String result = failure, status = done;
                main.post(() -> { busy = false; error = result; message = result == null ? status : failTitle + ". See the error for details."; refresh(libraryChanged); });
            }, "tools").start();
        }
        private static void write(Context context, Uri uri, String text) throws java.io.IOException {
            try (java.io.OutputStream output = context.getContentResolver().openOutputStream(uri, "wt")) {
                if (output == null) throw new java.io.IOException("Cannot write the selected file.");
                output.write(text.getBytes(StandardCharsets.UTF_8));
            }
        }
        void exportDiagnostics(Context context, Uri uri) {
            simple("Exporting diagnostics failed", "Collecting diagnostics…", false, () -> { write(context, uri, Diagnostics.build(context)); return "Diagnostics saved. Attach the file to your bug report."; });
        }
        void exportSettings(Context context, Uri uri) {
            simple("Exporting settings failed", "Exporting settings…", false, () -> { write(context, uri, SettingsTransfer.export(context)); return "Settings exported."; });
        }
        void importSettings(Context context, Uri uri) {
            simple("Importing settings failed", "Checking settings file…", true, () -> {
                String text;
                try (java.io.InputStream input = context.getContentResolver().openInputStream(uri)) {
                    if (input == null) throw new java.io.IOException("Cannot read the selected file.");
                    byte[] bytes = GameImport.readUpTo(input, SettingsTransfer.MAX_BYTES + 1);
                    if (bytes.length > SettingsTransfer.MAX_BYTES) throw new java.io.IOException("This is not a Zakuroishi settings file: it is too large.");
                    text = new String(bytes, StandardCharsets.UTF_8);
                }
                int games = SettingsTransfer.importJson(context, text);
                return "Settings imported for " + games + (games == 1 ? " game" : " games") + ". They apply the next time each game starts.";
            });
        }
        void prepareIisu(Context context, Uri source, Uri destination) {
            if(busy) return; busy=true; error=null; errorTitle="Preparing iiSU catalog failed"; message="Preparing iiSU catalog copy…"; refresh(false);
            new Thread(()->{
                String failure=null;
                try {
                    if(source.equals(destination)) throw new java.io.IOException("Choose a new output file; the original catalog must stay unchanged");
                    byte[] patched;
                    try(java.io.InputStream input=context.getContentResolver().openInputStream(source)) {
                        if(input==null) throw new java.io.IOException("Cannot read iiSU catalog");
                        patched=FrontendExport.patchIisu(GameImport.readUpTo(input,1024*1024+1));
                    }
                    try(java.io.OutputStream output=context.getContentResolver().openOutputStream(destination,"wt")) {
                        if(output==null) throw new java.io.IOException("Cannot write iiSU catalog copy"); output.write(patched);
                    }
                } catch(Exception e) { failure=e.getMessage()==null?"Cannot prepare iiSU catalog":e.getMessage(); }
                finally { try { context.getContentResolver().releasePersistableUriPermission(source,Intent.FLAG_GRANT_READ_URI_PERMISSION); } catch(Exception ignored) { } }
                final String result=failure;
                main.post(()->{ busy=false; error=result; message=result==null?"iiSU catalog copy saved. Import it in iiSU Settings > Updates > Import emuladores.json, then select Zakuroishi for your 3DS games.":"iiSU preparation failed. Do not import the output file."; refresh(false); });
            },"iisu-config").start();
        }
        void exportFrontend(Context context, Uri tree) {
            if(busy) return; busy=true; error=null; errorTitle="Exporting frontend library failed"; message="Exporting frontend library…"; refresh(false);
            new Thread(()->{
                String failure=null; int count=0;
                try { count=FrontendExport.export(context,tree); }
                catch(Exception e) { failure=e.getMessage()==null?"Frontend export failed":e.getMessage(); }
                final String result=failure; final int exported=count;
                main.post(()->{ busy=false; error=result; message=result==null?"Exported "+exported+" game references. Scan Zakuro frontend/Games; setup instructions are in README.txt.":"Frontend export failed; existing game files are unchanged."; refresh(false); });
            },"frontend-export").start();
        }
        private static String codeReport(Context context, String id) {
            try { File code = new File(GameImport.active(context, id), "code/title.so");
                return code.isFile() ? GameImport.codeReport(code) : "Imported without native code; it runs in the interpreter."; } catch (Exception e) { return null; }
        }
        private void run(Context context, String id, Uri uri, int operation, boolean includeTextures) {
            if (busy) return; busy = true; error = null;
            String action = operation == 0 ? "Adding game" : operation == 1 ? "Replacing code" : operation == 2 ? "Importing texture pack" : operation == 3 ? "Importing Vulkan driver" : operation == 4 ? "Exporting saves" : operation == 6 ? "Importing mod" : operation == 7 ? "Importing Lossless.dll" : operation == 8 ? "Importing cheats" : operation == 9 ? "Importing update or DLC" : operation == 10 ? "Saving camera picture" : "Restoring saves";
            errorTitle = action + " failed";
            message = operation == 0 ? "Checking game folder… No files copied yet." : "Checking selected files…"; refresh(true);
            new Thread(() -> {
                String failure = null, detail = null;
                try {
                    GameImport.Progress callback = (bytes, files, name) -> main.post(() -> {
                        message = String.format(Locale.getDefault(), action + " · %.1f MB copied · %d files", bytes / 1048576.0, files); refresh(false);
                    });
                    if (operation == 0) detail = codeReport(context, GameImport.install(context, uri, includeTextures, callback));
                    else if (operation == 1) detail = codeReport(context, GameImport.replaceCode(context, id, uri, callback));
                    else if (operation == 2) GameImport.replaceTextures(context, id, uri, callback);
                    else if (operation == 3) detail = installDriver(context, id, uri);
                    else if (operation == 6) GameImport.replaceRomfs(context, id, uri, callback);
                    else if (operation == 7) LosslessImport.install(context, uri);
                    else if (operation == 8) GameImport.importCheats(context, id, uri);
                    else if (operation == 9) GameImport.importAddon(context, id, uri, callback);
                    else if (operation == 10) GameImport.importCamera(context, id, uri);
                    else {
                        main.post(() -> { message = action + "…"; refresh(false); });
                        try (SaveArchive.Guard ignored = SaveArchive.lock(context.getFilesDir(), id)) {
                            SaveArchive.recover(context.getFilesDir(), id);
                            if (operation == 4) {
                                try (java.io.OutputStream output = context.getContentResolver().openOutputStream(uri, "w")) {
                                    if (output == null) throw new java.io.IOException("Cannot write the selected file.");
                                    SaveArchive.exportZip(context.getFilesDir(), id, output);
                                } catch (Exception e) {
                                    try { android.provider.DocumentsContract.deleteDocument(context.getContentResolver(), uri); } catch (Exception ignoredDelete) { }
                                    throw new java.io.IOException("Export failed. A partial ZIP may remain at the destination; do not use it. " + e.getMessage(), e);
                                }
                            } else try (java.io.InputStream input = context.getContentResolver().openInputStream(uri)) {
                                if (input == null) throw new java.io.IOException("Cannot read the selected backup.");
                                SaveArchive.restoreZip(context.getFilesDir(), id, input);
                            }
                        }
                    }
                } catch (Exception e) { failure = e.getMessage() == null ? e.getClass().getSimpleName() : e.getMessage(); }
                final String outcome = failure, report = detail;
                main.post(() -> { busy = false; error = outcome;
                    if (outcome == null && report != null) { errorTitle = operation == 0 ? "Game added" : operation == 1 ? "Native game code replaced" : "Vulkan driver imported"; error = report; }
                    if (outcome == null && operation == 7) { errorTitle = "Lossless.dll imported"; error = LosslessImport.DONE; }
                    message = outcome == null ? (operation == 0 ? "Game added. You're ready to play." : operation == 1 ? "Native game code replaced. Restart the game to use the new code." : operation == 2 ? "Texture pack imported. Enable it in Display settings and restart the game." : operation == 3 ? "Vulkan driver imported and selected. Restart the game to use it." : operation == 4 ? "Save ZIP exported to your chosen location." : operation == 6 ? "Romfs mod imported. It applies the next time the game starts." : operation == 7 ? LosslessImport.DONE : operation == 8 ? "Cheats imported. Open Game files again to switch them on. They apply the next time the game starts." : operation == 9 ? "Update or DLC imported. It is checked and used the next time the game starts." : operation == 10 ? "Camera picture saved. The game's cameras see it from the next start." : "Saves restored. Start the game normally; do not load an old quick save state.")
                            : action + " failed. See the error for recovery details."; refresh(true); SettingsDialog.refreshFiles(); });
            }, "game-import").start();
        }
        private void refresh(boolean libraryChanged) {
            Activity activity = getActivity(); if (activity instanceof Launcher && !activity.isFinishing()) {
                Launcher launcher = (Launcher) activity; launcher.update(); if (libraryChanged) launcher.showLibrary();
            }
        }
    }
}
