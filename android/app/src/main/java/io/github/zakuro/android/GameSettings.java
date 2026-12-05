package io.github.zakuro.android;

import android.content.Context;
import android.content.Intent;
import android.content.SharedPreferences;
import java.io.File;
import java.util.*;

/** Per-title typed settings. The advanced JSON keys are shared with the native frontend. */
final class GameSettings {
    static final String[] GROUPS = {"Display", "Performance", "Controls", "Button mapping", "Motion", "Audio", "System", "Advanced"};
    static final class Setting {
        final String key, label, group, help;
        final Object initial;
        final float min, max;
        final String[] choices;
        Setting(String group, String key, String label, Object initial, float min, float max,
                String choices, String help) {
            this.group = group; this.key = key; this.label = label; this.initial = initial;
            this.min = min; this.max = max; this.choices = choices == null ? null : choices.split("\\|");
            this.help = help;
        }
        Object normalize(Object value) {
            if (initial instanceof Boolean) return value instanceof Boolean ? value : initial;
            if (initial instanceof String) {
                if (value instanceof String && (choices == null ? ((String) value).length() <= 64 : Arrays.asList(choices).contains(value))) return value;
                return initial;
            }
            if (!(value instanceof Number)) return initial;
            double number = ((Number) value).doubleValue();
            if (!Double.isFinite(number)) return initial;
            number = Math.max(min, Math.min(max, number));
            if (initial instanceof Integer) return Integer.valueOf((int) Math.round(number));
            return Float.valueOf((float) number);
        }
    }
    private static Setting flag(String group, String key, String label, boolean value, String help) {
        return new Setting(group, key, label, value, 0, 1, null, help);
    }
    private static Setting choice(String group, String key, String label, String value, String choices, String help) {
        return new Setting(group, key, label, value, 0, 0, choices, help);
    }
    /** Free text up to 64 characters. */
    private static Setting text(String group, String key, String label, String help) {
        return new Setting(group, key, label, "", 0, 0, null, help);
    }
    private static Setting number(String group, String key, String label, Object value, float min, float max, String help) {
        return new Setting(group, key, label, value, min, max, null, help);
    }
    static final Setting[] ALL = {
        flag("Display", "dual_display", "Bottom screen on second display", false, "Top screen on this display, bottom screen on a connected presentation display. Disconnecting restores the selected layout. Swap screens reverses the routing."),
        choice("Display", "layout", "Screen layout", "stacked", "stacked|side_by_side|large_top|hybrid|custom|top_only|bottom_only", "Choose how the two screens share the display. Custom places each screen where the Custom settings below put it."),
        flag("Display", "swap_screens", "Swap top and bottom screens", false, "Exchange their positions in the selected layout."),
        flag("Display", "external_stretch", "Fill second display", false, "Fill the physical second display independently of the main display. Can change the picture proportions."),
        choice("Display", "orientation", "Display orientation", "landscape", "auto|landscape|portrait", "Automatic follows device rotation. Landscape and Portrait follow the sensor within the selected orientation."),
        choice("Display", "screen_rotation", "Screen rotation", "normal", "normal|clockwise|counterclockwise|upside_down", "Turns both screens inside the display, to hold the handheld sideways for book-style games. Touch turns with them."),
        choice("Display", "filter", "Picture filter", "smooth", "smooth|sharp|pixels", "How the screens look when scaled."),
        choice("Display", "picture_effect", "Picture effect", "none", "none|sharpen|vivid_colours|scanlines|smooth_edges|custom", "Sharpen: crisper detail. Vivid colours: richer colour and contrast. Scanlines: darkened lines like an old screen. Smooth edges: softens jagged edges. Custom shader: your own picture shader from the shaders folder, 2D only."),
        number("Display", "effect_strength", "Effect strength (%)", 50, 0, 100, "How strongly the picture effect applies."),
        text("Display", "custom_shader", "Custom shader file", "For Custom shader: a .glsl file name in Android/data/io.github.stevemck01.pokemonz/files/shaders. If it does not compile, the normal picture shows and a message says why."),
        number("Display", "top_width", "Top screen shape", 400f, 320, 800, "Original 5:3, 16:9 or 21:9. Wide shapes stretch the picture unless the game has a matching widescreen code."),
        number("Display", "screen_gap", "Screen gap", 0, 0, 40, "Space between the two screens, in console pixels, in Stacked and Side by side."),
        number("Display", "small_screen", "Small screen size (%)", 50, 25, 100, "Size of the small screens in Large top and Hybrid, in percent."),
        flag("Display", "stretch", "Fill the available screen area", false, "Changes the picture's proportions to fill its area."),
        flag("Display", "integer_scale", "Whole-pixel scaling", false, "Use whole scaling steps where the layout allows."),
        choice("Display", "background", "Background colour", "black", "black|dark_grey|grey|white|custom", "The colour around and between the screens. Custom uses the colour below."),
        text("Display", "background_hex", "Custom background colour (#RRGGBB)", "For Custom: # and six hex digits, like #203040. Anything else shows black."),
        number("Display", "top_x", "Custom: top screen left (%)", 27, 0, 100, "Used by the Custom layout. Where the top screen's left edge is, in percent of the display width."),
        number("Display", "top_y", "Custom: top screen top (%)", 0, 0, 100, "Used by the Custom layout. Where the top screen's top edge is, in percent of the display height."),
        number("Display", "top_size", "Custom: top screen width (%)", 46, 10, 100, "Used by the Custom layout. The top screen's width in percent of the display width; its height follows its shape."),
        number("Display", "bottom_x", "Custom: bottom screen left (%)", 32, 0, 100, "Used by the Custom layout. Where the bottom screen's left edge is, in percent of the display width."),
        number("Display", "bottom_y", "Custom: bottom screen top (%)", 50, 0, 100, "Used by the Custom layout. Where the bottom screen's top edge is, in percent of the display height."),
        number("Display", "bottom_size", "Custom: bottom screen width (%)", 36, 10, 100, "Used by the Custom layout. The bottom screen's width in percent of the display width; it is drawn over the top screen where they overlap."),
        flag("Display", "show_fps", "Show FPS", false, "Updates the in-game status overlay once a second."),
        flag("Display", "show_clock", "Show clock", true, "Show the device's local time during play."),
        flag("Display", "show_battery", "Show battery level", false, "Show battery percentage and charging status in the game HUD."),
        choice("Display", "stereo", "Stereoscopic 3D", "off", "off|anaglyph|side_by_side|half_side_by_side|interlaced", "Requires a game that draws both eyes. Anaglyph uses red/cyan glasses."),
        number("Display", "slider_3d", "3D depth", 0f, 0, 1, "The emulated console's 3D slider; leave at zero for a flat picture."),
        flag("Display", "stereo_swap", "Swap 3D eyes", false, "Exchange left and right eye images."),
        number("Performance", "speed_limit", "Game speed limit (%)", 100, 0, 400, "100% runs at the game's intended speed. Higher values allow faster emulation; 0 removes the limit. Actual speed depends on the device and game."),
        number("Performance", "fast_forward_speed", "Fast-forward speed (hold button, %)", 150, 0, 400, "Hold your mapped Fast-forward button for this speed. Release it to restore the normal speed setting. 0 is unlimited."),
        number("Performance", "frame_cap", "Frame rate cap", 60, 0, 240, "Limits pictures presented per second. Zero is unlimited. This does not speed up the game's clock."),
        flag("Advanced", "vsync_pacing", "Pace to display refresh (vsync)", true, "At normal speed and the 60 FPS cap, present on each display refresh for even frame times; fast-forward still presents freely. Turn off to present without waiting, as before. Takes effect immediately."),
        flag("Advanced", "request_wait_idle", "Service requests wait for the reply even when idle", false, "Off: a request to a system service is answered at once when no other game thread could run, so the core no longer waits on the GPU for every request. On brings back the old wait, to compare. Requires restart."),
        flag("Advanced", "short_vsync_queue", "Vsync: show frames sooner", false, "With vsync pacing, keep fewer finished frames queued for the display. On a custom Turnip driver the picture shows about 17 ms sooner; the system driver gains nothing and stutters slightly more. Takes effect immediately."),
        flag("Performance", "interpolate", "Frame interpolation", false, "Draws a picture in between for games that run at 30 fps, so motion looks like 60 at normal game speed. Use a Turnip driver: on the stock driver games can slow down. Adds a little input delay. Needs hardware rendering; off while GPU readback is forced or the top screen is on the second display. May show artifacts. Turning this on turns off Frame generation."),
        flag("Performance", "frame_generation", "Frame generation (Lossless Scaling)", false, "Experimental. Shows pictures made between the game's own, so a 30 fps game looks much smoother. Needs a Turnip driver and your own copy of Lossless Scaling, a paid app that is not included: import its Lossless.dll below. Adds input delay, and text and menus can smear. Top screen only. Turning this on turns off Frame interpolation."),
        number("Performance", "frame_generation_multiplier", "Pictures per game picture", 4, 2, 4, "4× runs the panel at 120 Hz. If Android holds the screen at 60 Hz, 4× switches itself to 2×, which stays at 60 Hz."),
        flag("Performance", "frame_generation_rest", "Frame generation: rest in 60 FPS scenes", true, "Where the game itself draws 60 pictures a second (titles, intros, some menus), show those and make none in between. Such scenes otherwise run slow at 4×. Requires restart."),
        flag("Advanced", "frame_generation_prebuild", "Frame generation: prepare while the game loads", true, "Build frame generation before the game's first picture, so the game starts a moment later instead of stalling for about half a second in its intro. Off builds it at the first picture. Requires restart."),
        number("Performance", "frame_generation_flow", "Motion search size", 100, 25, 100, "Smaller costs the GPU less and follows motion less closely."),
        flag("Performance", "warm_before_start", "Finish shader warm-up before the game starts", false, "Hold the game's first frame (up to 30 s) until the remembered vertex programs and GPU pipelines are ready, so the intro and first battle don't stutter. The game starts later. Needs the two warm-up switches under Advanced. Requires restart."),
        flag("Advanced", "warm_vertex_programs", "Warm up vertex programs at launch", true, "Remember the CPU vertex programs this game used and compile them in the background when it starts, so attacks and cutscenes seen before don't stutter. Turn off only to compare. Requires restart."),
        flag("Advanced", "warm_pipelines", "Warm up GPU pipelines at launch", true, "Remember the GPU pipelines this game used and create them in the background when it starts. Turn off only to compare. Requires restart."),
        flag("Performance", "custom_driver", "Use selected custom Vulkan driver", false, "Requires an imported ARM64 Android Vulkan driver and packaged native driver support. Restart after changing. Driver compatibility depends on your GPU."),
        choice("Controls", "button_mapping", "Face button layout", "nintendo", "nintendo|xbox", "Choose Nintendo positions or Xbox button labels."),
        choice("Controls", "dpad_mode", "D-pad mode", "dpad", "dpad|circle_pad", "What the D-pad drives: the 3DS D-pad, or the Circle Pad at full tilt (for games that only read the stick)."),
        choice("Controls", "left_stick", "Left stick", "circle_pad", "circle_pad|dpad", "Map the physical left stick to the Circle Pad or D-pad."),
        choice("Controls", "right_stick", "Right stick", "c_stick", "c_stick|cursor", "Use the C-stick or move a cursor on the bottom screen."),
        number("Controls", "deadzone", "Stick dead zone", 0.15f, 0, 0.9f, "Ignore small stick movement around the center."),
        number("Controls", "cursor_speed", "Touch cursor speed", 1f, 0.1f, 5, "Speed of the right-stick touch cursor."),
        flag("Advanced", "latch_short_presses", "Never miss a quick tap", true, "A button or touch pressed and released within one frame still reaches the game for that frame. Turn off only to compare. Requires restart."),
        flag("Controls", "touch_controls", "Show touch controls", false,"On-screen buttons and sticks. The unoccupied game surface still accepts bottom-screen touches."),
        flag("Controls", "touch_auto_hide", "Hide touch controls with a gamepad", true, "Automatically hide on-screen buttons and sticks while an Android gamepad or joystick is connected."),
        flag("Controls", "show_pause_button", "Show pause button", false, "An on-screen Pause button in the top-right corner. Back or the controller's menu button pauses either way."),
        flag("Motion", "motion_enabled", "Use device motion", true, "Use the handheld's accelerometer and gyroscope when available. Hold still briefly after resuming."),
        number("Motion", "gyro_sensitivity", "Gyroscope sensitivity", 1f, 0, 5, "Scales rotation input; does not change gravity."),
        flag("Motion", "gyro_invert_x", "Invert gyro pitch", false, "Reverse rotation around the X axis."),
        flag("Motion", "gyro_invert_y", "Invert gyro yaw", false, "Reverse rotation around the Y axis."),
        flag("Motion", "gyro_invert_z", "Invert gyro roll", false, "Reverse rotation around the Z axis."),
        flag("Motion", "stick_motion", "Use right stick for motion", false, "Use the right stick for tilt input."),
        number("Motion", "stick_motion_sensitivity", "Stick motion sensitivity", 1f, 0, 5, "Scales motion generated by the right stick."),
        flag("Motion", "stick_motion_gate", "Require motion button", true, "Hold the selected tilt button to use stick motion. Disable to use stick motion continuously."),
        choice("Motion", "tilt_button", "Stick-motion gate button", "l3", "always|l1|l2|r1|r2|l3|r3", "Used when Require motion button is enabled. A controller action bound to Motion gate can also activate it."),
        flag("Motion", "reverse_tilt_x", "Invert stick-motion horizontal tilt", false, "Reverse horizontal tilt from the right stick, independently of device gyroscope axes."),
        flag("Motion", "reverse_tilt_y", "Invert stick-motion vertical tilt", false, "Reverse vertical tilt from the right stick, independently of device gyroscope axes."),
        flag("Audio", "mute", "Mute game audio", false, "Silence audio without changing the saved volume."),
        number("Audio", "volume", "Game volume", 1f, 0, 1, "Volume within the device's media volume."),
        choice("Audio", "microphone", "Microphone", "off", "off|device", "Lets games that listen hear the handheld's microphone while they sample it. Android asks for permission the first time."),
        flag("Advanced", "audio_queue_managed", "Keep sound in step with the picture", true, "Hold about 125 ms of sound, adjust playback a fraction of a percent to stay there, and stretch the sound instead of cutting out when the game falls behind. Off restores the older queue, which drifts up to 250 ms behind. Requires restart."),
        flag("Audio", "low_latency_audio", "Low-latency sound output", false, "Ask Android for its fast audio path, which plays sound sooner after the game makes it. On the AYN Thor a system equalizer blocks that path, so this changes nothing there. Requires restart."),
        number("System", "region", "Console region", -1, -1, 6, "Automatic uses the game's own region."),
        number("System", "language", "Console language", 1, 0, 11, "Games only provide languages included in their release."),
        flag("System", "new_3ds", "Emulate New Nintendo 3DS", false, "Changes the emulated console model and extra controls. Requires a restart."),
        flag("Advanced", "hardware_renderer", "Hardware 3D renderer", true, "Use GPU rendering. Disable for the upstream software 3D renderer. Vulkan still presents the screens; HD textures, resolution scaling and interpolation require hardware rendering."),
        flag("Advanced", "aot", "Use compiled native game code", true, "Recommended. Turn off to use the interpreter for troubleshooting; it can be considerably slower."),
        flag("Advanced", "skip_idle_loops", "Skip idle loops", true, "Upstream optimization for loops waiting for an event."),
        choice("Advanced", "shader_mode", "Vertex shader processing", "auto", "auto|gpu|cpu", "Automatic uses the upstream supported path. GPU runs vertex shaders on the GPU; CPU processes vertices on the CPU. Primarily affects the hardware 3D renderer. Requires restart."),
        flag("Advanced", "safe_gpu_shaders", "Guard GPU vertex shaders on the system driver", true, "The stock Qualcomm driver crashes with GPU vertex shaders, so they fall back to Auto unless a custom driver is used. Turn off only to test. Requires restart."),
        choice("Advanced", "shader_execution", "GPU vertex shader execution", "compiled", "compiled|interpreted", "Choose translated GPU vertex shaders or the GPU shader interpreter. This is separate from CPU shader compilation and compiled native game code. Requires restart."),
        flag("Advanced", "cpu_shader_jit", "Compile CPU vertex shaders", true, "Use the CPU vertex shader compiler instead of its interpreter when the CPU vertex path is active. Does not change GPU shader execution or compiled native game code. Requires restart."),
        choice("Advanced", "shader_compilation", "Specialized shader compilation", "async", "async|wait", "Asynchronous compilation uses the upstream fallback while specialized GPU pipelines compile. Wait blocks until a specialized pipeline is ready and can cause stutter. Requires restart."),
        flag("Advanced", "generic_shaders", "Use generic shaders", false, "Use upstream generic GPU shaders instead of specialized pipelines. A compatibility option for the hardware 3D renderer; may reduce performance. Requires restart."),
        flag("Advanced", "shade_ahead", "Shade draws on other threads", true, "Shade upcoming draws on other CPU cores ahead of the one drawing (CPU vertex path). Turn off only to compare. Requires restart."),
        flag("Advanced", "kept_arrays", "Keep vertex arrays on the GPU", true, "Keep models' vertex data that stays the same in GPU memory across draws instead of copying it every time (hardware renderer). Turn off only to compare. Requires restart."),
        flag("Advanced", "depth_blits", "Use supported depth blits", true, "Allow the hardware renderer's depth blit path only when supported by the GPU. Disabling it uses the upstream fallback. Requires restart."),
        flag("Advanced", "float_depth", "Prefer floating-point depth", false, "Prefer the upstream floating-point depth format, with supported-format fallback. A hardware-renderer compatibility option. Requires restart."),
        flag("Advanced", "static_blend", "Use static blend state", false, "Disable the upstream dynamic blend optimization and use static pipeline blend state for driver troubleshooting. May increase pipeline compilation. Requires restart."),
        flag("Advanced", "fast_texture_decode", "Fast texture decoding", true, "Decode compressed textures block by block and skip HD-pack lookups that cannot match. Turn off only to compare. Requires restart."),
        flag("Advanced", "async_pack_lookup", "HD textures: look up pictures in the background", true, "Match new textures against the HD pack on a background thread; an HD picture may appear a frame later. Turn off only to compare. Requires restart."),
        flag("Advanced", "dump_textures", "Dump textures", false, "Saves each new texture the game uses as a PNG, for making texture packs. Uses storage and can slow the game. Requires restart."),
        flag("Advanced", "pooled_uploads", "HD textures: pooled upload memory", true, "Reuse GPU memory for HD texture pictures instead of allocating it per picture. Reduces hitches when a battle starts. Turn off only to compare. Requires restart."),
        flag("Advanced", "upload_size_budget", "HD textures: limit upload size per frame", true, "Upload at most a frame's budget of HD picture data; the original texture shows for a frame or two meanwhile. Turn off only to compare. Requires restart."),
        flag("Advanced", "threaded_picture_copy", "HD textures: copy pictures in the background", true, "Copy HD pictures into upload memory on background threads instead of the emulation thread. Turn off only to compare. Requires restart."),
        flag("Advanced", "gpu_readback", "GPU screen readback", false, "Troubleshooting: copy the GPU screens back before presenting instead of sharing GPU images. Can reduce performance."),
        flag("Advanced", "turnip_sysmem", "Turnip: render in system memory", false, "Custom Mesa/Turnip drivers only (TU_DEBUG=sysmem). Testing option for a black block in a screen corner; may cost performance. Requires restart."),
        // nightly only: SettingsDialog hides these and GameLaunch sends room_mode off in stable builds
        choice("Advanced", "room_mode", "Local wireless room", "off", "off|join|host", "Local wireless: join a room on another Zakuroishi or Zakuro, or host one. Both need the same game."),
        text("Advanced", "room_address", "Room address", "Join: the host's address, like 192.168.0.10:24873. Host: a port from 1024 up, or empty for 24873."),
        text("Advanced", "room_nickname", "Nickname", "The name others see. Empty is Player."),
        text("Advanced", "room_name", "Room name", "Host only: the name the room shows. Empty is \"<nickname>'s room\"."),
        text("Advanced", "room_password", "Room password", "Empty for none. Host and guests use the same one."),
    };
    /** The everyday keys on the first settings page; the rest are under All settings. */
    static final Set<String> SIMPLE = new LinkedHashSet<>(Arrays.asList("dual_display", "layout", "swap_screens", "show_fps", "show_battery",
        "speed_limit", "interpolate", "button_mapping", "right_stick", "motion_enabled", "volume", "language"));
    static final String[] PRESETS = {"Battery", "Balanced", "Quality"};
    // resolution, HD textures, frame_cap, interpolate, frame_generation. A preset is a one-shot edit of the draft; nothing records it.
    // ponytail: proposals, not yet measured on a device; tune once battery drain and frame times are measured on the Thor.
    static final int[][] PRESET_VALUES = {{1, 0, 30, 0, 0}, {2, 1, 60, 0, 0}, {3, 1, 60, 0, 0}};
    void preset(int which) {
        int[] v = PRESET_VALUES[which];
        resolution = v[0]; textures = v[1] == 1; values.put("frame_cap", v[2]); values.put("interpolate", v[3] == 1); values.put("frame_generation", v[4] == 1);
    }
    /** The preset these values match, or -1 for Custom. The texture switch counts only when the game has a pack. */
    int preset(boolean pack) {
        for (int i = 0; i < PRESET_VALUES.length; i++) {
            int[] v = PRESET_VALUES[i];
            if (resolution == v[0] && (!pack || textures == (v[1] == 1)) && values.get("frame_cap").equals(v[2])
                    && flag("interpolate") == (v[3] == 1) && flag("frame_generation") == (v[4] == 1)) return i;
        }
        return -1;
    }
    static final String[] BINDING_TARGETS = {"fast_forward","a","b","x","y","l","r","zl","zr","start","select","up","down","left","right","none","motion_gate","quick_save","quick_load","swap_screens","screenshot","pause_menu","cycle_layout",
        "circle_up","circle_down","circle_left","circle_right","c_up","c_down","c_left","c_right","turbo","blow","fast_forward_toggle"};
    final String id;
    String name;
    String driver = "";
    /** Highest rendering resolution, times the console's; settings.rs MAX_RESOLUTION clamps the launch extra to the same. */
    static final int MAX_RESOLUTION = 5;
    /** A stored resolution as one the app offers: 0 is 0.5×, else 1 to MAX_RESOLUTION, as settings.rs resolution() reads the extra. */
    static int resolution(int value) { return value == 0 ? 0 : Math.max(1, Math.min(MAX_RESOLUTION, value)); }
    /** How a resolution reads, 0 as 0.5×. */
    static String resolutionName(int value) { return value == 0 ? "0.5×" : value + "×"; }
    int resolution;
    boolean textures;
    final Map<String, Object> values = new LinkedHashMap<>();
    final Map<String, String> controllerBindings = new LinkedHashMap<>();
    final Set<String> enhancements = new LinkedHashSet<>();

    /**
     * Settings for all games, stored like a game under this pseudo ID. A game uses its own stored value, else this one, else
     * the declared initial; the same for resolution and the whole controller-bindings set. Name, texture switch, driver
     * (with custom_driver) and enhancements stay per game. No import exists for it, so it never shows as a game.
     */
    static final String DEFAULTS = "0000000000000000";
    static final String MIGRATED = "defaults_migrated";
    /** What a real game inherits; null for DEFAULTS, which inherits the declared initials. */
    private GameSettings base;
    private GameSettings(String id) { this.id = id; }
    Object inherited(Setting setting) { return base == null || setting.key.equals("custom_driver") ? setting.initial : base.values.get(setting.key); }
    int inheritedResolution() { return base == null ? 1 : base.resolution; }
    Map<String, String> inheritedBindings() { return base == null ? Collections.emptyMap() : base.controllerBindings; }
    /** True when a real game overrides the inherited value; DEFAULTS never counts as changed. */
    boolean changed(Setting setting) { return base != null && !setting.normalize(values.get(setting.key)).equals(inherited(setting)); }
    boolean changedResolution() { return base != null && resolution != base.resolution; }
    boolean changedBindings() { return base != null && !controllerBindings.equals(base.controllerBindings); }
    /** Drops this game's overrides in the draft; its driver choice stays. */
    void useDefaults() {
        for (Setting setting : ALL) if (!setting.key.equals("custom_driver")) values.put(setting.key, inherited(setting));
        resolution = inheritedResolution(); controllerBindings.clear(); controllerBindings.putAll(inheritedBindings());
    }
    static GameSettings from(Map<String, ?> prefs, String id) {
        if (id == null || !id.matches("[0-9A-Fa-f]{16}")) throw new IllegalArgumentException("Invalid game ID");
        GameSettings settings = new GameSettings(id);
        if (!id.equals(DEFAULTS)) settings.base = from(prefs, DEFAULTS);
        settings.name = prefs.get(id + ".name") instanceof String ? (String) prefs.get(id + ".name") : "";
        Object selectedDriver = prefs.get(id + ".driver");
        if (selectedDriver instanceof String && ((String)selectedDriver).matches("[0-9a-fA-F-]{36}")) settings.driver = (String)selectedDriver;
        Object scale = prefs.get(id + ".resolution");
        settings.resolution = scale instanceof Integer ? resolution((Integer) scale) : settings.inheritedResolution();
        Object texture = prefs.get(id + ".textures"); settings.textures = !(texture instanceof Boolean) || (Boolean) texture;
        for (Setting setting : ALL) {
            Object own = prefs.get(id + ".advanced." + setting.key);
            settings.values.put(setting.key, own == null ? settings.inherited(setting) : setting.normalize(own));
        }
        Object enabled = prefs.get(id + ".advanced.enhancements");
        if (enabled instanceof Set<?>) for (Object value : (Set<?>) enabled)
            if (value instanceof String && !((String) value).isEmpty() && ((String) value).length() <= 120 && settings.enhancements.size() < 32)
                settings.enhancements.add((String) value);
        Object bindings = prefs.get(id + ".advanced.controller_bindings");
        if (!(bindings instanceof Set<?>)) settings.controllerBindings.putAll(settings.inheritedBindings());
        else for (Object item : (Set<?>) bindings) {
            if (!(item instanceof String)) continue;
            String[] parts = ((String)item).split("=", 2);
            if (parts.length == 2 && parts[0].matches("[0-9]{1,4}") && Integer.parseInt(parts[0]) <= 1024 && Arrays.asList(BINDING_TARGETS).contains(parts[1]))
                settings.controllerBindings.put(parts[0],parts[1]);
        }
        return settings;
    }
    /**
     * Keys the one-time migration removes: before defaults existed every save wrote every value, so a stored value equal to
     * its initial (or an empty bindings set) is not a choice and must not hide the defaults. Nothing changes at that moment.
     */
    static List<String> stale(Map<String, ?> prefs) {
        List<String> keys = new ArrayList<>();
        for (Map.Entry<String, ?> entry : prefs.entrySet()) {
            String key = entry.getKey(); Object value = entry.getValue();
            if (key.length() < 18 || !key.substring(0, 16).matches("[0-9A-Fa-f]{16}") || key.startsWith(DEFAULTS)) continue;
            String rest = key.substring(16);
            // A stored resolution stays: 1× may be a choice (battery), and following All games would silently make an old game heavier.
            if (rest.equals(".advanced.controller_bindings") && value instanceof Set<?> && ((Set<?>) value).isEmpty()) keys.add(key);
            else for (Setting setting : ALL)
                if (rest.equals(".advanced." + setting.key) && value != null && setting.normalize(value).equals(setting.initial)) keys.add(key);
        }
        return keys;
    }
    static void migrate(SharedPreferences prefs) {
        Map<String, ?> all = prefs.getAll();
        if (Boolean.TRUE.equals(all.get(MIGRATED))) return;
        SharedPreferences.Editor edit = prefs.edit();
        for (String key : stale(all)) edit.remove(key);
        edit.putBoolean(MIGRATED, true).commit(); // a failed commit only means it runs again next time
    }
    @SuppressWarnings("deprecation")
    static SharedPreferences preferences(Context context) {
        // Launcher and NativeActivity use separate processes, and only the foreground UI edits settings.
        return context.getSharedPreferences("games", Context.MODE_MULTI_PROCESS);
    }
    static GameSettings load(Context context, String id) {
        SharedPreferences prefs = preferences(context); migrate(prefs); return from(prefs.getAll(), id);
    }
    GameSettings copy() {
        GameSettings result = new GameSettings(id); result.base = base; result.driver = driver; result.name = name; result.resolution = resolution; result.textures = textures;
        result.controllerBindings.putAll(controllerBindings); result.values.putAll(values); result.enhancements.addAll(enhancements); return result;
    }
    boolean flag(String key) { return Boolean.TRUE.equals(values.get(key)); }
    float number(String key) { return ((Number) values.get(key)).floatValue(); }
    void save(Context context) {
        SharedPreferences.Editor edit = preferences(context).edit();
        edit.putString(id + ".name", name.trim()).putBoolean(id + ".textures", textures);
        edit.putString(id + ".driver", driver);
        // Only what differs from the inherited value is stored, so later changes to the defaults still reach this game.
        if (resolution == inheritedResolution()) edit.remove(id + ".resolution"); else edit.putInt(id + ".resolution", resolution);
        for (Setting setting : ALL) {
            String key = id + ".advanced." + setting.key; Object value = setting.normalize(values.get(setting.key));
            if (value.equals(inherited(setting))) edit.remove(key);
            else if (value instanceof Boolean) edit.putBoolean(key, (Boolean) value);
            else if (value instanceof Integer) edit.putInt(key, (Integer) value);
            else if (value instanceof Float) edit.putFloat(key, (Float) value);
            else edit.putString(key, (String) value);
        }
        Set<String> bindings = new HashSet<>();
        for (Map.Entry<String,String> binding : controllerBindings.entrySet()) bindings.add(binding.getKey() + "=" + binding.getValue());
        if (controllerBindings.equals(inheritedBindings())) edit.remove(id + ".advanced.controller_bindings");
        else edit.putStringSet(id + ".advanced.controller_bindings", bindings);
        edit.putStringSet(id + ".advanced.enhancements", new HashSet<>(enhancements));
        // Complete before handing control to the separate game process or restarting its runtime.
        if (!edit.commit()) throw new IllegalStateException("Could not save game settings");
    }
    static boolean hasTextures(File version, String id) {
        return version != null && new File(version, "data/mods/" + id + "/textures").isDirectory();
    }
    void apply(Intent intent, File version) {
        intent.putExtra("game_id", id); intent.putExtra("game_name", name.isEmpty() && version != null ? GameMetadata.name(version, id) : name);
        intent.putExtra("resolution", resolution); intent.putExtra("texture_packs", textures && hasTextures(version, id));
        intent.removeExtra("driver_dir"); intent.removeExtra("driver_name");
        if (flag("custom_driver")) {
            File folder = new File(new File(version.getParentFile().getParentFile(),"drivers"),driver);
            try {
                if (driver.isEmpty() || !folder.isDirectory()) throw new java.io.IOException("Choose an imported Vulkan driver in Performance settings first.");
                String library = driverLibrary(folder);
                intent.putExtra("driver_dir",folder.getCanonicalPath()); intent.putExtra("driver_name",library);
            } catch (java.io.IOException | org.json.JSONException e) { throw new IllegalStateException("Custom Vulkan driver unavailable: " + e.getMessage(),e); }
        }
        intent.putExtra("advanced", json(hasNativeCode(version)));
    }
    /** "#RRGGBB" as {r, g, b}; anything else (also a short or signed form) is black, like the native side. */
    static int[] hexRgb(String hex) {
        if (hex == null || !hex.matches("#[0-9a-fA-F]{6}")) return new int[]{0, 0, 0};
        return new int[]{Integer.parseInt(hex.substring(1, 3), 16), Integer.parseInt(hex.substring(3, 5), 16), Integer.parseInt(hex.substring(5, 7), 16)};
    }
    static String rgbHex(int r, int g, int b) {
        return String.format(Locale.ROOT, "#%02X%02X%02X", Math.max(0, Math.min(255, r)), Math.max(0, Math.min(255, g)), Math.max(0, Math.min(255, b)));
    }
    /** Whether a setting's row shows: one that only matters under another choice hides without losing its value. */
    static boolean visible(String key, Map<String, Object> values) {
        switch (key) {
            case "top_x": case "top_y": case "top_size": case "bottom_x": case "bottom_y": case "bottom_size": return "custom".equals(values.get("layout"));
            case "background_hex": return "custom".equals(values.get("background"));
            case "custom_shader": return "custom".equals(values.get("picture_effect"));
            case "effect_strength": return !"none".equals(values.get("picture_effect"));
            default: return true;
        }
    }
    /** A ROM-only import has no title.so; such a game runs in the interpreter whatever the aot switch says. */
    static boolean hasNativeCode(File version) { return version != null && new File(version, "code/title.so").isFile(); }
    static String driverLibrary(File folder) throws java.io.IOException, org.json.JSONException {
        File metadata = new File(folder,"meta.json");
        if (!metadata.isFile() || metadata.length() > 65536) throw new java.io.IOException("Driver meta.json is missing or too large");
        org.json.JSONObject meta = new org.json.JSONObject(new String(java.nio.file.Files.readAllBytes(metadata.toPath()),java.nio.charset.StandardCharsets.UTF_8));
        String library=meta.getString("libraryName");
        int minimum=meta.has("minApi") ? meta.getInt("minApi") : meta.has("minApiVersion") ? meta.getInt("minApiVersion") : 0;
        int schema=meta.has("schemaVersion") ? meta.getInt("schemaVersion") : 1;
        validateDriverMetadata(library,minimum,schema,android.os.Build.VERSION.SDK_INT);
        if (!new File(folder,library).isFile()) throw new java.io.IOException("Driver libraryName must name a bundled .so file");
        return library;
    }
    static void validateDriverMetadata(String library, int minimum, int schema, int deviceApi) throws java.io.IOException {
        if (library == null || !library.matches("[A-Za-z0-9_.-]+\\.so")) throw new java.io.IOException("Driver libraryName must be a .so basename using letters, digits, dot, underscore or hyphen");
        if (minimum < 0 || minimum > deviceApi) throw new java.io.IOException("Driver requires Android API " + minimum + "; this device uses API " + deviceApi);
        if (schema != 1) throw new java.io.IOException("Unsupported driver metadata schemaVersion " + schema + "; expected 1");
    }
    String json() { return json(true); }
    String json(boolean nativeCode) {
        StringBuilder out = new StringBuilder("{");
        for (Setting setting : ALL) {
            if (out.length() > 1) out.append(',');
            quote(out, setting.key); out.append(':'); Object value = setting.normalize(values.get(setting.key));
            if (!nativeCode && setting.key.equals("aot")) value = false;
            if (value instanceof String) quote(out, (String) value); else out.append(value);
        }
        out.append(",\"controller_bindings\":{"); boolean bindingFirst = true;
        for (Map.Entry<String,String> binding : controllerBindings.entrySet()) {
            if (!bindingFirst) out.append(','); bindingFirst = false;
            quote(out,binding.getKey()); out.append(':'); quote(out,binding.getValue());
        }
        out.append("},\"enhancements\":["); boolean first = true;
        for (String enhancement : enhancements) {
            if (!first) out.append(','); first = false; quote(out, enhancement);
        }
        return out.append("]}").toString();
    }
    private static void quote(StringBuilder out, String text) {
        out.append('"');
        for (int i = 0; i < text.length(); i++) {
            char c = text.charAt(i);
            if (c == '"' || c == '\\') out.append('\\').append(c);
            else if (c < 32 || Character.isSurrogate(c)) out.append(String.format(Locale.ROOT, "\\u%04x", (int) c));
            else out.append(c);
        }
        out.append('"');
    }
}
