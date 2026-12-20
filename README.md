# NativeTweaks r131 · Jump and enemy checks

**[Original download](https://github.com/ArialSenki/NativeTweaks/releases/tag/r131)** · [Current guide](https://github.com/ArialSenki/NativeTweaks) · [Nexus Mods](https://www.nexusmods.com/eldenring/mods/11339?tab=files)

I kept this source for anyone working with the r131 release. Use the original player package for the DLLs, settings and installation instructions. Play offline.

## Building NativeTweaks.dll

Use a Windows x64 environment with Visual Studio 2022, the C++ build tools and CMake 3.24 or newer.

```powershell
cmake -S . -B build -G "Visual Studio 17 2022" -A x64
cmake --build build --config Release
.\tests\build_tests.cmd
```

The build uses [Flammrock’s ERNativeUI](https://github.com/Flammrock/ERNativeUI) headers. The menu DLL is a separate component. See the [ERNativeUI license](third_party/ERNativeUI/LICENSE.txt) and the original [notices](THIRD_PARTY_NOTICES.txt) for credits and terms.
