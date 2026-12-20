# NativeTweaks r165 · Source with NPC Spawner

**[Original downloads](https://github.com/ArialSenki/NativeTweaks/releases/tag/r165)** · [Player guide](https://github.com/ArialSenki/NativeTweaks) · [Release history](https://github.com/ArialSenki/NativeTweaks/blob/main/HISTORY.md)

This is the Windows source for the NativeTweaks DLL with both built-in mods. You can download this whole tree as a ZIP. The libraries and headers are in the tree, so you don’t have to initialize a submodule.

| Component | Source | Purpose |
| --- | --- | --- |
| NativeTweaks r165 | [C++](src) | Menu, options and integration with ERNativeUI |
| Multiple Spirit Ashes 1.0.7 | [Rust](msa/src) | Built-in summoning features |
| NPC Spawner 1.2.2-beta | [Rust](npc/mod/src) | Built-in spawner, enabled by the `npc-spawner` feature |

The archived NPC Spawner notices retain the heading `1.0.0-beta`. The [build manifest](npc/mod/Cargo.toml) and the original r165 DLL identify `1.2.2-beta`. [Check the components in earlier versions](https://github.com/ArialSenki/NativeTweaks/blob/main/HISTORY.md#source-with-both-mods) if you need to match an older download.

## Build on Windows x64

Use Visual Studio 2022 with the C++ build tools, CMake 3.24 or newer and Rust for `x86_64-pc-windows-msvc`. Cargo needs access to its registry dependencies on the first build. Use a short checkout path.

```powershell
cmake -S . -B build -G "Visual Studio 17 2022" -A x64 -DNT_MSA_TARGET_DIR="$PWD\build-rust"
cmake --build build --config Release
.\tests\build_tests.cmd
```

The output is `build\Release\NativeTweaks.dll`. [The build script](msa/build.cmd) enables NPC Spawner and uses the matching [Cargo lockfile](msa/Cargo.lock). The two Rust projects share the same [fromsoftware-rs crates](msa/vendor/fromsoftware-rs). Their paths are relative to this tree. Rebuilding with a different compiler or checkout path can produce a different file hash.

I built this tree in Release mode on Windows and ran the C++ tests and the Rust library tests. The checks cover hotkeys, shop items, buff handling and both Rust components. Some game data tests use local files. The extra Steam executable sample was unavailable. I haven’t tested the rebuilt DLL in a live game session.

## Running the mod

Use the original player ZIP for settings and the separate `ERNativeUI.dll`. I keep the [ERNativeUI fork](https://github.com/ArialSenki/ERNativeUI/tree/nativetweaks) separate. If you also use the standalone [NPC Spawner](https://github.com/ArialSenki/NpcSpawner) or [Multiple Spirit Ashes](https://github.com/ArialSenki/MultipleSpiritAshes), follow the [load order in the player guide](https://github.com/ArialSenki/NativeTweaks#install-and-configure). Play offline.

## Credits and licenses

NativeTweaks uses [Flammrock’s ERNativeUI](https://github.com/Flammrock/ERNativeUI). Keep its [license](third_party/ERNativeUI/LICENSE.txt) and the [original third-party notices](THIRD_PARTY_NOTICES.txt) with the files. See the [NativeTweaks license](LICENSE), [Multiple Spirit Ashes notices](msa/THIRD-PARTY-NOTICES.txt) and [NPC Spawner notices](npc/mod/THIRD-PARTY-NOTICES.txt) for component credits and terms.
