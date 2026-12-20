// Permanent buffs off (buff_release.hpp): builds a fake SpecialEffect list in
// memory with the game's layout and checks that only never-ending effects of
// our rows get a timed length again.
#include "../src/buff_release.hpp"

#include <cstdio>
#include <cstring>

namespace {

int g_failures = 0;

void check(bool ok, const char* what) {
    std::printf("%s %s\n", ok ? "ok  " : "FAIL", what);
    if (!ok) ++g_failures;
}

struct alignas(8) Entry {
    unsigned char bytes[0x78]{};
};

template <class T>
void put(void* base, std::ptrdiff_t offset, T value) {
    std::memcpy(static_cast<unsigned char*>(base) + offset, &value, sizeof(T));
}

template <class T>
T get(const void* base, std::ptrdiff_t offset) {
    T value{};
    std::memcpy(&value, static_cast<const unsigned char*>(base) + offset, sizeof(T));
    return value;
}

std::uintptr_t addr(const void* p) { return reinterpret_cast<std::uintptr_t>(p); }

void link(Entry& entry, std::uintptr_t row, float length, Entry* next) {
    put(&entry, buff_release::kEntryRow, row);
    put(&entry, buff_release::kEntryLength, length);
    put(&entry, buff_release::kEntryTimeLeft, length);
    put(&entry, buff_release::kEntryTimeLeft2, length);
    put(&entry, buff_release::kEntryNext, next ? addr(next) : std::uintptr_t{});
}

int writes = 0;
auto reader = [](std::uintptr_t address, auto& value) {
    if (!address) return false;
    std::memcpy(&value, reinterpret_cast<const void*>(address), sizeof(value));
    return true;
};
auto writer = [](std::uintptr_t address, auto value) {
    ++writes;
    std::memcpy(reinterpret_cast<void*>(address), &value, sizeof(value));
    return true;
};

} // namespace

int main() {
    // Rows are only compared as addresses.
    unsigned char rows_memory[4][0x390]{};
    const std::uintptr_t ours_a = addr(rows_memory[0]), ours_b = addr(rows_memory[1]);
    const std::uintptr_t ours_zero = addr(rows_memory[2]), other = addr(rows_memory[3]);
    const std::vector<std::uintptr_t> rows{ours_b, ours_a, ours_zero};
    const std::vector<float> lengths{90.0f, 30.0f, 0.0f};

    Entry e[6];
    unsigned char effects[0x40]{};
    put(effects, buff_release::kFirstEntry, addr(&e[0]));
    link(e[0], ours_a, -1.0f, &e[1]);     // ours, permanent -> 30 s
    link(e[1], other, -1.0f, &e[2]);      // a passive that never ends -> untouched
    link(e[2], ours_b, 12.5f, &e[3]);     // ours but already timed -> untouched
    link(e[3], ours_b, -1.0f, &e[4]);     // ours, permanent -> 90 s
    link(e[4], ours_zero, -1.0f, &e[5]);  // ours with a 0 % slider -> ends at once
    link(e[5], other, 4.0f, nullptr);

    const std::size_t changed = buff_release::release(addr(effects), rows, lengths, reader, writer);
    check(changed == 3, "three permanent effects of our rows are timed again");
    check(get<float>(&e[0], buff_release::kEntryLength) == 30.0f &&
          get<float>(&e[0], buff_release::kEntryTimeLeft) == 30.0f, "row A gets its own length");
    // r165: the second countdown (+0x44) must change too, or the buff never ends.
    check(get<float>(&e[0], buff_release::kEntryTimeLeft2) == 30.0f &&
          get<float>(&e[3], buff_release::kEntryTimeLeft2) == 90.0f, "both countdowns are timed again");
    check(get<float>(&e[3], buff_release::kEntryLength) == 90.0f &&
          get<float>(&e[3], buff_release::kEntryTimeLeft) == 90.0f, "row B gets its own length");
    check(get<float>(&e[4], buff_release::kEntryTimeLeft) == buff_release::kShortest &&
          get<float>(&e[4], buff_release::kEntryTimeLeft2) == buff_release::kShortest, "0 % ends at once");
    check(get<float>(&e[1], buff_release::kEntryLength) == -1.0f &&
          get<float>(&e[1], buff_release::kEntryTimeLeft2) == -1.0f, "other permanent effects stay");
    check(get<float>(&e[2], buff_release::kEntryTimeLeft) == 12.5f &&
          get<float>(&e[2], buff_release::kEntryTimeLeft2) == 12.5f, "timed effects keep their time left");
    check(get<float>(&e[5], buff_release::kEntryLength) == 4.0f, "other timed effects stay");
    check(writes == 9, "only three writes per changed effect");

    writes = 0;
    check(buff_release::release(0, rows, lengths, reader, writer) == 0 && writes == 0, "no player: nothing");
    unsigned char empty[0x40]{};
    check(buff_release::release(addr(empty), rows, lengths, reader, writer) == 0, "no effects: nothing");
    check(buff_release::release(addr(effects), rows, {1.0f}, reader, writer) == 0 && writes == 0,
        "mismatched lengths: nothing");

    // A list that loops back on itself stops after kMaxEntries.
    Entry loop;
    link(loop, other, -1.0f, &loop);
    unsigned char looped[0x40]{};
    put(looped, buff_release::kFirstEntry, addr(&loop));
    check(buff_release::release(addr(looped), rows, lengths, reader, writer) == 0, "a looped list ends");

    std::printf(g_failures ? "buff_release_test: %d FAILED\n" : "buff_release_test: PASSED\n", g_failures);
    return g_failures ? 1 : 0;
}
