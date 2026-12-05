# Pokémon Z — Native Android Port of *Pokémon X* & *Pokémon Y*

**Pokémon Z** is a native Android (`arm64-v8a`) port of *Pokémon X* and *Pokémon Y*, built on a fork of [Zakuroishi](https://github.com/Sekyleky/Zakuroishi) with on-device AOT ROM compilation (no PC build required) and Vulkan 1.3 rendering, designed for Samsung Galaxy Z Fold and modern Android devices.

> **Legal / BYOD Notice:** This repository contains **no** ROMs, decryption keys, `title.so` binaries, or game assets. You must supply your own legally obtained decrypted *Pokémon X* (`0004000000055D00`) or *Pokémon Y* (`0004000000055E00`) `.3ds` / `.cci` ROM.

## Key Architecture
- **True Native ARM64 Execution (No JIT Emulator):** Compiles decrypted ROM code ahead-of-time into a native `arm64-v8a` shared library (`title.so`) directly on your phone using the ported on-device LLVM 18.1.8 builder, targeting upstream `fearkov/3dsrecomp` (no `-DRECOMP_FASTMEM`).
- **Vulkan 1.3 & Foldable Support:** Inherits Zakuroishi's Vulkan 1.3 hardware renderer, HD texture packs (up to 3×), frame generation, and dual-screen/foldable layout support.
- **Diagnostics & Crash Logs:** Built-in native signal + Rust panic + Java exception logger and builder log exporter via **Menu → Export diagnostics**.
- **Feature Parity Roadmap:** See [XY_PORT_PLAN.md](XY_PORT_PLAN.md) for Phases 0–4 (Gen 1 Kanto Pokédex controller/HUD, Gen 6 in-game styled Companion & 3-Screen PiP, QoL fixes, Gotta Catch 'Em All!, Battle Type-Effectiveness pills, Cartography Map, Custom Outfits/Skateboard, and 3D Following/Overworld Wild Pokémon via `Field.cro` hooks).

## Credits & Upstream Projects
- **[Sekyleky/Zakuroishi](https://github.com/Sekyleky/Zakuroishi)** (MIT) — Primary Android Vulkan 1.3 + AOT runtime fork base.
- **[fearkov/zakuro](https://github.com/fearkov/zakuro)** & **[fearkov/3dsrecomp](https://github.com/fearkov/3dsrecomp)** (MIT) — Core 3DS static recompiler & native execution engine.
- **[whovian64/pocket-native](https://github.com/whovian64/pocket-native)** (MIT) — On-device Android ROM builder architecture & LLVM 18.1.8 toolchain packaging.
- **[CyrixJD115/PokeXYZ-RDComp](https://github.com/CyrixJD115/PokeXYZ-RDComp)** (MIT) — *Pokémon X/Y* `xy-*` GARC/archive/gfx/script/battle format crates and Ghidra symbol offsets.
- **Pokémon Grayscale (`pokebw-galaxyfold8-ls`)** — Sister Gen 5 port defining our UX, touch ergonomics, and QoL parity target.
