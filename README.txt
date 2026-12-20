NativeTweaks SDK (optional, for mod authors) - matches NativeTweaks r128
=========================================================================
Players do not need this download. It is for authors who want their DLL
mod to show a better page in NativeTweaks or apply settings without a
restart.

- docs\INI_TEMPLATE_FOR_MODDERS.md: add an optional [NativeTweaks] section
  to your INI for proper names, descriptions, sliders and lists.
- docs\LIVE_RELOAD_API_V1.md and docs\LIVE_RELOAD_GUIDE.md: the live reload
  API (apply changes when the player presses Save) and how to add it.
- sdk\include\, sdk\example\: a ready-made C++ helper and a small example.
- examples\Example Mod.ini.example: a template example; put your own
  template in DLLs\NativeTweaks\templates\ (without .example).
- examples\es.txt.example: menu text overrides; put a copy as
  DLLs\NativeTweaks\lang\<en|es|zh|zht>.txt to change NativeTweaks' texts.

[ES] Los jugadores no necesitan esta descarga. Es para autores de mods que
quieran que su mod tenga una página mejor en NativeTweaks o que sus
ajustes se apliquen sin reiniciar. Contenido: guías (docs\), cabeceras y
ejemplo de C++ (sdk\) y ejemplos de plantilla y de textos (examples\).
