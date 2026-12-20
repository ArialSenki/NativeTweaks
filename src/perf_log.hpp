#pragma once

// Optional CPU measurement for stutter reports. With [Diagnostics] PerfLog = 1
// in NativeTweaks.ini, every 30 s the log gets the CPU time used by each
// NativeTweaks worker thread and by the whole game process in that interval.
// Off by default; when off, nothing is recorded.

#include <string>

namespace perf {

using LogFn = void (*)(const wchar_t* message) noexcept;

// Reads the switch; call before any worker thread starts.
void configure(const std::wstring& config_path, LogFn log) noexcept;

// Records a worker thread (the handle is duplicated; the caller keeps its own).
void thread_started(const wchar_t* name, void* thread) noexcept;

// Starts the reporting thread when enabled.
void start() noexcept;

} // namespace perf
