# Multiple Spirit Ashes

For Elden Ring (Windows): **1.17.2** (eldenring.exe 2.7.2.0, and the Japanese 2.7.2.1), **1.17.1** (2.7.1.0, and the Japanese 2.7.1.1) and **1.17** (2.7.0.0). One DLL for all of them. 1.17 and the Japanese 1.17.1 were only checked without running the game, so they are less tested. Play offline with Easy Anti-Cheat disabled.

## What it does

- **Several spirit ashes at once.** Using a different spirit ash keeps the ones already summoned, up to 500 spirits at once (the game alone allows 10 per player). Each ash pays its FP. `MaxActiveAshes` can set a limit (0 = none, the default).
- **Dismiss one ash.** Using a summoned ash's item again dismisses only that one, with a short fade, even when your FP is below its cost. With `RepeatSameAsh=true` it summons that ash once more instead, so you can have the same ash several times.
- **No confirmation boxes** when you summon another ash or dismiss one.
- **Ashes follow you.** When you cross into another area or go through a door, fog wall or lift, the game brings your ashes over with its own fade, and an ash left far behind while you travel is brought back.
- **Summoning monuments** (on by default, they work together): summon anywhere, in every area of the game and the DLC (boss arenas included), without the ashes being dismissed for walking away; ashes stay after the boss of that area falls; a fallen ash can be summoned again without resting.
- **Balance:** cost of every ash, cost of each extra ash, and damage lost per extra ash.
- **HUD:** one compact row per ash with its name and HP (up to 7; "xN" for groups, "+N" when there are more), in place of the single spirit panel.
- **Dismiss all:** an optional key dismisses every summoned ash.
- **Solid ashes:** with `SolidAshes=true` summoned ashes look like normal characters instead of the blue ghost look (off by default).
- **Ashes come through boss fog gates** with you and appear in front of you.
- **Free fighting** (off by default, `FreeFighting` in the INI): ashes fight where the enemy is instead of walking back to you.
  - `Off` (default): they follow you as in the game.
  - `Bosses`: in a boss fight they fight freely until the boss is defeated, with no warp pulling them back (field bosses and on Torrent too).
  - `Everywhere`: as `Bosses`, and in any other fight on foot they keep fighting even if you walk away (up to 100 m). A new fight starts only near you, and about 2 s after the last blow they are warped back to your side. On Torrent outside boss fights they follow you as in the game.

Everything is set in `MultipleSpiritAshes.ini` (comments explain each line). Changes apply when the game starts; the monument rules apply after the area reloads (rest at a grace).

## Two downloads

- **Main file:** HUD rows on (`HudRows=true`).
- **Compatibility file:** `HudRows=false`. The HUD and the co-op rows are left untouched and the game's own spirit panel stays. Use it with Seamless Co-op or with other mods that change the HUD.

The two files differ only in that line.

## Installation

The archive contains `mod/external_dlls/MultipleSpiritAshes.dll` and `mod/external_dlls/MultipleSpiritAshes.ini`. Keep the two together (the DLL reads the INI and, with `LogEnabled=true`, writes `MultipleSpiritAshes.log` next to itself) and load only one copy.

NativeTweaks (r135 and later) already includes this mod (Vanilla Settings > Spirit Ashes). Use one or the other: if this DLL is loaded, the copy inside NativeTweaks stays off.

### MO2 Revamped (recommended, the author's setup)

- Install the archive with [MO2 Revamped](https://www.nexusmods.com/site/mods/2612), choose "Use standard MO2 layout", enable the mod and press Run.
- The log is written to `overwrite\DLLs\MultipleSpiritAshes.log`.

### Mod Organizer 2

- Install the [Elden Ring MO2 Support Plugin](https://www.nexusmods.com/eldenring/mods/11154) first, then the archive with "Use standard MO2 layout". That plugin is only confirmed with Elden Ring 1.17.1; for 1.17.2 use MO2 Revamped.

### Mod Engine 3 (should work)

Extract the archive next to your `.me3` profile, for example into a `MultipleSpiritAshes` folder, and add it to the profile (paths are relative to the `.me3` file), keeping your other entries:

```toml
[[natives]]
path = "MultipleSpiritAshes/mod/external_dlls/MultipleSpiritAshes.dll"
```

### Mod Engine 2 (should work)

Copy `MultipleSpiritAshes.dll` and `MultipleSpiritAshes.ini` into `<Mod Engine 2>\mod\DLLs\` and add the DLL to `external_dlls` in `config_eldenring.toml` (`[modengine]` section), keeping the DLLs you already load:

```toml
external_dlls = [
  "mod\\DLLs\\MultipleSpiritAshes.dll"
]
```

### Elden Mod Loader (not tested by the author)

With Elden Mod Loader in `ELDEN RING\Game` (`dinput8.dll` and `mod_loader_config.ini`), copy `MultipleSpiritAshes.dll` and `MultipleSpiritAshes.ini` into `Game\mods\`. Set `load_delay` in `mod_loader_config.ini` to a low value (e.g. `0`): the HUD rows are prepared when the game first loads its HUD.

## Notes

- Seamless Co-op: the game starts with this mod, but several ashes at once has not been tested in co-op. Use the Compatibility file there, and please report how it goes.
- The DLL checks the game version and the code it changes before touching anything; on versions it does not know it does nothing.
- No game files are shipped: the HUD changes are applied in memory, on top of whichever HUD file is loaded.
- Updating: replace the DLL; your INI can stay. From a much older version, replace the INI too.

## Credits

Uses the fromsoftware-rs Elden Ring bindings by Vincent Swarte and contributors (with address tables added for 1.17.2 and the Japanese 1.17.2), pelite and Microsoft's windows-rs. Licenses in `THIRD-PARTY-NOTICES.txt`.
