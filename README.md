# NativeTweaks

**[Download r165](https://github.com/ArialSenki/NativeTweaks/releases/download/r165/NativeTweaks-r165.zip)** · [Compatibility ZIP](https://github.com/ArialSenki/NativeTweaks/releases/download/r165/NativeTweaks-r165-Compatibility.zip) · [Español](README.es.md) · [History](HISTORY.md) · [For mod authors](#for-mod-authors)

Change Elden Ring settings and edit mod INIs without leaving the game. Open **System → NativeTweaks** for the settings or press **F11** for the Item Shop and Recover flasks. The menu uses [my fork](https://github.com/ArialSenki/ERNativeUI/tree/nativetweaks) of [Flammrock’s ERNativeUI](https://github.com/Flammrock/ERNativeUI).

**PC, offline only, with Easy Anti-Cheat disabled.** Supports 1.17 (2.7.0.0), 1.17.1 (2.7.1.0 and Japanese 2.7.1.1) and 1.17.2 (2.7.2.0 and Japanese 2.7.2.1).

## Download

| r165 | Which one should I use? |
| --- | --- |
| [Standard](https://github.com/ArialSenki/NativeTweaks/releases/download/r165/NativeTweaks-r165.zip) | One compact HUD row per spirit ash. |
| [Compatibility](https://github.com/ArialSenki/NativeTweaks/releases/download/r165/NativeTweaks-r165-Compatibility.zip) | Keeps the original spirit panel. Choose this if another mod needs the same part of the HUD. |

The DLLs are identical in both r165 archives. Compatibility sets `HudRows = 0` under `[SpiritAshes]` in `NativeTweaks.ini`. If you keep an older INI, check that setting yourself. [Release notes](https://github.com/ArialSenki/NativeTweaks/releases/tag/r165) · [Nexus Mods](https://www.nexusmods.com/eldenring/mods/11339?tab=files)

## Install and configure

1. Close the game and back up your saves and INIs. Install one ZIP in MO2 with Elden Ring DLL support. Keep the `DLLs` folder together and enable the mod.
2. Load the bundled `ERNativeUI.dll` before `NativeTweaks.dll`. With Solid Uncapper, load its DLL first. The archive's `README.txt` includes instructions for Mod Engine 3, Mod Engine 2 and Elden Mod Loader. The documented in-game setup used MO2.
3. Open **System → NativeTweaks**. Vanilla Settings has over 180 options for combat, equipment, movement, camera, spirit ashes and more. Changes are saved to `NativeTweaks.ini`.
4. A DLL with a matching INI gets its own settings page. Mods that implement the live reload API can apply changes immediately. Others may need a restart.

**Multiple Spirit Ashes is included.** You can use the [standalone mod](https://github.com/ArialSenki/MultipleSpiritAshes) if you only want summons. Loading its DLL disables the integrated copy.

To uninstall, disable the mod or remove the files you added. Keep a shared UI library if another mod still needs it. Items already acquired or changes saved by the game can remain. Restore your backup if needed.

[Report a problem](https://github.com/ArialSenki/NativeTweaks/issues) with the game build, mod version, loader, load order and steps. Remove personal details from log excerpts.

## Layout

- [`src/native_tweaks.cpp`](src/native_tweaks.cpp) starts NativeTweaks, connects to ERNativeUI and handles mod discovery, INI pages, templates, profiles, language and logging.
- [`src/vanilla_settings.cpp`](src/vanilla_settings.cpp) contains the game settings, hooks, parameter changes, item shop and text in English, Spanish and Simplified Chinese. Traditional Chinese is converted at runtime.
- [`src/hotkeys.cpp`](src/hotkeys.cpp) reads the `[Hotkeys]` section of `NativeTweaks.ini`. Keys can change settings or load profiles.
- [`src/game_memory.cpp`](src/game_memory.cpp) handles guarded reads, AOB scans, game statics and parameter tables.
- [`src/spirit_ashes.cpp`](src/spirit_ashes.cpp) connects C++ to the Rust library in `msa/`. It handles multiple spirits, following across areas, free fighting, compact HUD rows, the mirror, levelling, rebirth, the shop and flask state. `msa/standalone` builds the same code as `MultipleSpiritAshes.dll`.
- [ERNativeUI headers](third_party/ERNativeUI/include) are included under the MIT license. Mod authors can use the [headers](include), [SDK](sdk) and [examples](examples).
- [Documentation](docs) covers the API and templates. The [archive](docs/historico) keeps the early research notes.
- [`tools/audit/`](tools/audit) contains the offline audit tool with stubs for the Rust library.

## For mod authors

- [`docs/INI_TEMPLATE_FOR_MODDERS.md`](docs/INI_TEMPLATE_FOR_MODDERS.md) and [`docs/INI_TEMPLATE_GUIDE.txt`](docs/INI_TEMPLATE_GUIDE.txt): describe an INI so its page shows proper toggles, sliders and lists.
- [`docs/LIVE_RELOAD_API_V1.md`](docs/LIVE_RELOAD_API_V1.md) and [`docs/LIVE_RELOAD_GUIDE.md`](docs/LIVE_RELOAD_GUIDE.md): the optional `NativeTweaks_RequestReloadV1` / `NativeTweaks_GetReloadStatusV1` exports that let NativeTweaks apply saved values without a restart.
- Your own native pages: register them with ERNativeUI directly (its public API); the old ERMS provider proposal is kept in `docs/historico/`.
- The ERNativeUI fork's own API (talk menu, text inputs, live texts) is documented in the fork, [fork API](https://github.com/ArialSenki/ERNativeUI/blob/nativetweaks/docs/fork/api.md).

## Build

For a complete source checkout, use `git clone --recurse-submodules --branch r165 https://github.com/ArialSenki/NativeTweaks.git`. This includes [Multiple Spirit Ashes 1.0.7](https://github.com/ArialSenki/MultipleSpiritAshes/tree/v1.0.7). [ERNativeUI](https://github.com/ArialSenki/ERNativeUI/tree/nativetweaks) is maintained separately.

Windows x64, MSVC (Visual Studio 2022 Build Tools) and Rust (for `msa/`), CMake 3.24 or newer.

```powershell
cmake -S . -B build-nativetweaks-msvc -G "NMake Makefiles" -DCMAKE_BUILD_TYPE=Release
cmake --build build-nativetweaks-msvc
```

The Rust library is built by `msa\build.cmd` into `-DNT_MSA_TARGET_DIR` (default `%LOCALAPPDATA%\NativeTweaks-msa-build`). Give every checkout or worktree its own target folder: Cargo decides by path whether the library is up to date, and a shared folder can link another checkout's code. Release builds also write `NativeTweaks.pdb` (only its file name is stored in the DLL).

Tests: `msa\build.cmd test` (needs the game executables of each supported version, see `msa/src/hud.rs`) and the ERNativeUI fork's own CTest suite.

## Licences

- NativeTweaks source · [MIT](LICENSE)
- ERNativeUI headers · [MIT](third_party/ERNativeUI/LICENSE.txt)
- Multiple Spirit Ashes · [Third-party notices](https://github.com/ArialSenki/MultipleSpiritAshes/blob/v1.0.7/THIRD-PARTY-NOTICES.txt)
