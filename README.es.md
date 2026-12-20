# NativeTweaks

[Release history / Historial](HISTORY.md)

**NativeTweaks r165** · [Descargar ZIP](https://github.com/ArialSenki/NativeTweaks/releases/download/r165/NativeTweaks-r165.zip) · [Compatibilidad](https://github.com/ArialSenki/NativeTweaks/releases/download/r165/NativeTweaks-r165-Compatibility.zip) · [Código](https://github.com/ArialSenki/NativeTweaks/tree/r165) · [Cambios](https://github.com/ArialSenki/NativeTweaks/releases/tag/r165) · [Nexus Mods](https://www.nexusmods.com/eldenring/mods/11339?tab=files)

## Para jugar

Si ya usas NativeTweaks, no necesitas instalar Multiple Spirit Ashes aparte. Si cargas también la DLL independiente, la versión integrada se desactiva.

Mod para Elden Ring (DLL) que añade una pestaña nativa **NativeTweaks** al menú Sistema del juego, a través de un fork de [ERNativeUI](https://github.com/Flammrock/ERNativeUI). La pestaña tiene:

- **Ajustes del juego (Vanilla Settings)**: más de 180 opciones para Elden Ring, por páginas. Se aplican al momento y se guardan en `NativeTweaks.ini`.
- **Páginas de mods**: cada mod DLL con un INI al lado tiene su página para cambiar sus valores desde el juego. Los mods pueden describir su INI con una plantilla y aplicar los cambios en vivo con una API opcional.

En el menú de diálogo de ERNativeUI (F11) añade la **Tienda de objetos**, con todos los objetos que se pueden conseguir, sus ajustes (nivel de mejora, precio) y **Recuperar frascos**.

Versiones del juego: 2.7.0.0 (1.17), 2.7.1.0 (1.17.1), 2.7.2.0 (1.17.2) y las japonesas 2.7.1.1 y 2.7.2.1, en PC. Solo sin conexión y con Easy Anti-Cheat desactivado.

La documentación para jugadores es el `README.txt` de cada archivo publicado. La estructura del código, la compilación y las guías para autores de mods están en [`README.md`](README.md), en inglés.

## Para compilar

Usa `git clone --recurse-submodules --branch r165 https://github.com/ArialSenki/NativeTweaks.git`. Incluye [Multiple Spirit Ashes 1.0.7](https://github.com/ArialSenki/MultipleSpiritAshes/tree/v1.0.7). [ERNativeUI](https://github.com/ArialSenki/ERNativeUI/tree/nativetweaks) se mantiene por separado.
