// Permanent buffs off (Nexus report, Ozzfan94): the options write -1 ("never
// expires") into SpEffectParam.effectEndurance, and the game copies that
// length into each effect when it is applied. Giving the rows their length
// back only changes effects applied afterwards, so buffs already on the
// player kept running until a load screen. This walks the player's active
// effects and gives the ones of our rows a normal, timed length again.
//
// Active effects (fromsoftware-rs SpecialEffect / SpecialEffectEntry):
// ChrIns+0x178 -> SpecialEffect, first entry at +0x8; an entry holds its
// SpEffectParam row at +0x0, the next entry at +0x30, the time left at +0x40
// and again at +0x44, and its full length at +0x48.
//
// r165 (Nexus, Ozzfan94: still permanent after r164): a timed buff counts
// down both +0x40 and +0x44 (20.3/20.3 of 30 s in game), and a permanent one
// holds -1 in both. r164 only wrote +0x40, so +0x44 stayed at -1 and the
// buff never ended; with both written it ends on time.
#pragma once

#include <algorithm>
#include <cstddef>
#include <cstdint>
#include <utility>
#include <vector>

namespace buff_release {

constexpr std::ptrdiff_t kFirstEntry = 0x8;
constexpr std::ptrdiff_t kEntryRow = 0x0;
constexpr std::ptrdiff_t kEntryNext = 0x30;
constexpr std::ptrdiff_t kEntryTimeLeft = 0x40;
constexpr std::ptrdiff_t kEntryTimeLeft2 = 0x44;  // fromsoftware-rs unk_removal_timer
constexpr std::ptrdiff_t kEntryLength = 0x48;
// A player carries a few dozen effects; this only stops a broken list.
constexpr int kMaxEntries = 1024;
constexpr float kShortest = 0.1f;

// rows[i] gets lengths[i] seconds. Read(address, T&) and Write(address, T)
// return false when the memory cannot be accessed. Returns the number of
// effects changed.
template <class Read, class Write>
std::size_t release(std::uintptr_t effects, const std::vector<std::uintptr_t>& rows,
    const std::vector<float>& lengths, Read&& read, Write&& write) {
    if (!effects || rows.empty() || rows.size() != lengths.size()) return 0;
    std::vector<std::pair<std::uintptr_t, float>> sorted;
    sorted.reserve(rows.size());
    for (std::size_t i = 0; i < rows.size(); ++i) sorted.emplace_back(rows[i], lengths[i]);
    std::sort(sorted.begin(), sorted.end());
    std::size_t changed{};
    std::uintptr_t entry{};
    if (!read(effects + kFirstEntry, entry)) return 0;
    for (int n = 0; entry && n < kMaxEntries; ++n) {
        std::uintptr_t row{};
        float length{};
        if (!read(entry + kEntryRow, row) || !read(entry + kEntryLength, length)) break;
        // Only effects that never expire: a timed one is left as the game set it.
        if (length < 0.0f) {
            const auto found = std::lower_bound(sorted.begin(), sorted.end(),
                std::make_pair(row, -3.4e38f));
            if (found != sorted.end() && found->first == row) {
                // A duration slider at 0 % ends the effect right away.
                const float seconds = std::max(found->second, kShortest);
                write(entry + kEntryLength, seconds);
                write(entry + kEntryTimeLeft, seconds);
                write(entry + kEntryTimeLeft2, seconds);
                ++changed;
            }
        }
        if (!read(entry + kEntryNext, entry)) break;
    }
    return changed;
}

} // namespace buff_release
