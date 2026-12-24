package io.github.zakuro.android;

import android.app.NativeActivity;
import android.app.AlertDialog;
import android.os.Bundle;
import android.view.WindowInsets;
import android.view.WindowInsetsController;
import android.view.WindowManager;
import android.view.KeyEvent;
import android.content.DialogInterface;

/** Lifecycle and controller events remain owned by NativeActivity and the runtime. */
public final class Game extends NativeActivity {
    // Register bridge exports with ART as well as NativeActivity's native loader.
    static { System.loadLibrary("zakuro_android"); }
    // Shared with bridge.rs.
    private static final int PAUSE=0, SAVE=1, LOAD=2, RESTART=3, RECALIBRATE=4, SWAP=5, RESUME=6, EXIT=7, LEAVEROOM=8, JOINROOM=9, RELOADCHEATS=10, CYCLELAYOUT=11, SCREENSHOT=12, MENU_PAUSE=13, MENU_RESUME=14;
    private boolean softPauseMenuOpen = false;
    private boolean hudSoftPauseOpen = false;

    void setHudSoftPause(boolean active) {
        if (hudSoftPauseOpen == active) return;
        hudSoftPauseOpen = active;
        if (menuOpen) return;
        nativeCommand(active ? MENU_PAUSE : MENU_RESUME);
    }
    public static native float nativeAudioGain();
    private native void nativeCommand(int command);
    private native void nativeButton(int keyCode, boolean pressed);
    private native void nativeStick(int stick, float x, float y);
    private native void nativeTouch(int mask, float x, float y);
    private native void nativeSecondSurface(android.view.Surface surface);
    private native void nativeSecondTouch(boolean pressed, float x, float y, int width, int height);
    private native void nativeKeyboard(String text, int button);
    private native String nativeRoomStatus();
    private native void nativeReloadPokeZConfig();
    private native void nativeSafeInsets(int left, int top, int right, int bottom);
    private android.hardware.display.DisplayManager displays;
    private android.app.Presentation secondDisplay;
    private int failedSecondDisplay = -1;
    public void closeSecondDisplay() { runOnUiThread(() -> {
        if (secondDisplay != null) { failedSecondDisplay=secondDisplay.getDisplay().getDisplayId(); secondDisplay.dismiss(); secondDisplay=null; }
    }); }
    private final android.hardware.display.DisplayManager.DisplayListener displayListener = new android.hardware.display.DisplayManager.DisplayListener() {
        public void onDisplayAdded(int id) { failedSecondDisplay=-1; updateSecondDisplay(); }
        public void onDisplayRemoved(int id) { failedSecondDisplay=-1; updateSecondDisplay(); }
        public void onDisplayChanged(int id) { failedSecondDisplay=-1; updateSecondDisplay(); }
    };
    private void updateSecondDisplay() {
        if (displays == null || settings == null || isFinishing()) return;
        // Settings are read at launch and every change from the pause menu restarts the game, so this only matters
        // if a setting ever turns live; the presentation must still go with the switch.
        if (!settings.flag("dual_display")) { if (secondDisplay != null) { secondDisplay.dismiss(); secondDisplay = null; } return; }
        android.view.Display[] available = displays.getDisplays(android.hardware.display.DisplayManager.DISPLAY_CATEGORY_PRESENTATION);
        int own=getDisplay()==null ? android.view.Display.DEFAULT_DISPLAY : getDisplay().getDisplayId();
        android.view.Display target=null;
        for(android.view.Display candidate:available) if(candidate.getDisplayId()!=own && candidate.isValid()) { target=candidate; break; }
        if(target==null) for(android.view.Display candidate:displays.getDisplays())
            if(candidate.getDisplayId()!=own && candidate.isValid()) { target=candidate; break; }
        if (secondDisplay != null && target != null && secondDisplay.getDisplay().getDisplayId() == target.getDisplayId() && target.isValid()) return;
        if (secondDisplay != null) { secondDisplay.dismiss(); secondDisplay = null; }
        if (target == null || !target.isValid() || target.getDisplayId()==failedSecondDisplay) return;
        android.app.Presentation presentation = new android.app.Presentation(this,target);
        android.view.SurfaceView surface = new android.view.SurfaceView(presentation.getContext());
        surface.getHolder().addCallback(new android.view.SurfaceHolder.Callback() {
            public void surfaceCreated(android.view.SurfaceHolder holder) { nativeSecondSurface(holder.getSurface()); }
            public void surfaceChanged(android.view.SurfaceHolder holder,int format,int width,int height) { nativeSecondSurface(holder.getSurface()); }
            public void surfaceDestroyed(android.view.SurfaceHolder holder) { nativeSecondSurface(null); }
        });
        surface.setOnTouchListener((v,event) -> {
            if (!hasWindowFocus()) return true;
            int action=event.getActionMasked();
            boolean pressed=action != android.view.MotionEvent.ACTION_UP && action != android.view.MotionEvent.ACTION_CANCEL;
            nativeSecondTouch(pressed,event.getX(),event.getY(),v.getWidth(),v.getHeight());
            return true;
        });
        presentation.setContentView(surface);
        presentation.getWindow().addFlags(WindowManager.LayoutParams.FLAG_NOT_FOCUSABLE | WindowManager.LayoutParams.FLAG_KEEP_SCREEN_ON);
        try { presentation.show(); secondDisplay=presentation; }
        catch (WindowManager.InvalidDisplayException e) { presentation.dismiss(); showNativeMessage("Second display disconnected. Using the main display."); }
    }
    private android.content.Intent pendingRestart;
    private int touchMask;
    private android.hardware.input.InputManager inputManager;
    private String batteryText = "";
    private float batteryVolts;
    private boolean currentInMicroamps, hudWarned;
    /** the power the battery gives or takes now, or "" where the device doesn't say. */
    private String batteryPower() {
        android.os.BatteryManager manager=(android.os.BatteryManager)getSystemService(BATTERY_SERVICE);
        int micro=manager==null ? Integer.MIN_VALUE : manager.getIntProperty(android.os.BatteryManager.BATTERY_PROPERTY_CURRENT_NOW);
        if(micro==Integer.MIN_VALUE || micro==0 || batteryVolts<=0) return "";
        // ponytail: the unit is learned from the first reading of 20000 or more (that is µA; no phone draws 20 A),
        // and below that a reading could be µA or mA, so it shows no watts. A device that reports mA and never
        // reaches 20000 never shows watts; ask the device for its unit if one turns up that matters.
        if(Math.abs(micro)>=20000) currentInMicroamps=true;
        if(!currentInMicroamps) return "";
        return String.format(java.util.Locale.ROOT," %.1f W",Math.abs(micro)/1e6f*batteryVolts);
    }
    /** HUD windows of their own: NativeActivity takes this window's surface, so views added to it never draw. */
    private final java.util.List<android.view.View> panels = new java.util.ArrayList<>();
    private void panel(android.view.View view, int gravity, boolean touchable) { panel(view, gravity, touchable, -2, -2, dp(8), dp(8)); }
    private void panel(android.view.View view, int gravity, boolean touchable, int width, int height, int x, int y) {
        getWindow().getDecorView().post(() -> {
            if (isFinishing() || isDestroyed()) return;
            WindowManager.LayoutParams params = new WindowManager.LayoutParams(width, height, WindowManager.LayoutParams.TYPE_APPLICATION_PANEL,
                WindowManager.LayoutParams.FLAG_NOT_FOCUSABLE | WindowManager.LayoutParams.FLAG_LAYOUT_IN_SCREEN
                    | (touchable ? WindowManager.LayoutParams.FLAG_NOT_TOUCH_MODAL : WindowManager.LayoutParams.FLAG_NOT_TOUCHABLE),
                android.graphics.PixelFormat.TRANSLUCENT);
            params.gravity = gravity; params.x = x; params.y = y;
            params.layoutInDisplayCutoutMode = WindowManager.LayoutParams.LAYOUT_IN_DISPLAY_CUTOUT_MODE_ALWAYS;
            params.token = getWindow().getDecorView().getWindowToken();
            try { getWindowManager().addView(view, params); panels.add(view); }
            catch (RuntimeException e) {
                android.util.Log.w("Zakuro", "Could not show a HUD window", e);
                if (!hudWarned) { hudWarned = true; showNativeMessage("This device refused the on-screen controls and info. They will not be shown."); }
            }
            if (touchViews.contains(view)) updateTouchVisibility();
        });
    }
    /** the touch controls' windows; hidden ones also stop taking touches, which then reach the game. */
    private final java.util.List<android.view.View> touchViews = new java.util.ArrayList<>();
    private boolean touchShown = true;
    private boolean batteryRegistered;
    private final android.content.BroadcastReceiver batteryReceiver = new android.content.BroadcastReceiver() {
        public void onReceive(android.content.Context context, android.content.Intent battery) {
            int level=battery.getIntExtra(android.os.BatteryManager.EXTRA_LEVEL,-1), scale=battery.getIntExtra(android.os.BatteryManager.EXTRA_SCALE,-1);
            int status=battery.getIntExtra(android.os.BatteryManager.EXTRA_STATUS,-1), tenths=battery.getIntExtra(android.os.BatteryManager.EXTRA_TEMPERATURE,Integer.MIN_VALUE);
            batteryVolts=battery.getIntExtra(android.os.BatteryManager.EXTRA_VOLTAGE,0)/1000f;
            batteryText=level>=0 && scale>0 ? Math.round(level*100f/scale)+"%" + ((status==android.os.BatteryManager.BATTERY_STATUS_CHARGING || status==android.os.BatteryManager.BATTERY_STATUS_FULL) ? " charging" : "")
                + (tenths!=Integer.MIN_VALUE ? String.format(java.util.Locale.ROOT," %.1f°C",tenths/10f) : "") : "";
        }
    };
    private final android.hardware.input.InputManager.InputDeviceListener inputListener = new android.hardware.input.InputManager.InputDeviceListener() {
        public void onInputDeviceAdded(int id) { updateTouchVisibility(); }
        public void onInputDeviceRemoved(int id) { updateTouchVisibility(); }
        public void onInputDeviceChanged(int id) { updateTouchVisibility(); }
    };
    private void updateBattleDockMargin() {
        if (pokezHud == null) return;
        android.view.View dock = pokezHud.battleDockView();
        if (!(dock.getLayoutParams() instanceof WindowManager.LayoutParams) || !dock.isAttachedToWindow()) return;
        WindowManager.LayoutParams lp = (WindowManager.LayoutParams) dock.getLayoutParams();
        int targetY = touchShown ? dp(58) : 0;
        if (lp.y != targetY) {
            lp.y = targetY;
            try {
                getWindowManager().updateViewLayout(dock, lp);
            } catch (RuntimeException ignored) {
            }
        }
    }
    private void updateTouchVisibility() {
        if(touchViews.isEmpty() || settings==null) {
            updateBattleDockMargin();
            return;
        }
        boolean gamepad=false;
        if(inputManager!=null) for(int id:inputManager.getInputDeviceIds()) {
            android.view.InputDevice device=inputManager.getInputDevice(id);
            if(device!=null && !device.isVirtual() && (device.supportsSource(android.view.InputDevice.SOURCE_GAMEPAD) || device.supportsSource(android.view.InputDevice.SOURCE_JOYSTICK))) { gamepad=true; break; }
        }
        boolean visible=settings.flag("touch_controls") && !(settings.flag("touch_auto_hide") && gamepad);
        if(!visible && touchShown) {
            touchMask=0; nativeTouch(0,-1,-1); nativeButton(106,false); nativeButton(107,false);
            nativeStick(0,Float.NaN,Float.NaN); nativeStick(1,Float.NaN,Float.NaN);
        }
        touchShown=visible;
        for(android.view.View view:touchViews) {
            view.setVisibility(visible ? android.view.View.VISIBLE : android.view.View.GONE);
            if(!(view.getLayoutParams() instanceof WindowManager.LayoutParams) || !view.isAttachedToWindow()) continue;
            WindowManager.LayoutParams params=(WindowManager.LayoutParams)view.getLayoutParams();
            int before=params.flags;
            params.flags=visible ? params.flags & ~WindowManager.LayoutParams.FLAG_NOT_TOUCHABLE : params.flags | WindowManager.LayoutParams.FLAG_NOT_TOUCHABLE;
            if(params.flags!=before) getWindowManager().updateViewLayout(view,params);
        }
        updateBattleDockMargin();
    }
    private Palette palette;
    private boolean menuOpen;
    private android.widget.TextView stats;
    private PokeZHudOverlay pokezHud;
    private final android.os.Handler hud = new android.os.Handler(android.os.Looper.getMainLooper());
    private volatile long lastSyncedMainMtime = 0L;
    private int saveSyncWatchTicks = 0;
    private final java.util.concurrent.ExecutorService saveWatchExec =
            java.util.concurrent.Executors.newSingleThreadExecutor(r -> new Thread(r, "pokez-save-watch"));
    private String nativeStats = "";
    private GameSettings settings;
    private final Runnable clock = new Runnable() {
        public void run() {
            if (stats != null && settings != null) {
                String text = settings.flag("show_clock") ? android.text.format.DateFormat.getTimeFormat(Game.this).format(new java.util.Date()) : "";
                if (settings.flag("show_battery")) text += "  " + batteryText + batteryPower();
                if ((settings.flag("show_fps") || settings.flag("warm_before_start")) && !nativeStats.isEmpty()) text += "\n" + nativeStats;
                stats.setText(text.trim());
                stats.setVisibility(text.trim().isEmpty() ? android.view.View.GONE : android.view.View.VISIBLE);
            }
            if (pokezHud != null && !menuOpen && !isFinishing()) {
                pokezHud.tick();
                syncMapPoseLoop();
            }
            if (++saveSyncWatchTicks >= 3 && !isFinishing()) {
                saveSyncWatchTicks = 0;
                final String gid = getIntent().getStringExtra("game_id");
                if (gid != null && !saveWatchExec.isShutdown()) {
                    try {
                        saveWatchExec.execute(() -> checkAndSyncModifiedSave(gid));
                    } catch (java.util.concurrent.RejectedExecutionException ignored) {}
                }
            }
            hud.postDelayed(this, 1000);
        }
    };

    private void checkAndSyncModifiedSave(String id) {
        if (PokeZConfig.load(this).externalSaveUri.isEmpty()) return;
        java.io.File main = SaveManager.findMainSaveFile(this, id);
        if (!main.isFile() || main.length() == 0) return;
        long m = main.lastModified();
        if (m != lastSyncedMainMtime && (System.currentTimeMillis() - m) >= 2000L) {
            lastSyncedMainMtime = m;
            SaveManager.syncToExternal(getApplicationContext(), id, false);
        }
    }
    private boolean mapPoseLoopActive = false;
    private final android.view.Choreographer.FrameCallback mapPoseFrame = new android.view.Choreographer.FrameCallback() {
        @Override public void doFrame(long frameTimeNanos) {
            if (isFinishing() || menuOpen || pokezHud == null || !pokezHud.isLiveMapActive()) {
                mapPoseLoopActive = false;
                return;
            }
            pokezHud.tickMapPoseFrame();
            android.view.Choreographer.getInstance().postFrameCallback(this);
        }
    };
    private void syncMapPoseLoop() {
        boolean shouldRun = !isFinishing() && !menuOpen && pokezHud != null && pokezHud.isLiveMapActive();
        if (shouldRun && !mapPoseLoopActive) {
            mapPoseLoopActive = true;
            android.view.Choreographer.getInstance().postFrameCallback(mapPoseFrame);
        } else if (!shouldRun && mapPoseLoopActive) {
            mapPoseLoopActive = false;
            android.view.Choreographer.getInstance().removeFrameCallback(mapPoseFrame);
        }
    }
    private final Runnable mapTick = new Runnable() {
        public void run() {
            if (pokezHud != null && !menuOpen && !isFinishing()) {
                pokezHud.tickFastUi();
                if (pokezHud.isLiveMapActive()) {
                    pokezHud.tickMapFast();
                }
                syncMapPoseLoop();
            } else if (mapPoseLoopActive) {
                mapPoseLoopActive = false;
                android.view.Choreographer.getInstance().removeFrameCallback(mapPoseFrame);
            }
            hud.postDelayed(this, 160);
        }
    };
    public void updateNativeStats(String text) { runOnUiThread(() -> nativeStats = text == null ? "" : text); }
    /** The game's software keyboard: buttons one per line, left to right, the last confirms. */
    public void showKeyboard(String hint, String text, int maxLength, String buttons, boolean refused) { runOnUiThread(() -> {
        android.widget.EditText edit = new android.widget.EditText(this);
        edit.setSingleLine(); edit.setText(text); edit.setSelection(edit.length());
        if (maxLength > 0) edit.setFilters(new android.text.InputFilter[]{new android.text.InputFilter.LengthFilter(maxLength)});
        String[] labels = buttons.isEmpty() ? new String[]{"OK"} : buttons.split("\n", -1);
        int last = labels.length - 1;
        AlertDialog.Builder builder = new AlertDialog.Builder(this, palette.dialogTheme()).setCancelable(false).setView(edit)
                .setTitle(hint.isEmpty() ? "Enter text" : hint).setMessage(refused ? "That text isn't accepted. Try again." : null)
                .setPositiveButton(labels[last].isEmpty() ? "OK" : labels[last], (d, w) -> nativeKeyboard(edit.getText().toString(), last));
        // ponytail: a middle button (three-button keyboards) shows as neutral, Android has no fourth slot
        if (last >= 1) builder.setNegativeButton(labels[0], (d, w) -> nativeKeyboard(edit.getText().toString(), 0));
        if (last >= 2) builder.setNeutralButton(labels[1], (d, w) -> nativeKeyboard(edit.getText().toString(), 1));
        AlertDialog dialog = builder.create();
        dialog.setOnKeyListener((d, code, event) -> { // Start confirms, as in settings
            if (code != KeyEvent.KEYCODE_BUTTON_START) return false;
            if (event.getAction() == KeyEvent.ACTION_UP) dialog.getButton(DialogInterface.BUTTON_POSITIVE).performClick();
            return true;
        });
        if (dialog.getWindow() != null) dialog.getWindow().setSoftInputMode(android.view.WindowManager.LayoutParams.SOFT_INPUT_STATE_ALWAYS_VISIBLE);
        dialog.show();
        edit.requestFocus();
    }); }
    public void showNativeMessage(String text) { runOnUiThread(() -> android.widget.Toast.makeText(this, text, android.widget.Toast.LENGTH_LONG).show()); }
    public void playNativePokemonCry(int speciesId, int form) {
        PokeZSprites.playPokemonCry(this, speciesId, form, false);
    }
    private static final int MICROPHONE=1;
    @Override public void onRequestPermissionsResult(int code, String[] permissions, int[] results) {
        super.onRequestPermissionsResult(code,permissions,results);
        if(code==MICROPHONE && (results.length==0 || results[0]!=android.content.pm.PackageManager.PERMISSION_GRANTED))
            showNativeMessage("No microphone permission: the game hears silence. Blow still works.");
    }
    private int dp(int n) { return Math.round(n * getResources().getDisplayMetrics().density); }
    private void overlays() {
        String id = getIntent().getStringExtra("game_id");
        if (id == null) return;
        settings = GameSettings.load(this, id);
        String orientation=(String)settings.values.get("orientation");
        setRequestedOrientation(orientation.equals("portrait") ? android.content.pm.ActivityInfo.SCREEN_ORIENTATION_SENSOR_PORTRAIT
                : orientation.equals("auto") ? android.content.pm.ActivityInfo.SCREEN_ORIENTATION_FULL_SENSOR : android.content.pm.ActivityInfo.SCREEN_ORIENTATION_SENSOR_LANDSCAPE);
        // the handheld's microphone: asked for at launch; refused, the native side cannot open it and the game hears silence
        if("device".equals(settings.values.get("microphone")) && checkSelfPermission(android.Manifest.permission.RECORD_AUDIO)!=android.content.pm.PackageManager.PERMISSION_GRANTED)
            requestPermissions(new String[]{android.Manifest.permission.RECORD_AUDIO},MICROPHONE);
        if(settings.flag("show_battery")) {
            registerReceiver(batteryReceiver,new android.content.IntentFilter(android.content.Intent.ACTION_BATTERY_CHANGED)); batteryRegistered=true;
        }
        stats = new android.widget.TextView(this); stats.setTextColor(0xffffffff); stats.setBackgroundColor(0x99000000); stats.setTextSize(13); stats.setTypeface(android.graphics.Typeface.MONOSPACE);
        stats.setPadding(dp(6), dp(3), dp(6), dp(3)); stats.setVisibility(android.view.View.GONE);
        panel(stats, android.view.Gravity.TOP | android.view.Gravity.START, false);
        pokezHud = new PokeZHudOverlay(this, id, new PokeZHudOverlay.HostActions() {
            @Override public void openCompanion(int initialTab) { openCompanionDirect(initialTab); }
            @Override public void openWardrobe() { openWardrobeDirect(); }
            @Override public void openEmulatorSettings() { openEmulatorSettingsDirect(); }
            @Override public void openMenuHub(int initialTab, boolean openedByXButton) { openMenuHubDirect(initialTab, openedByXButton); }
            @Override public void setShieldHeld(boolean held) {
                if (held) touchMask |= 512; else touchMask &= ~512;
                nativeTouch(touchMask, -1, -1);
            }
        });
        panel(pokezHud.locationView(), android.view.Gravity.TOP | android.view.Gravity.START, false, -2, -2, dp(10), dp(10));
        panel(pokezHud.pipView(), android.view.Gravity.TOP | android.view.Gravity.END, true, -2, -2, dp(10), dp(10));
        panel(pokezHud.battleTopView(), android.view.Gravity.TOP | android.view.Gravity.FILL_HORIZONTAL, false, -1, -2, 0, dp(8));
        panel(pokezHud.repelBannerView(), android.view.Gravity.TOP | android.view.Gravity.CENTER_HORIZONTAL, false, -2, -2, 0, dp(8));
        panel(pokezHud.battleDockView(), android.view.Gravity.BOTTOM | android.view.Gravity.FILL_HORIZONTAL, false, -1, -2, 0, settings.flag("touch_controls") ? dp(58) : 0);
        panel(pokezHud.xMenuView(), android.view.Gravity.FILL, false, -1, -1, 0, 0);
        panel(pokezHud.townMapRingView(), android.view.Gravity.TOP | android.view.Gravity.START, false, 1, 1, 0, 0);
        panel(pokezHud.townMapTopView(), android.view.Gravity.TOP | android.view.Gravity.START, false, 1, 1, 0, 0);
        panel(pokezHud.townMapRightView(), android.view.Gravity.TOP | android.view.Gravity.START, false, 1, 1, 0, 0);
        panel(pokezHud.townMapBottomView(), android.view.Gravity.TOP | android.view.Gravity.START, false, 1, 1, 0, 0);
        if (settings.flag("touch_controls")) {
            android.widget.LinearLayout controls = new android.widget.LinearLayout(this);
            String[] labels={"L","↑","↓","←","→","Select","Start","Y","X","B","A","R","ZL","ZR","L3","R3"};
            int[] keys={512,64,128,32,16,4,8,2048,1024,2,1,256,16384,32768,-106,-107};
            android.widget.HorizontalScrollView scroll = new android.widget.HorizontalScrollView(this);
            for(int i=0;i<labels.length;i++) {
                android.widget.Button key=new android.widget.Button(this); key.setText(labels[i]); key.setContentDescription("Game button " + labels[i]);
                final int code=keys[i]; key.setOnTouchListener((v,event) -> {
                    if(event.getActionMasked()==android.view.MotionEvent.ACTION_DOWN) { if (code < 0) nativeButton(-code,true); else { touchMask |= code; nativeTouch(touchMask,-1,-1); } return true; }
                    if(event.getActionMasked()==android.view.MotionEvent.ACTION_UP || event.getActionMasked()==android.view.MotionEvent.ACTION_CANCEL) { if (code < 0) nativeButton(-code,false); else { touchMask &= ~code; nativeTouch(touchMask,-1,-1); } if(event.getActionMasked()==android.view.MotionEvent.ACTION_UP) v.performClick(); return true; }
                    return true;
                });
                controls.addView(key,new android.widget.LinearLayout.LayoutParams(dp(56),dp(56)));
            }
            scroll.addView(controls); touchViews.add(scroll); panel(scroll, android.view.Gravity.BOTTOM, true, -1, -2, 0, 0);
            for(int i=0;i<2;i++) {
                final int index=i;
                android.widget.TextView stick=new android.widget.TextView(this); stick.setText(i==0 ? "Circle Pad" : "C-stick"); stick.setGravity(android.view.Gravity.CENTER); stick.setTextColor(0xffffffff); stick.setBackgroundColor(0x99555555);
                stick.setContentDescription(i==0 ? "Touch Circle Pad" : "Touch C-stick");
                stick.setOnTouchListener((v,e) -> {
                    int action=e.getActionMasked();
                    if(action==android.view.MotionEvent.ACTION_UP || action==android.view.MotionEvent.ACTION_CANCEL) nativeStick(index,Float.NaN,Float.NaN);
                    else nativeStick(index,Math.max(-1,Math.min(1,(e.getX()/v.getWidth()*2-1))),Math.max(-1,Math.min(1,1-e.getY()/v.getHeight()*2)));
                    return true;
                });
                touchViews.add(stick); panel(stick, android.view.Gravity.BOTTOM | (i==0 ? android.view.Gravity.START : android.view.Gravity.END), true, dp(100), dp(100), 0, dp(64));
            }
        }
        inputManager=(android.hardware.input.InputManager)getSystemService(INPUT_SERVICE);
        inputManager.registerInputDeviceListener(inputListener,hud); updateTouchVisibility();
        hud.post(clock);
        hud.post(mapTick);
    }
    @Override public void onBackPressed() { }
    @Override public boolean dispatchKeyEvent(KeyEvent event) {
        if((event.getKeyCode()==KeyEvent.KEYCODE_BACK || event.getKeyCode()==KeyEvent.KEYCODE_BUTTON_MODE) && !menuOpen && errorDialog==null) {
            return true;
        }
        return super.dispatchKeyEvent(event);
    }
    public void showPauseMenu() { }
    public void showCompanionScreen() { runOnUiThread(() -> openCompanionDirect(0)); }

    private void reloadConfigAndHud() {
        nativeReloadPokeZConfig();
        if (pokezHud != null) pokezHud.reloadConfig();
    }

    private void showCompanionAfterPause(int initialTab) {
        PokeZCompanion.show(
                this,
                palette,
                getIntent().getStringExtra("game_id"),
                true,
                initialTab,
                this::reloadConfigAndHud,
                () -> {
                    menuOpen = false;
                    softPauseMenuOpen = false;
                    PokeZSfx.playClose();
                    nativeCommand(hudSoftPauseOpen ? MENU_PAUSE : MENU_RESUME);
                });
    }

    private void showWardrobeAfterPause() {
        PokeZFashionDialog.show(
                this,
                palette,
                getIntent().getStringExtra("game_id"),
                true,
                this::reloadConfigAndHud,
                () -> {
                    menuOpen = false;
                    softPauseMenuOpen = false;
                    PokeZSfx.playClose();
                    nativeCommand(hudSoftPauseOpen ? MENU_PAUSE : MENU_RESUME);
                });
    }

    private void openCompanionDirect(int initialTab) {
        if (menuOpen || errorDialog != null || isFinishing()) return;
        menuOpen = true;
        softPauseMenuOpen = true;
        PokeZSfx.playOpen();
        nativeCommand(MENU_PAUSE);
        showCompanionAfterPause(initialTab);
    }

    private void openWardrobeDirect() {
        if (menuOpen || errorDialog != null || isFinishing()) return;
        menuOpen = true;
        softPauseMenuOpen = true;
        PokeZSfx.playOpen();
        nativeCommand(MENU_PAUSE);
        showWardrobeAfterPause();
    }

    private void openEmulatorSettingsDirect() {
        if (menuOpen || errorDialog != null || isFinishing()) return;
        menuOpen = true;
        softPauseMenuOpen = false;
        PokeZSfx.playOpen();
        nativeCommand(PAUSE);
        openSettingsAfterPause();
    }

    private void openMenuHubDirect(int initialTab, boolean openedByXButton) {
        if (menuOpen || errorDialog != null || isFinishing()) return;
        menuOpen = true;
        softPauseMenuOpen = true;
        PokeZSfx.playOpen();
        nativeCommand(MENU_PAUSE);
        PokeZMenuHub.show(
                this,
                palette,
                getIntent().getStringExtra("game_id"),
                initialTab,
                new PokeZMenuHub.HubCallbacks() {
                    @Override public void onDismiss() {
                        menuOpen = false;
                        softPauseMenuOpen = false;
                        PokeZSfx.playClose();
                        if (openedByXButton) PokeZCompanion.nativeUiAction(46);
                        nativeCommand(hudSoftPauseOpen ? MENU_PAUSE : MENU_RESUME);
                    }
                    @Override public void onOpenCompanion(int tab) {
                        if (openedByXButton) PokeZCompanion.nativeUiAction(46);
                        showCompanionAfterPause(tab);
                    }
                    @Override public void onOpenWardrobe() {
                        if (openedByXButton) PokeZCompanion.nativeUiAction(46);
                        showWardrobeAfterPause();
                    }
                    @Override public void onOpenSettings() {
                        if (openedByXButton) PokeZCompanion.nativeUiAction(46);
                        showCompanionAfterPause(PokeZCompanion.TAB_GAMEPLAY);
                    }
                    @Override public void onOpenEmulatorSettings() {
                        softPauseMenuOpen = false;
                        nativeCommand(PAUSE);
                        if (openedByXButton) PokeZCompanion.nativeUiAction(46);
                        openSettingsAfterPause();
                    }
                    @Override public void onOpenSaveFolder() {
                        SaveManager.showSaveLocationDialog(
                                Game.this, palette, getIntent().getStringExtra("game_id"), true, null);
                    }
                    @Override public void onPokeZConfigChanged() {
                        reloadConfigAndHud();
                    }
                    @Override public void onRestartGame() {
                        softPauseMenuOpen = false;
                        if (openedByXButton) PokeZCompanion.nativeUiAction(46);
                        confirmRestart();
                    }
                    @Override public void onQuitToLibrary() {
                        softPauseMenuOpen = false;
                        if (openedByXButton) PokeZCompanion.nativeUiAction(46);
                        confirmExit();
                    }
                    @Override public void onClassic3dsAction(int uiActionCode) {
                        menuOpen = false;
                        softPauseMenuOpen = false;
                        if (uiActionCode > 0) {
                            PokeZCompanion.nativeUiAction(uiActionCode);
                        }
                        nativeCommand(RESUME);
                    }
                });
    }
    /** The game's cheat file changed in its settings: the core reads it again, enhancements stay as they are. */
    void reloadCheats() { nativeCommand(RELOADCHEATS); }
    private void confirmRestart() {
        // Relaunch from saved settings: a core-only restart would keep this launch's options (e.g. HD textures).
        confirm("Restart game?","Unsaved progress will be lost. In-game saves are kept.","Restart",() -> {
            menuOpen = false;
            String id=getIntent().getStringExtra("game_id");
            android.content.Intent next=new android.content.Intent(getIntent());
            try { GameSettings.load(this,id).apply(next,GameImport.active(this,id)); pendingRestart=next; finish(); }
            catch(Exception e) { nativeCommand(RESTART); }
        },() -> { menuOpen=false; nativeCommand(RESUME); });
    }
    private void confirmExit() {
        confirm("Exit to library?","Unsaved progress is lost. In-game saves are kept.","Exit",() -> { menuOpen=false; nativeCommand(EXIT); finish(); },() -> { menuOpen=false; nativeCommand(RESUME); });
    }
    /** A confirmation with Cancel focused; A clicks the focused button, B cancels. Yes runs the action and resumes the game, cancel runs back. */
    private void confirm(String title, String message, String yes, Runnable action, Runnable back) {
        boolean[] ran={false};
        AlertDialog d=new AlertDialog.Builder(this,palette.dialogTheme()).setTitle(title).setMessage(message)
            .setPositiveButton(yes,(dd,w) -> { ran[0]=true; action.run(); }).setNegativeButton("Cancel",null).create();
        d.setOnDismissListener(dd -> { menuOpen=false; if(ran[0]) nativeCommand(RESUME); else back.run(); });
        d.setOnKeyListener((dd,code,event) -> {
            if(code!=KeyEvent.KEYCODE_BUTTON_A && code!=KeyEvent.KEYCODE_BUTTON_B) return false;
            if(event.getAction()==KeyEvent.ACTION_UP) {
                if(code==KeyEvent.KEYCODE_BUTTON_B) dd.cancel();
                else if(d.getCurrentFocus()!=null) d.getCurrentFocus().performClick();
            }
            return true;
        });
        d.show(); palette.dialog(d,true); android.widget.Button cancel=d.getButton(AlertDialog.BUTTON_NEGATIVE); cancel.post(cancel::requestFocusFromTouch);
    }
    private void liveHud() {
        if(settings.flag("show_battery") && !batteryRegistered) {
            registerReceiver(batteryReceiver,new android.content.IntentFilter(android.content.Intent.ACTION_BATTERY_CHANGED)); batteryRegistered=true;
        }
        hud.removeCallbacks(clock); hud.post(clock);
        hud.removeCallbacks(mapTick); hud.post(mapTick);
    }
    /** True when the stored settings differ from the running ones only in what the Java HUD draws. */
    private static boolean onlyHudChanged(GameSettings running, GameSettings stored) {
        GameSettings same=running.copy();
        same.values.put("show_clock",stored.values.get("show_clock")); same.values.put("show_battery",stored.values.get("show_battery"));
        return same.json().equals(stored.json()) && same.resolution==stored.resolution && same.textures==stored.textures && same.driver.equals(stored.driver);
    }
    @Override protected void onNewIntent(android.content.Intent next) {
        super.onNewIntent(next);
        if (java.util.Objects.equals(getIntent().getStringExtra("game_id"),next.getStringExtra("game_id"))) return;
        menuOpen=true;
        nativeCommand(PAUSE);
        confirm("Switch games?","Unsaved progress in the current game will be lost. In-game saves are kept.","Switch",
            () -> { pendingRestart=next; finish(); },() -> { menuOpen=false; nativeCommand(RESUME); });
    }
    private void openSettingsAfterPause() {
        String id=getIntent().getStringExtra("game_id");
        try {
            SettingsDialog.show(this,id,GameImport.active(this,id),getIntent().getStringExtra("game_name"),true,
                () -> {
                    menuOpen=false;
                    android.content.Intent next=new android.content.Intent(getIntent());
                    try {
                        GameSettings stored=GameSettings.load(this,id);
                        if(settings!=null && onlyHudChanged(settings,stored)) { // clock and battery switch live, no restart
                            if(!stored.name.isEmpty()) getIntent().putExtra("game_name",stored.name);
                            settings=stored; liveHud(); nativeCommand(RESUME); return;
                        }
                        stored.apply(next,GameImport.active(this,id));
                    }
                    catch(Exception e) { showNativeMessage(e.getMessage()); nativeCommand(RESUME); return; }
                    pendingRestart = next; finish();
                }, () -> { menuOpen=false; nativeCommand(RESUME); },null,null,null);
        } catch(Exception e) { menuOpen=false; showNativeMessage(e.getMessage()); nativeCommand(RESUME); }
    }
    /** A bound controller hotkey went down. runtime.rs consumes those keys, so they never reach dispatchKeyEvent or the game. */
    public void runHotkey(String name) {
        if (name == null) return;
        switch (name) {
            case "quick_save":
            case "quick_load":
            case "swap_screens":
            case "cycle_layout":
            case "screenshot":
            case "pause_menu":
                break;
        }
    }
    public void storeNativeScreenshot(byte[] pixels, int width, int height) { }
    private String runtimeError;
    private volatile SaveArchive.Guard saveGuard;
    /** Called before the native runtime opens any save files. */
    public String prepareSaves() {
        // A pending update confirmed after the game starts would kill it mid-save: drop it. Never fails the launch.
        try { android.content.pm.PackageInstaller installer = getPackageManager().getPackageInstaller();
            for (android.content.pm.PackageInstaller.SessionInfo s : installer.getMySessions()) installer.abandonSession(s.getSessionId()); } catch (Exception ignored) { }
        try {
            String id = getIntent().getStringExtra("game_id");
            int bootMode = getIntent().getIntExtra("boot_mode", GameLaunch.BOOT_NORMAL);
            saveGuard = SaveArchive.lock(getFilesDir(), id);
            SaveArchive.recover(getFilesDir(), id);
            if (bootMode == GameLaunch.BOOT_NEW_GAME) {
                SaveManager.prepareNewGameLocked(this, id);
            } else {
                String syncMsg = SaveManager.syncFromExternalLocked(this, id);
                if (syncMsg != null) android.util.Log.i("Zakuro", syncMsg);
                if (PokeZConfig.load(this).externalSaveUri.isEmpty()
                        && SaveManager.isFreshNewGamePending(this, id)
                        && SaveManager.findMainSaveFile(this, id).isFile()) {
                    SaveManager.clearFreshNewGame(this, id);
                }
            }
            java.io.File initMain = SaveManager.findMainSaveFile(this, id);
            lastSyncedMainMtime = initMain.isFile() ? initMain.lastModified() : 0L;
            if (PokeZConfig.load(this).unlockAllClothes) {
                java.io.File main = SaveManager.findMainSaveFile(this, id);
                if (main.isFile()) {
                    try {
                        String rawInspect = PokeZFashionDialog.nativeInspectSaveFashion(main.getAbsolutePath());
                        org.json.JSONObject snap = new org.json.JSONObject(rawInspect == null ? "{}" : rawInspect);
                        if (snap.optBoolean("ok", false) && !snap.optBoolean("boutique_unlocked", false)) {
                            PokeZFashionDialog.nativeUnlockBoutiqueClothes(main.getAbsolutePath());
                        }
                    } catch (Exception e) {
                        android.util.Log.w("Zakuro", "Auto-unlock wardrobe skipped", e);
                    }
                }
            }
            return null;
        } catch (Exception e) {
            return "Cannot open saves. " + e.getMessage();
        }
    }
    private AlertDialog errorDialog;
    @Override public void onCreate(Bundle state) {
        Diagnostics.installCrashHandler(this);
        super.onCreate(state);
        PokeZSfx.init(this);
        palette=new Palette(this);
        getWindow().addFlags(WindowManager.LayoutParams.FLAG_KEEP_SCREEN_ON);
        fullscreen();
        getWindow().getDecorView().setOnApplyWindowInsetsListener((v, insets) -> {
            android.view.DisplayCutout cutout = insets.getDisplayCutout();
            int l = cutout != null ? Math.max(cutout.getSafeInsetLeft(), 0) : 0;
            int t = cutout != null ? Math.max(cutout.getSafeInsetTop(), 0) : 0;
            int r = cutout != null ? Math.max(cutout.getSafeInsetRight(), 0) : 0;
            int b = cutout != null ? Math.max(cutout.getSafeInsetBottom(), 0) : 0;
            nativeSafeInsets(l, t, r, b);
            return v.onApplyWindowInsets(insets);
        });
        overlays();
        displays = (android.hardware.display.DisplayManager)getSystemService(DISPLAY_SERVICE);
        displays.registerDisplayListener(displayListener,hud); updateSecondDisplay();
        if (state != null && state.getString("runtimeError") != null)
            showRuntimeError(state.getString("runtimeError"));
    }
    /** JNI signature: (Ljava/lang/String;)V. Finish only after acknowledgment. */
    public void showRuntimeError(String message) {
        runOnUiThread(() -> {
            if (isFinishing() || isDestroyed() || errorDialog != null) return;
            runtimeError = message == null || message.trim().isEmpty()
                    ? "The game could not start. Please check the imported build." : message;
            errorDialog = new AlertDialog.Builder(this, palette.dialogTheme())
                    .setTitle("Game stopped")
                    .setMessage(runtimeError)
                    .setCancelable(false)
                    .setPositiveButton("Return to library", (dialog, which) -> finish())
                    .create();
            errorDialog.setCanceledOnTouchOutside(false);
            errorDialog.setOnKeyListener((dialog, code, event) -> {
                if (code != KeyEvent.KEYCODE_BUTTON_A && code != KeyEvent.KEYCODE_BUTTON_B) return false;
                if (event.getAction() == KeyEvent.ACTION_UP) finish();
                return true;
            });
            errorDialog.show(); palette.dialog(errorDialog, false);
            errorDialog.getButton(DialogInterface.BUTTON_POSITIVE).requestFocus();
        });
    }
    /** Compatibility with the current native report_error call site. */
    public void showNativeError(String message) { showRuntimeError(message); }
    @Override protected void onSaveInstanceState(Bundle state) {
        if (runtimeError != null) state.putString("runtimeError", runtimeError);
        super.onSaveInstanceState(state);
    }
    private android.os.PerformanceHintManager.Session hintSession;
    /** The target follows the selected emulation speed; unlimited aims for 4x. */
    public void startPerformanceHints(int[] tids, long targetNanos) {
        if (android.os.Build.VERSION.SDK_INT < 31) return;
        try {
            if(hintSession != null) { hintSession.updateTargetWorkDuration(Math.max(1,targetNanos)); return; }
            android.os.PerformanceHintManager manager = getSystemService(android.os.PerformanceHintManager.class);
            if (manager != null) hintSession = manager.createHintSession(tids, Math.max(1, targetNanos));
        } catch (Throwable e) { android.util.Log.w("Zakuro", "PerformanceHintManager", e); }
    }
    public void reportFrame(long actualNanos) {
        android.os.PerformanceHintManager.Session session = hintSession;
        if (session == null) return;
        try { session.reportActualWorkDuration(actualNanos); }
        catch (Throwable e) { android.util.Log.w("Zakuro", "reportActualWorkDuration", e); hintSession = null; }
    }
    @Override protected void onDestroy() {
        if (hintSession != null) {
            try { hintSession.close(); } catch (Throwable e) { android.util.Log.w("Zakuro", "Closing hint session", e); }
            hintSession = null;
        }
        if (inputManager != null) inputManager.unregisterInputDeviceListener(inputListener);
        if (batteryRegistered) { unregisterReceiver(batteryReceiver); batteryRegistered=false; }
        if (displays != null) displays.unregisterDisplayListener(displayListener);
        if (secondDisplay != null) { secondDisplay.dismiss(); secondDisplay=null; }
        nativeSecondSurface(null);
        mapPoseLoopActive = false;
        android.view.Choreographer.getInstance().removeFrameCallback(mapPoseFrame);
        hud.removeCallbacksAndMessages(null);
        if (pokezHud != null) {
            pokezHud.dismissStrInputOverlay();
            pokezHud.dismissIntroOverlay();
            pokezHud.dismissFacilityOverlay();
            pokezHud.dismissBattleBagOverlay();
            pokezHud.dismissBattleMoveForgetOverlay();
        }
        for (android.view.View view : panels) {
            try { getWindowManager().removeViewImmediate(view); } catch (RuntimeException e) { android.util.Log.w("Zakuro", "Removing a HUD window", e); }
        }
        panels.clear();
        if (errorDialog != null) { errorDialog.dismiss(); errorDialog = null; }
        saveWatchExec.shutdownNow();
        PokeZSfx.release();
        // NativeActivity unload joins android_main; only then may a new native session start.
        super.onDestroy();
        if (saveGuard != null) {
            try { saveGuard.close(); } catch (java.io.IOException e) { android.util.Log.w("Zakuro", "Closing save lock", e); }
            saveGuard = null;
        }
        String gameId = getIntent().getStringExtra("game_id");
        if (gameId != null) SaveManager.syncToExternalAsync(getApplicationContext(), gameId);
        if (pendingRestart != null) {
            android.content.Intent next = pendingRestart;
            pendingRestart = null;
            next.addFlags(android.content.Intent.FLAG_ACTIVITY_NEW_TASK);
            android.content.Context application = getApplicationContext();
            new android.os.Handler(android.os.Looper.getMainLooper()).post(() -> application.startActivity(next));
        }
    }
    @Override protected void onActivityResult(int requestCode, int resultCode, android.content.Intent data) {
        super.onActivityResult(requestCode, resultCode, data);
        if (PokeZFashionDialog.handleActivityResult(this, requestCode, resultCode, data)) return;
        if (PokeZHookTrackerDialog.handleActivityResult(this, requestCode, resultCode, data)) return;
        SaveManager.handleActivityResult(this, requestCode, resultCode, data);
    }
    @Override public void onWindowFocusChanged(boolean focused) {
        super.onWindowFocusChanged(focused);
        if (focused) fullscreen();
        else touchMask=0;
    }
    @Override protected void onResume() {
        super.onResume();
        playStart=android.os.SystemClock.elapsedRealtime();
        playClock.postDelayed(playCheckpoint,60_000);
        updateSecondDisplay();
        fullscreen();
        if ((menuOpen && softPauseMenuOpen) || (!menuOpen && hudSoftPauseOpen)) {
            nativeCommand(MENU_PAUSE);
        }
        syncMapPoseLoop();
    }
    private long playStart;
    // a game that is killed loses at most the last minute of play time, not the session
    private final android.os.Handler playClock=new android.os.Handler(android.os.Looper.getMainLooper());
    private final Runnable playCheckpoint=new Runnable(){ @Override public void run(){ recordPlay(false); playClock.postDelayed(this,60_000); } };
    /** Play time and last-played for the library, in a file only this process writes; the time since playStart is added once. */
    private void recordPlay(boolean now) {
        String id=getIntent().getStringExtra("game_id");
        long time=android.os.SystemClock.elapsedRealtime();
        if(id!=null) {
            android.content.SharedPreferences played=getSharedPreferences("played",MODE_MULTI_PROCESS);
            android.content.SharedPreferences.Editor edit=played.edit().putLong(id+".ms",played.getLong(id+".ms",0)+time-playStart)
                    .putLong(id+".last",System.currentTimeMillis());
            if(now) edit.commit(); else edit.apply(); // commit on pause: the launcher reads this file in its onResume
        }
        playStart=time;
    }
    @Override protected void onPause() {
        mapPoseLoopActive = false;
        android.view.Choreographer.getInstance().removeFrameCallback(mapPoseFrame);
        playClock.removeCallbacks(playCheckpoint);
        recordPlay(true);
        String gameId = getIntent().getStringExtra("game_id");
        if (gameId != null) SaveManager.syncToExternalAsync(getApplicationContext(), gameId);
        super.onPause(); // last: a native fault in here must not lose the record
    }
    private void fullscreen() {
        getWindow().setDecorFitsSystemWindows(false);
        WindowManager.LayoutParams lp = getWindow().getAttributes();
        lp.layoutInDisplayCutoutMode = WindowManager.LayoutParams.LAYOUT_IN_DISPLAY_CUTOUT_MODE_ALWAYS;
        getWindow().setAttributes(lp);
        WindowInsetsController controller = getWindow().getInsetsController();
        if (controller != null) {
            controller.hide(WindowInsets.Type.systemBars());
            controller.setSystemBarsBehavior(WindowInsetsController.BEHAVIOR_SHOW_TRANSIENT_BARS_BY_SWIPE);
        }
    }
}
