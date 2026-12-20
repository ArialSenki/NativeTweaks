# NativeTweaks

**[Download r165](https://github.com/ArialSenki/NativeTweaks/releases/download/r165/NativeTweaks-r165.zip)** · [Compatibility ZIP](https://github.com/ArialSenki/NativeTweaks/releases/download/r165/NativeTweaks-r165-Compatibility.zip) · [Full source ZIP](https://github.com/ArialSenki/NativeTweaks/archive/refs/heads/source/with-npc-spawner.zip) · [All 36 versions](HISTORY.md) · [For mod authors](#for-mod-authors)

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

### Built-in mods

| In r165 | How to use it |
| --- | --- |
| [Multiple Spirit Ashes 1.0.7](https://github.com/ArialSenki/MultipleSpiritAshes) | Enabled by default. Try summoning two different ashes. The standalone DLL takes priority if you load it. |
| [NPC Spawner 1.2.2-beta](https://github.com/ArialSenki/NpcSpawner) | Off by default. Turn it on in **Vanilla Settings → Enemies → NPC Spawner**, restart the game and open **F11 → NPC Spawner**. Its settings are in `DLLs\NpcSpawner.ini`. |

If you already use the standalone NPC Spawner, keep the built-in option off. Load `ERNativeUI.dll` → `NpcSpawner.dll` → `NativeTweaks.dll` so the spawner can register its menu.

### Troubleshooting and removal

If the NativeTweaks tab is missing, check which copies of both DLLs your loader selected. Older versions can show the same number in Windows. [Compare your ERNativeUI hash](https://github.com/ArialSenki/ERNativeUI/blob/main/HISTORY.md#bundled-with-nativetweaks) with the one for your release. If F11 works but a specific page is missing, check the load order above.

To uninstall, disable the mod or remove the files you added. Keep a shared UI library if another mod still needs it. Items already acquired or changes saved by the game can remain. Restore your backup if needed.

[Report a problem](https://github.com/ArialSenki/NativeTweaks/issues) with the game build, mod version, loader, load order and steps. Remove personal details from log excerpts.

## Which source should I download?

**[Browse the r165 source with both mods](https://github.com/ArialSenki/NativeTweaks/tree/source/with-npc-spawner)** · [Download as ZIP](https://github.com/ArialSenki/NativeTweaks/archive/refs/heads/source/with-npc-spawner.zip) · [Earlier builds and component versions](HISTORY.md#source-with-both-mods)

I keep the original `main` branch and `r165` tag for the C++ project with a Spirit Ashes submodule. The source ZIP from those two views leaves the submodule empty. For the build that includes NPC Spawner, choose `source/with-npc-spawner` in the branch menu before clicking **Code → Download ZIP**, or use the link above. That copy includes the Rust projects, build settings and notices.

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

- Start with the [INI template](docs/INI_TEMPLATE_FOR_MODDERS.md) and [field guide](docs/INI_TEMPLATE_GUIDE.txt) to give a setting a readable name, slider or list.
- The [live reload API](docs/LIVE_RELOAD_API_V1.md) and [implementation guide](docs/LIVE_RELOAD_GUIDE.md) explain how `NativeTweaks_RequestReloadV1` and `NativeTweaks_GetReloadStatusV1` can apply saved settings without a restart.
- Register custom native pages with ERNativeUI. My [fork API](https://github.com/ArialSenki/ERNativeUI/blob/nativetweaks/docs/fork/api.md) covers the talk menu, text input and live text. The earlier ERMS provider proposal is in [the archive](docs/historico).

## Build

On Windows x64, install Visual Studio 2022 with the C++ build tools, CMake 3.24 or newer and Rust for `x86_64-pc-windows-msvc`. To build r165 with both mods, start in a short path and run these commands in PowerShell.

```powershell
git clone --branch source/with-npc-spawner https://github.com/ArialSenki/NativeTweaks.git
cd NativeTweaks
cmake -S . -B build -G "Visual Studio 17 2022" -A x64 -DNT_MSA_TARGET_DIR="$PWD\build-rust"
cmake --build build --config Release
.\tests\build_tests.cmd
```

The result is `build\Release\NativeTweaks.dll`. Keep a separate Rust target folder per checkout so Cargo picks up the right library. Release builds also write `NativeTweaks.pdb`. [ERNativeUI](https://github.com/ArialSenki/ERNativeUI/tree/nativetweaks) is built separately.

For the original r165 tag without the integrated NPC Spawner build, use `git clone --recurse-submodules --branch r165 https://github.com/ArialSenki/NativeTweaks.git`. This pulls [Multiple Spirit Ashes 1.0.7](https://github.com/ArialSenki/MultipleSpiritAshes/tree/v1.0.7). The Rust tests in `msa\build.cmd test` use local game files for some checks. The ERNativeUI fork has its own CTest suite.

## Credits and licenses

- NativeTweaks source · [MIT](LICENSE)
- Flammrock’s ERNativeUI headers · [MIT](third_party/ERNativeUI/LICENSE.txt)
- Multiple Spirit Ashes · [Third-party notices](https://github.com/ArialSenki/MultipleSpiritAshes/blob/v1.0.7/THIRD-PARTY-NOTICES.txt)
- NPC Spawner · [Third-party notices](https://github.com/ArialSenki/NpcSpawner/blob/main/mod/THIRD-PARTY-NOTICES.txt)
- [Credits and third-party licenses included with r165](https://github.com/ArialSenki/NativeTweaks/blob/source/with-npc-spawner/THIRD_PARTY_NOTICES.txt)
