# NativeTweaks

**[Descargar r165](https://github.com/ArialSenki/NativeTweaks/releases/download/r165/NativeTweaks-r165.zip)** · [Compatibilidad](https://github.com/ArialSenki/NativeTweaks/releases/download/r165/NativeTweaks-r165-Compatibility.zip) · [Nexus Mods](https://www.nexusmods.com/eldenring/mods/11339?tab=files) · [Historial](HISTORY.md) · [English](README.md)

Cambia ajustes de Elden Ring y edita los INI de tus mods sin salir del juego. Entra en **Sistema → NativeTweaks** o pulsa **F11** para abrir la tienda de objetos y recuperar frascos. El menú usa [mi fork](https://github.com/ArialSenki/ERNativeUI/tree/nativetweaks) de [ERNativeUI de Flammrock](https://github.com/Flammrock/ERNativeUI).

**PC, solo sin conexión y con Easy Anti-Cheat desactivado.** Compatible con 1.17 (2.7.0.0), 1.17.1 (2.7.1.0 y 2.7.1.1 japonesa) y 1.17.2 (2.7.2.0 y 2.7.2.1 japonesa).

## Qué archivo elegir

La descarga estándar muestra una fila de vida por cada ceniza invocada. Si otro mod toca esa parte de la interfaz, elige **Compatibilidad** para conservar el panel original. Las DLL de los dos ZIP de r165 son idénticas. La variante de compatibilidad usa `HudRows = 0` en `[SpiritAshes]`. Si conservas tu INI anterior, revisa ese valor.

## Instalación y ajustes

1. Cierra el juego y haz una copia de tus partidas y archivos INI. Instala un solo ZIP en MO2 con soporte para DLL de Elden Ring. Conserva la carpeta `DLLs` y activa el mod.
2. Carga la `ERNativeUI.dll` incluida antes que `NativeTweaks.dll`. Si usas Solid Uncapper, carga su DLL primero. La instalación documentada en el juego se hizo con MO2. El `README.txt` del ZIP también explica los pasos para Mod Engine 3, Mod Engine 2 y Elden Mod Loader.
3. Abre **Sistema → NativeTweaks**. Los más de 180 ajustes del juego incluyen combate, equipo, movimiento, cámara e invocaciones. Se guardan en `NativeTweaks.ini`.
4. Cada mod con su INI junto a la DLL tiene su propia página. Si implementa la recarga en vivo, puede aplicar los cambios al guardar. Otros mods requieren reiniciar el juego.

**Multiple Spirit Ashes ya viene incluido.** Si cargas también la DLL independiente, la copia integrada se desactiva.

Para desinstalarlo, desactiva el mod o retira sus archivos. Conserva las bibliotecas compartidas que necesiten otros mods. Los objetos que hayas conseguido pueden quedar en la partida. Si hace falta, vuelve a tu copia anterior.

Si algo falla, [abre una incidencia](https://github.com/ArialSenki/NativeTweaks/issues) con las versiones del juego y del mod, el cargador, el orden de carga y los pasos. Quita los datos personales del registro.

## Para compilar

Usa `git clone --recurse-submodules --branch r165 https://github.com/ArialSenki/NativeTweaks.git`. Incluye [Multiple Spirit Ashes 1.0.7](https://github.com/ArialSenki/MultipleSpiritAshes/tree/v1.0.7). [ERNativeUI](https://github.com/ArialSenki/ERNativeUI/tree/nativetweaks) se mantiene por separado.

[Instrucciones de compilación](README.md#build) · [Guías para autores](README.md#for-mod-authors) · [Créditos y licencias](README.md#licences)
