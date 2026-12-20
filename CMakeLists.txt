cmake_minimum_required(VERSION 3.24)

project(NativeTweaks LANGUAGES CXX)

if(NOT WIN32 OR NOT CMAKE_SIZEOF_VOID_P EQUAL 8)
    message(FATAL_ERROR "NativeTweaks requires a 64-bit Windows toolchain.")
endif()

# One DLL for English, Spanish, Simplified and Traditional Chinese: the menu
# follows the game language unless [General] Language in NativeTweaks.ini forces one.
add_library(NativeTweaks MODULE src/native_tweaks.cpp src/vanilla_settings.cpp src/hotkeys.cpp
    src/game_memory.cpp src/traditional_chinese.cpp src/live_text.cpp src/perf_log.cpp)
target_include_directories(NativeTweaks PRIVATE
    "${CMAKE_CURRENT_SOURCE_DIR}/third_party/ERNativeUI/include")
target_compile_features(NativeTweaks PRIVATE cxx_std_17)
target_compile_definitions(NativeTweaks PRIVATE WIN32_LEAN_AND_MEAN NOMINMAX)
set_target_properties(NativeTweaks PROPERTIES
    PREFIX ""
    OUTPUT_NAME "NativeTweaks")

if(MSVC)
    target_compile_options(NativeTweaks PRIVATE /W4 /permissive- /utf-8)
endif()
