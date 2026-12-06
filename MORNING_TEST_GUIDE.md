# Pokémon Z — Overnight Build & Morning Test Guide

**Build Verified:** Commit `fbc98c8` (`android-handheld`, CI Run `#47645953821`, Release `run 11`)  
**Download APK (`android-latest`):** https://github.com/SteveMcK01/pokemon-z/releases/tag/android-latest  
**Verified Checks:**
- Java Host Tests (`SettingsBridgeCheck` + `SaveArchive` — 122 checks): **PASSED**
- Rust Unit Tests (`cargo +1.95.0 test -p zakuro-android --lib`): **96 passed, 0 failed**
- Android `arm64-v8a` Signed Release APK (`CN=Pokemon Z Release`) + Rolling Publish: **SUCCEEDED**

---

## 1. Install Update In-Place (Keeps Your `title.so` & Saves)
1. Download `pokemon-z.apk` from the `android-latest` release link above on your phone.
2. Tap to **Update** over your existing **Pokémon Z** installation (do **not** uninstall first — the APK is signed with the same `CN=Pokemon Z Release` keystore, so your built `title.so` and in-game `main` saves stay untouched).
3. Launch **Pokémon Z**.

---

## 2. What Was Built & Shipped Overnight

### A. Phase 1B Gameplay QoL & Smart Controls (`Commit 7fcd77d` + `fbc98c8`)
- **Battle Auto-Hide (`battle_auto_hide`, default ON):** In `DllBattle` scenes, the D-pad, Circle Pad, and A/B/X/Y buttons automatically hide so you can use battle touch buttons cleanly, while keeping your saved `Show Touch Controls` preference intact on disk and leaving the 8-pill bar live (tap `PAD` anytime to toggle controls manually).
- **Live Clock Override (`clock_override`):** Configurable in **Pokémon Z settings…** (`System Clock`, `Morning 08:00`, `Day 14:00`, `Evening 18:00`, `Mega Hour 20:30` for Kalos Mega Stones, or `Night 22:00`). Applies cleanly to RTC at boot (`System::set_clock_override`).
- **Trade Evolution Fixes (`trade_evo_fixes`, default ON):** In-memory RomFS override on `a/2/1/5` (`EvolutionSet6`) making all trade evolutions doable offline (Level 36 for pure trades like Kadabra/Haunter/Graveler/Machoke, Held Item Level-Up Day/Night or Use-Item fallback for Steelix/Scizor/Slurpuff/Aromatisse/etc., Karrablast/Shelmet counterpart party or Lv. 36 fallback, Inkay Lv. 30 fallback).
- **Gotta Catch 'Em All! (`catch_em_all`, default ON):** In-memory RomFS override on `a/0/1/2` mirroring *Pokémon X* / *Pokémon Y* version exclusives across wild habitats & Hordes plus Kalos/Kanto starters, Torchic, fossils, opposite cover legendary, and Diancie/Hoopa/Volcanion — without modifying your ROM file on disk.

### B. Phase 2 ROM-Driven Kalos Companion Suite (`Commit 17b6435` + `fbc98c8`)
Styled for **Pokémon X/Y** (Kalos Navy header, Gen 6 color-coded 18-type badges, dark/light aware cards) and accessible from **both** places:
- **In-Game Pause Menu:** `Menu` pill → **Kalos Companion…** (read-only save view while paused so live game RAM is never raced)
- **Game Library:** Tap `X` / `Saves…` on Pokémon X/Y → **Kalos Companion…** (includes write-safe Box & Bag Auto-Sorter)

Includes 5 tabs powered directly by your ROM & raw 415 KB `main` save:
1. **Pokédex:** Automatically extracts Species, Base Stats/BST, Abilities, Evolutions (reflecting live Trade Evo Fixes), Wild Locations (reflecting live Catch 'Em All), Moves, and Level-Up Learnsets from your ROM's active RomFS GARCs into `<filesDir>/companion/<TITLE_ID>/dex_cache.json` on boot. Search by name or `#` and filter by Type.
2. **Types:** Interactive Gen 6 18-type Defensive Type Checker (Fairy included, Steel neutral to Ghost & Dark, Inverse Battle switch, and key defensive abilities like Levitate, Wonder Guard, Flash Fire, Thick Fat, Filter/Solid Rock, etc.).
3. **Radar:** Searchable Kalos Zone & Route Encounter Radar showing Grass, Yellow/Purple/Red Flowers, Rough Terrain, Surf, Rock Smash, Old/Good/Super Rod, and Horde level ranges.
4. **Party/Egg:** Parses your raw `415,232-byte` `SAV6XY` `main` save — shows Trainer OT/TID, Badges `/8` + Obedience Cap, Playtime, Money, BP, Repel steps, **Route 7 Day Care slots + `EGG READY!` banner**, Party HP/Nature/IVs/Moves/Shiny `★`, and an **Egg Step Counter** (remaining hatch cycles + normal & Flame Body step estimates).
5. **Box/Bag (Tools):** (Available from Library → `Saves… → Kalos Companion…` when the game is not running) Losslessly compacts & sorts all 31 PC Boxes (`National Dex`, `EXP ↓`, `Shiny First`, `Compact`) and all 5 Bag pouches (`Item ID`, `Quantity ↓`, `Compact`) while backing up `backups/pre_sort_main`, preserving every encrypted 232-byte `PK6` verbatim, recalculating exact `BlockInfo6` CRC-16-CCITT checksums, and syncing any linked external PKForge folder.

---

## 3. Step-by-Step Morning Test Checklist

1. **Test 1 — Pokémon Z Settings & Clock/QoL Toggles:**
   - Open the Library → Menu → **Pokémon Z settings…** (or in-game Pause Menu → **Pokémon Z settings…**).
   - Verify **Battle Auto-Hide Controls**, **Time of Day / Clock Override**, **Trade Evolution Fixes**, and **Gotta Catch 'Em All!** are visible and persist after saving.
2. **Test 2 — Boot Extraction (`dex_cache.json`) & Smart One-Screen:**
   - Launch Pokémon X/Y once (no rebuild needed — your existing `title.so` is reused!).
   - Move in the overworld, open `X` Menu / start a wild battle: verify 3D stays full-screen without black bars, bottom sheet pops cleanly on menus, and D-pad/face buttons auto-hide during battle while `PAD` can toggle them back on.
3. **Test 3 — Kalos Companion In-Game:**
   - Open the **Pause Menu** → **Kalos Companion…**:
     - **Pokédex:** Search `"Kadabra"` / `"Spritzee"` → tap to view Stats, Evolutions (confirm offline evo shows!), Wild Habitats, and Learnset.
     - **Types:** Pick `Fairy` (or dual type + `Inverse Battle Mode`) → verify `4× / 2× / ½× / ¼× / 0×` badges match Gen 6 rules.
     - **Radar:** Search `"Route 2"` or `"Charmander"` → verify Kalos encounter methods & level ranges load cleanly.
     - **Party/Egg:** Verify your Trainer OT, Badges, Money, Party Pokémon, and (if you have an Egg or Day Care mons) Egg step countdowns match your save.
4. **Test 4 — PKForge-Safe PC Box & Bag Sorter (Outside Game):**
   - **Save in-game first**, then tap `Pause` → `Exit to library`.
   - On Pokémon X/Y card → `Saves…` → **Backup / Restore Slots (1–3)…** → save **Slot 1** as a quick safety snapshot.
   - Open `Saves…` → **Kalos Companion…** → **Box/Bag** tab → tap a sort option (e.g. `Sort Boxes by National Dex #` or `Sort Bag by Item ID`).
   - Re-launch the game and verify in the PC / Bag that every Pokémon & item is intact, sorted, and loads cleanly without any corrupted save warning!

---

## 4. If Anything Looks Off
- Tap **Export diagnostics** from the Library Menu (`Menu` → `Export diagnostics…`) so we have logs + device details ready to inspect.
- Planned next phases once you've tested today's build: **PiP 3-Screen HUD overlay**, **Hard Badge Level Caps / Shiny Odds Multiplier / No Random Encounters / Always-Bite Fishing**, **In-Battle Type Move Pills**, **HM Freedom / PC Anywhere / Quick Poké Ball**, and **3D Following & Wild Pokémon**.
