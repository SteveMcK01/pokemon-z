# Pokémon Z (Pokémon X & Pokémon Y Native Android Port) — Master Technical Plan & Roadmap

## 1. Core Architecture & Upstream Strategy
- **Project Identity & Workspace:** Native Android *Pokémon X* & *Pokémon Y* port named **Pokémon Z** (GitHub repo `SteveMcK01/pokemon-z`, local workspace `/home/SteveMcK01/pokemon-z`, Android app display name `Pokémon Z`, Android package `io.github.stevemck01.pokemonz`).
- **Engine & Android Base (True Native `arm64-v8a`, NO JIT Emulator):** Built on a fork of [`Sekyleky/Zakuroishi`](https://github.com/Sekyleky/Zakuroishi) (MIT) — Rust + Vulkan 1.3 ahead-of-time 3DS runtime featuring HD texture packs (up to 3×), frame generation, foldable/dual-screen layout support, and direct `arm64-v8a` APK packaging (`aapt2`/`javac`/`d8`/`zipalign -P 16`/`apksigner`). Executes the recompiled native ARM64 game library (`title.so`) directly on Android `arm64-v8a` (optimized for Samsung Galaxy Z Fold & modern Android phones). Do not run or suggest desktop builds unless explicitly requested.
- **On-Device ROM Recompiler (`whovian64/pocket-native`):** Ports the phone-side ROM builder (`android/src/builder.rs` + `Builder.java`) from [`whovian64/pocket-native`](https://github.com/whovian64/pocket-native) (MIT) into our `Zakuroishi` fork so players select a decrypted `.3ds`/`.cci` *Pokémon X* (`0004000000055D00`) or *Pokémon Y* (`0004000000055E00`) ROM and compile `title.so` directly on-device (no PC build step required).
- **Critical Upstream ABI Compatibility Rule:** Code generation targets `Zakuroishi`'s exact pinned [`fearkov/3dsrecomp`](https://github.com/fearkov/3dsrecomp) commit (`730fbac3b104a904d1a3d2faab8b3c903fad7a09` — upstream standard ABI 8 / Generation 6, `OLDEST_ABI = 4`, strictly omitting Pocket Native's `-DRECOMP_FASTMEM` and custom fastmem ABI flags). Packages LLVM 18.1.8's single multi-call binary as `lib/arm64-v8a/libzakuro_llvm.so` (`extractNativeLibs="true"`) with dual-mode execution: direct `CommandExt::arg0("clang"/"ld.lld")` execution on Samsung One UI (Android 14–16), with automatic `/system/bin/linker64` symlink fallback if direct execution is restricted.
- **X/Y Formats & Symbol Reference (`CyrixJD115/PokeXYZ-RDComp`):** Leverages [`CyrixJD115/PokeXYZ-RDComp`](https://github.com/CyrixJD115/PokeXYZ-RDComp) (MIT, Rust `xy-*` GARC/archive/gfx/script/battle crates and Ghidra symbol offsets) for Kalos asset/data parsing, live RomFS/GARC patching, and native ARM64 CRO function hooks across `DllTitle.cro`, `DllStartMenu.cro`, `DllBattle.cro`, `DllField.cro`, `DllStrInput.cro`, `DllLangSelect.cro`, `DllIntro.cro`, `DllPoke3Select.cro`, `DllWazaOboe.cro`, `DllWazaOmoidashi.cro`, `DllBattlePartySelect.cro`, `DllHologramMail.cro`, and `DllPromotion.cro`.
- **BYOD & Legal Boundary:** Never commit ROMs, keys, `title.so`, prebuilt LLVM binaries, or extracted game assets. Clean user-supplied decrypted *Pokémon X* / *Pokémon Y* ROMs are validated and compiled locally on the device.
- **Gen 5 Feature & UX Parity Baseline (`pokebw-galaxyfold8-ls`):** Matches *Pokémon Grayscale*'s feature parity, Gen 1 Kanto Pokédex shell styling, virtual controller ergonomics, top-right 3-screen PiP HUD, Companion Suite, and QoL scope (`BW_PORT_PLAN.md` & `AGENTS.md`), while styling all internal companion/PiP/lookup/map/menu screens to fit **Pokémon X/Y's native Gen 6 UI**.

---

## 2. Phased Feature Roadmap (Status as of 2026-12-14)

### Phase 0: Foundation, On-Device Builder & Android CI (Completed)
1. **Fork & Repository Bootstrap:** Fork `Sekyleky/Zakuroishi` to `SteveMcK01/pokemon-z` (`android-handheld`), rebrand package/authorities (`io.github.stevemck01.pokemonz`, `Pokémon Z`) for side-by-side install, and establish `AGENTS.md`, `XY_PORT_PLAN.md`, and `README.md`.
2. **Signed Rolling Android `arm64-v8a` CI:** Configured `.github/workflows/build_android.yml` on `ubuntu-24.04` for signed `arm64-v8a` APKs (`VERSION_CODE=$((9300000 + RUN_NUMBER))`, rolling prerelease publishing, Rust/Java tests).
3. **On-Device ROM Builder Port:** `crates/zakuro-android/src/builder.rs` + `Builder.java` compiling against `fearkov/3dsrecomp` (`730fbac3`) without `-DRECOMP_FASTMEM`, bundling LLVM 18.1.8 (`libzakuro_llvm.so`) and freestanding headers (`assets/llvm-include/`).
4. **Native Vulkan 1.3 Boot & Crash Log Exporter:** Verified both *Pokémon X* (`0004000000055D00`) and *Pokémon Y* (`0004000000055E00`), plus `crash.rs` per-thread `sigaltstack` signal capture and `Diagnostics.java` export.

### Phase 1A: Virtual Controller, Hardware Themes, PKForge Save Sync & Fast-Forward (Completed)
1. **Virtual 3DS Touch Controller, Custom Gemini HUD Icons & Dynamic Insets (`touch_controls.rs` + `bridge.rs` + `runtime.rs`):**
   - Non-overlapping 45° mitered D-pad / Circle Pad, Poké Ball split-ring `A`/`B`/`X`/`Y`, custom Gemini HUD right-rail & bottom `L`/`SELECT`/`START`/`R` pills (`HUD_RAIL_TEXTURE_ID`, `HUD_BOTTOM_TEXTURE_ID`), conditional fallback lower-DS toggle (only shown when a fallback raw 3DS lower screen appears), multi-touch stylus input, scale/opacity sliders, and `DisplayCutout` avoidance.
2. **Standalone First-Time Setup, Game Main Menu & Translucent Settings UI (`PokeZConfig.java`, `Game.java`):**
   - Replaced legacy swipe-from-left pause menu and redundant dual-screen toggles with Screen 21 First-Time Setup, Screen 09 Main Menu (full-bleed uploaded splash art + Continue / New Game / Mystery Gift / Options / Settings), Screen 22 translucent Game Settings overlay from the overworld top-right cog, and Screen 26 Gameplay / QoL Companion tab.
3. **Custom External Save Folder, PKForge Sync, Atomic Backups & `title.so` Export (`SaveManager.java`):**
   - Stores raw decrypted `415,232`-byte (`0x65600`) Gen 6 `main` saves with two-way SAF sync, 3 atomic backup slots, persistent JSON settings, and `Export built title.so…`.
4. **Fast-Forward (`2×`/`3×`/`4×`/`Max`) (`zakuro-core/src/lib.rs` + `runtime.rs`):**
   - Live speed-up toggle (`FF` HUD pill + Settings) with real-time wall-clock DSP cadence decoupling (`set_dsp_realtime_pacing` at ~4,888.78 µs per 160-sample DSP frame / 32,728 Hz) so music & sound effects keep true 1× tempo and pitch during accelerated emulation.
5. **Smart One-Screen Mode & Aspect-Adaptive Full-Screen 3D (`one_screen.rs` + `runtime.rs`):**
   - Default `one_screen_mode = true`, `full_screen_3d = true` with `CameraAspectPatcher` matching landscape/foldable displays cleanly and state-driven screen presentation across overworld, combat, and facility screens.

### Phase 1B: Battle Auto-Hide & Core Gameplay QoL (Completed)
1. **Controller Battle Auto-Hide (Completed):** Auto-hides D-pad/Circle Pad/face buttons during `DllBattle` scenes while preserving `touch_visible` on disk.
2. **Core Gameplay QoL (`garc.rs`, `pokexy_qol.rs`, `pokexy_patches.rs`, `pokexy_save.rs`, `pokexy_live.rs`, `zakuro-fs` — Completed):**
   - Trade Evolution Fixes (`a/2/1/5`), Live Clock Override (`System::set_clock_override`), Gotta Catch 'Em All! version-exclusive/starter/fossil/legendary + 52 Friend Safari-exclusive encounters (`a/0/1/2`), offline Mega Stone claiming (live RAM + `SAV6XY`) & Friend Safari slot unlock (`SAV6XY` Block 45), Hard Badge Level Caps (live `Misc6XY` badge caps + `.text` EXP gating + PK6 clamping), Shiny Odds Multiplier (`2×..Always`) & Shiny Lock Removal, No Random Encounters, and Always-Bite Fishing (`DllField.cro` `EventFishing` hook).

### Phase 2: Kalos Companion Suite, Top-Right PiP HUD & Persistent Battle Deck (Completed)
1. **Gen 1 Kanto Pokédex Companion Shell (`PokeZCompanion.java`, `pokexy_dex.rs`, `pokexy_types.rs`, `pokexy_live.rs`, `pokexy_save.rs`):**
   - 4-tab layout (**Map**, **Radar**, **Pokédex** [full National Pokédex + stats hex + evolution + spawn rates], **Gameplay / QoL**), Gen 6 18-type + defensive-ability effectiveness engine, live RAM + `SAV6XY` inspection, and PKForge-safe PC Box / Bag auto-sorting.
2. **Top-Right 3-Tab PiP HUD & Persistent Gen 6 Battle Deck (`PokeZHudOverlay.java`, `Game.java`):**
   - **Top-Right PiP Suite (Screens 17–20):** Compact collapsible widget with **Mini-Map**, **Route Radar**, and **Day Care / Eggs** tabs plus collapsed pill state (auto-hides during battle, Continue boot black-screen, or dialogs).
   - **Persistent Battle Deck (Screen 03):** Full-screen native combat view with type-colored Move cards (`PHY`/`SPC`/`STA`, live effectiveness badges, PP), `[MEGA]` toggle, enemy caught/type/Hard Cap badges, and Poké Ball Quick-Throw carousel.

### Phase 3: Native CRO Function Hooks, Kalos Cartography Map & Shortcuts (Completed & Expanded)
1. **Quick / Auto-Renew Repel Helper & Live Zukan/Poké Ball Strip (Completed):** Live `ITEMS_POUCH_ADDR` + `ENCOUNT_REPEL_STEPS_ADDR` + `ZUKAN_PTR_ADDR` tracker with expired Repel toast/banner and Auto-Renew support.
2. **Portable PC Box Storage & Sorter (Screen 10 — Completed):** 60/40 PC Box Storage (`pokexy_pc.rs`) with live 3D sprite preview, Party dock tap-to-preview, Box rename via Screen 32 IME, and live **Sort Box / Sort Entire PC**.
3. **HM Freedom & Fly Anywhere + Town Map Y-Shortcut (Completed):** `CanUseFlyAnywhere` hook, 9-move field drawer with Slot-4 PK6 borrow & auto-restore, plus direct Town Map Y trigger via `ItemInfo6.SelectItems`.
4. **46 Native CRO Function Hooks (`hook_input_tracker.md` — 46/46 Implemented, 21/46 Device-Tested, Scenario-Verified Popups Enabled):**
   - `DllTitle.cro` & `DllStartMenu.cro`: Skip title movie/splash, Auto-Continue straight to Overworld, Direct New Game, Direct Mystery Gift.
   - `DllBattle.cro`: Direct Battle Move (Single, Mega, Multi-target), Poké Ball Quick-Throw + `BagSave::SubItem`, In-Battle Bag Item + `BagSave::SubItem`, Voluntary/Forced/Shift Party Switch, Shift Yes/No, Move Learn & Give Up Move Yes/No, Direct Battle Run.
   - `DllField.cro`: Direct PSS / Pokémon-Amie / Super Training Hub tab switches (`RequestChangeTab`), direct PSS Menu / O-Powers / Holo Caster (plus `cecd:u` offline StreetPass box fix) / PSS Profile (with fullscreen banner) / PSS Settings, Direct Save (`EventReport`), all X-Menu entries (`40..45`), Super Training Regimens & Summary, and Photo Spots `app::camera3d` state telemetry.
   - `DllStrInput.cro`, `DllLangSelect.cro`, `DllIntro.cro`, `DllPoke3Select.cro`, `DllWazaOboe.cro`, `DllWazaOmoidashi.cro`, `DllBattlePartySelect.cro`, `DllHologramMail.cro`, `DllPromotion.cro`: Direct handlers and live layout telemetry covering Screens 14, 29–32, 38–40, 43–48.
   - **Scenario-Verified Toast Filtering (`pokexy_hook_verify.rs`):** All 21 tested hooks and generic `[MACRO]` banners are silenced; the 25 untested hooks emit `"✓ HOOK VERIFIED — Tick off: <Exact Tracker Name>"` (or timeout/fallback diagnostics) only after observing the expected live state transition.
5. **Kalos Cartography Overhead Map (`pokexy_map.rs`, `PokeZMapView.java` — Upgraded):**
   - Upgraded with Gemini pixel-art terrain, building, & prop atlases, **BCH Material-to-Tile Rasterizer** (`GR sub[1]`), **3 Gemini interior floor/prop sheets**, **GR sub[3] BM + `a/0/2/4` BCH Footprint & Orientation Accuracy** (`MapPoint` `fx`/`fy`/`rot`/`w`/`h`, `(px - 9.0) / 18.0` tile centers, border BFS before BCH rasterization for town walls/hedges/fences, curb bleed & `matome`/door/ceiling exclusion, tile-25 Poké Center Healing/Mart Counter cluster detection, and upright 3/4 furniture rendering with left/right chair mirroring).

### Phase 4: Custom Player Outfits & 3D Living Overworld (Completed — Kalos Poké Ride Dropped)
1. **Kalos Wardrobe Studio, Boutique Unlocker, 3D Grayscale Custom Boy, Upgraded 3D Skateboard w/ Riding & Pushing Animations (`patch_player_skateboard_motions` + `stabilize_vehicle_skateboard_motions`), HD No Outlines & Turbo Movement (Completed — Phase 4A; `"Give Skateboard Now (Test Cheat)"` retained in Wardrobe dialog for testing).**
2. **3D Following Pokémon (`pokexy_follower.rs`, `pokexy_bch.rs`, `pokexy_anim.rs`, `pokexy_sm_anim.rs` — Completed — Phase 4B):** Renders all 721 Gen 1–6 Pokémon along a terrain-aware trail with optional Sun/Moon / USUM Walk/Run animations, cleanly gated to Overworld scenes only (hidden in Boutique/Shop/menus).
3. **Roaming 3D Overworld Wild Pokémon & Grass/Flower Rustle Burst (`pokexy_wild.rs` — Completed — Phase 4C):** Terrain-matched roaming wild spawns, procedural 3D grass-blade & flower-petal `GrassRustleBurst` footstep effects, live Shiny Odds sync, `DllField.cro` collision encounter trigger, and live `ZO` encounter sync.
4. *(Kalos Poké Ride was dropped per project scope decision.)*

### Phase 5: Master UI Specification (51/51 Screens) & Visual Polish (Completed)
1. **All 51/51 Master Spec Screens Implemented (Sheets 1–9):**
   - **Sheet 1 (01–06):** Overworld HUD, Side X-Menu (PSS below Save, wide Wardrobe pill), Persistent Battle Deck, Pokémon Party, 3D Pokémon Summary w/ Nature Radar & Ribbons, Progression-Gated Kalos Pokédex.
   - **Sheet 2 (07–12):** Bag & Inventory (3-column + full empty slot grid), Trainer Card/Save/Options (toggleable custom portrait + Restart/Quit), Title Screen & Load Menu, PC Box Storage, Leather-themed Poké Mart Sell Item, Boutique Wardrobe & Fitting Mirror.
   - **Sheet 3 (13–16B):** Offline PSS (`2×2` O-Powers / Holo Caster / Battle Institute / PR Videos) / Amie / Super Training Hub & Arena with curved visor borders, Battle Maison Registration, Egg Hatching overlay, Evolution In-Progress & Complete.
   - **Sheet 4 (17–20):** Top-Right Overworld PiP Suite (Mini-Map, Route Radar, Day Care / Eggs, Collapsed).
   - **Sheet 5 (21–26):** First-Time Setup & ROM Import, Game Settings Overlay, Kalos Companion Shell (Map, Radar, National Pokédex, Gameplay/QoL).
   - **Sheet 6 (27–32):** Pokédex Entry Summary, Town Map & Fly, New Game Language Select, Appearance Select, Starter Selection, Android IME Naming Keyboard.
   - **Sheet 7 (33–38):** Battle Switch Prompt, In-Battle Party (with open Poké Ball empty slots), In-Battle Bag, Catch & Nickname Overlay, Move Learn Prompt, 5-Move Replacement.
   - **Sheet 8 (39–44):** Move Relearner, Move Deleter, Berry Fields, Juice Shoppe, Holo Caster Live Playback & Message Archive.
   - **Sheet 9 (45–50):** Photo Spots Viewfinder & Review, PR Video Studio Timeline & Asset Editor, Coiffure Clips Hairstyle & Color Swatches.
2. **UI Polish Passes (Phases 1–3 Completed):** Nunito typography & Gen 6 specular chrome design system, 24 Gemini UI icons, Kanto Pokédex Companion bezel, curved Sheet 3 visors, Battle full-width arena framing, and custom Overworld HUD icons.

---

### Phase 6: Remaining Bugs, Deferred Features, Polish & QA (Open)

#### 6A. Resolved Bugfixes
1. **Fast-Forward Audio Tempo/Pitch Fix (`crates/zakuro-core/src/lib.rs`, `crates/zakuro-android/src/runtime.rs` — Fixed):**
   - Decoupled Teak DSP sample advancing & semaphore interrupts from accelerated CPU cycle counts via `System::set_dsp_realtime_pacing(effective_speed != 100)`, driving DSP strictly at 160 samples / 32,728 Hz wall-clock cadence and streaming every generated buffer directly into `Audio::push`.

#### 6B. Deferred Gameplay & Overworld Features (Completed — Kalos Poké Ride Dropped)
2. **Always-Bite Fishing (`pokexy_config.rs`, `PokeZConfig.java`, `PokeZCompanion.java`, `pokexy_patches.rs` — Completed):** Toggleable `always_bite_fishing` patch in `DllField.cro` (`0x3A00_0002` -> `0xEA00_0002`).
3. **Gotta Catch 'Em All! Mega Stones & Friend Safari (`pokexy_qol.rs`, `pokexy_save.rs`, `pokexy_live.rs`, `companion_jni.rs`, `PokeZCompanion.java` — Completed):** 52 Friend Safari exclusives seeded into Kalos encounter tables (`a/0/1/2`), offline Mega Stone claiming (live RAM + `SAV6XY`), and Friend Safari slot unlock (`SAV6XY` Block 45).
4. **Wild Overworld Pokémon Grass & Flower Rustle Effect (`pokexy_wild.rs` — Completed):** Procedural 3D grass-blade & flower-petal `GrassRustleBurst` particles (`shadow_radius: 0.0`) emitted by walking wild Pokémon.
5. **Skateboard Polish, Riding/Pushing Animations & Test Button (`pokexy_bch.rs`, `PokeZFashionDialog.java` — Completed):** Detailed concave tapered popsicle deck, 6-sided urethane wheels, detailed 4-quadrant grip/maple/truck/hub atlas, `patch_player_skateboard_motions` (cloning & lifting native push/cruise/carve slots onto the deck + flat vehicle stabilization), and `"Give Skateboard Now (Test Cheat)"` retained in `PokeZFashionDialog.java` for testing.

#### 6C. On-Device Verification & Visual QA
6. **Verify Remaining 25/46 Native CRO Hooks (`hook_input_tracker.md` — Scenario-Verified Popups Active):**
   - `pokexy_hook_verify.rs` silences all 21 already-tested hooks and emits `"✓ HOOK VERIFIED — Tick off: <Exact Name>"` as each of the remaining 25 passes live verification on device:
   - **Boot:** Direct Mystery Gift Launch (`DllStartMenu`).
   - **Battle (`DllBattle`):** Move + Mega Evolution, Multi-Battle Move Target, In-Battle Bag Item, Voluntary Party Switch, Forced Switch on KO, Shift Switch & Cancel, Shift Battle Yes/No Prompt, Move Learn Yes/No + Live Pending Move ID, Give Up Learning Move Yes/No.
   - **Field (`DllField`):** Direct Super Training Regimens (`ui_act=58`), Direct Super Training Party/Summary (`ui_act=80`).
   - **Naming Keyboard (`DllStrInput`):** Live Reader, Direct Confirm, Direct Cancel (Screen 32).
   - **New Game Intro (`DllLangSelect`, `DllIntro`, `DllPoke3Select`):** Language Select, Appearance Select, Starter Selection (Screens 29–31).
   - **Move Learning & Facilities (`DllWazaOboe`, `DllWazaOmoidashi`, `DllBattlePartySelect`):** 5-Move Replacement, Move Deleter, Move Relearner, Battle Maison / Institute Registration (Screens 14, 38–40).
   - **Telemetry (`DllHologramMail`, `DllField` `app::camera3d`, `DllPromotion`):** Holo Caster Archive vs Playback, Photo Spots Viewfinder vs Review, PR Video Studio Timeline vs Asset Editor (Screens 43–48).
7. **Visual QA Pass:** Confirm BCH BM footprint/rotation placement + 3 interior sheets, Overworld HUD Gemini icons, conditional fallback lower-DS toggle, and Sheets 7–9 screens live on device.
