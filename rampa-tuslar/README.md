# rampa-tuslar

Rampa's keyboard key icon and conflict-free mod loader DLL (an `xinput1_4.dll` proxy). It loads `vise_core.dll`
(VISE) and the DLLs in the port's `mods` folders, so the Turkish patch, Kerosene, Protagonist Swap, VISE and keyboard
icons run together without fighting over a loader slot.

- License: **GPL-3.0-or-later**. Derived from the `larp-core`, `larp-formats` and `larp-game/src/prompts/font.rs`
  modules in `larpcity/larp` at commit `0890fd3009923a129944a3ae8eff21adc47c72c7`.
- Building: clone `larpcity/larp` at commit `0890fd3` into `../../larp-src`, then run `cargo build --release`.
