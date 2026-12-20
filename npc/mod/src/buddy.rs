//! Experimental (BuddyAi): our allies as the game's companions.
//!
//! The spirit ashes' AI asks the engine GetBuddyActiveRange (a Lua function
//! of the AI, WW 2.7.2.0 0x1402FDD70): the character must have the companion
//! bit (ChrIns+0x1C9, 0x4), and its range comes from the BuddyStoneParam of
//! its entry in SummonBuddyManager's groups. A character with the bit but no
//! entry (our allies: real spirit ashes always have one) gets -1.0, and its
//! companion AI stays put. While BuddyAi is on, that -1.0 answer becomes
//! RANGE: the function's last 12 bytes
//!     movss xmm0, [rip+(-1.0)]; add rsp, 38h; ret
//! become
//!     mov eax, RANGE; movd xmm0, eax; jmp <its own add rsp, 38h; ret>; nop
//! and get their bytes back when it is off. Found by bytes (the function's
//! tail is unique in the executable).

use std::sync::{
    Mutex,
    atomic::{AtomicUsize, Ordering},
};

use fromsoftware_shared::program::Program;
use pelite::pe64::{Pe, PeObject};

use crate::log;

/// Metres our allies may keep from the player (a spirit ash's summoning
/// area is of this order).
pub const RANGE: f32 = 60.0;

/// Address of the -1.0 load (0 = not found yet, usize::MAX = not found).
static AT: AtomicUsize = AtomicUsize::new(0);
static ORIGINAL: Mutex<[u8; 12]> = Mutex::new([0; 12]);
static ON: Mutex<bool> = Mutex::new(false);

fn pattern() -> Vec<Option<u8>> {
    "0F BF 41 1E 0F 57 C0 66 0F 6E C8 0F 5B C9 0F 2F C8 72 ?? 0F 28 C1 48 83 C4 38 C3 \
     0F B7 41 1C 66 0F 6E C0 0F 5B C0 48 83 C4 38 C3 F3 0F 10 05 ?? ?? ?? ?? 48 83 C4 38 C3"
        .split_whitespace()
        .map(|b| if b == "??" { None } else { Some(u8::from_str_radix(b, 16).unwrap()) })
        .collect()
}

/// Offsets in the pattern: the first `add rsp, 38h; ret` and the -1.0 load.
const EPILOGUE: usize = 0x16;
const FALLBACK: usize = 0x2B;

fn find() -> Option<usize> {
    match AT.load(Ordering::Acquire) {
        0 => {}
        usize::MAX => return None,
        at => return Some(at),
    }
    let program = Program::current();
    let image = program.image().as_ptr() as usize;
    let text = program.section_headers().by_name(".text")?;
    let start = image + text.VirtualAddress as usize;
    let Some(p) = crate::game::find_pattern_in_text(start, text.VirtualSize as usize, &pattern()) else {
        log("buddy AI: GetBuddyActiveRange not found in this game version; allies will not follow as companions");
        AT.store(usize::MAX, Ordering::Release);
        return None;
    };
    let at = p + FALLBACK;
    *ORIGINAL.lock().unwrap_or_else(|e| e.into_inner()) = unsafe { *(at as *const [u8; 12]) };
    log(format!("buddy AI: GetBuddyActiveRange's -1.0 answer at RVA {:#x}", at - image));
    AT.store(at, Ordering::Release);
    Some(at)
}

fn patch(at: usize) -> [u8; 12] {
    let mut b = [0u8; 12];
    b[0] = 0xB8;
    b[1..5].copy_from_slice(&RANGE.to_bits().to_le_bytes());
    b[5..9].copy_from_slice(&[0x66, 0x0F, 0x6E, 0xC0]);
    b[9] = 0xEB;
    let next = at + 11;
    let target = at - FALLBACK + EPILOGUE;
    b[10] = (target as isize - next as isize) as i8 as u8;
    b[11] = 0x90;
    b
}

/// Puts the patch in (on) or takes it out (off), once per change.
pub fn set(on: bool) {
    let mut cur = ON.lock().unwrap_or_else(|e| e.into_inner());
    if *cur == on {
        return;
    }
    let Some(at) = find() else {
        *cur = on;
        return;
    };
    let now = unsafe { *(at as *const [u8; 12]) };
    let ours = patch(at);
    let original = *ORIGINAL.lock().unwrap_or_else(|e| e.into_inner());
    let (from, to) = if on { (original, ours) } else { (ours, original) };
    if now != from {
        log("buddy AI: GetBuddyActiveRange was changed by someone else; left alone");
        *cur = on;
        return;
    }
    if crate::texts::write_code(at, &to) {
        log(format!("buddy AI: companions without a summon entry get range {}", if on { RANGE } else { -1.0 }));
    }
    *cur = on;
}
