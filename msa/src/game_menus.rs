//! NativeTweaks: opens the mirror (appearance) and rebirth screens from the
//! Hub with the talk-script commands the game's NPCs use. The command ids come
//! from CSEzStateTalkEvent's dispatcher (jump table of 0x9A commands), the same
//! in WW 2.7.1.0 and 2.7.2.0:
//!  - 81(1) -> menu type 30 (CharaMakeMenu); 81(0) opens type 16 (CharaMakeMenu2),
//!    which looked the same in the in-game test, so only 81(1) is used;
//!  - 31() -> menu type 10, the level-up screen Melina opens at a grace
//!    (OpenSoul; same id as in soulstruct's talk command list);
//!  - 113() -> menu type 19 (ReallocateAttributes), Rennala's rebirth. The
//!    Larval Tear is checked and taken by her talk script, not by the command,
//!    so the screen opens for free.
//! r165 adds grace and NPC screens with no talk of their own (GAME_MENU_STORAGE
//! and on, see below).
//! Built into NativeTweaks.dll whether or not Multiple Spirit Ashes is active.

use super::*;
use std::sync::atomic::AtomicUsize;
use eldenring::{
    cs::{BlockId, EzStateInvokeError, TalkScript},
    ez_state::EzStateValue,
};

pub const GAME_MENU_MIRROR: i32 = 1;
pub const GAME_MENU_LEVEL_UP: i32 = 2;
pub const GAME_MENU_REBIRTH: i32 = 3;
/// A shop over ShopLineupParam rows SHOP_BEGIN..=SHOP_END (the Hub's item
/// shop; talk command 22, OpenRegularShop, as fromsoftware-rs' invoke-esd).
pub const GAME_MENU_SHOP: i32 = 4;
/// Grace and NPC screens anywhere (r165; command ids from ESDLang's
/// ESDScriptingDocumentation_Talk.json, "er" entries, no arguments): the
/// storage chest (30), Roderika's spirit ash upgrade (136), Ashes of War (48),
/// Wondrous Physick (130) and the flask allotment (105). All five opened and
/// listed their items in game (r165-test3).
/// Smithing (OpenEnhanceShop 24): type 0 is Hewg's "Blacksmith" (every
/// level), 1 the "Smithing Table" (up to +3). Alone its weapon list stayed
/// empty (r165-test3). The game's scripts first turn on menu flags with
/// CombineMenuFlagAndEventFlag (49) and flag 6001: Hewg (t213001110) 232 and
/// 233, the Smithing Table (t602006000) 232 to 235 (vawser/Great-Rune's
/// decompiled talk scripts). Those flags say which weapons the menu lists.
pub const GAME_MENU_STORAGE: i32 = 5;
pub const GAME_MENU_SPIRIT_UPGRADE: i32 = 6;
pub const GAME_MENU_ASHES_OF_WAR: i32 = 7;
pub const GAME_MENU_PHYSICK: i32 = 8;
pub const GAME_MENU_FLASKS: i32 = 9;
pub const GAME_MENU_SMITHING: i32 = 10;
/// More grace screens and Enia (r165), arguments as the grace script
/// t000001000 passes them: Memorize spell = OpenMagicEquip(-1, -1) (28),
/// Great Runes = command 137, Alter garments = OpenTailoringShop(111000,
/// 111399) (142; the grace lists it only with Tailoring Tools 8163 or
/// Golden Tailoring Tools 8188 in the inventory). Enia's remembrance exchange
/// = OpenTranspositionShop(101898, 101949) (111; range from The Grand
/// Archives' cheat table, Finger Reader Enia "Power of Remembrance").
/// Tailoring rows need no flag except the boss garments (rows 111100-111106
/// and 111300-111306: Elden Lord, Radahn, Mohg, Maliketh, Malenia, Messmer,
/// Young Lion), whose eventFlag_forRelease is 60150, the Gold Sewing Needle's
/// unlock (ShopLineupParam read in game, r165). The button turns it on, so the
/// needle is not needed.
pub const GAME_MENU_SPELLS: i32 = 11;
pub const GAME_MENU_GREAT_RUNE: i32 = 12;
pub const GAME_MENU_GARMENTS: i32 = 13;
pub const GAME_MENU_REMEMBRANCE: i32 = 14;
/// Pass time as at a Site of Grace (r165): the grace script t000001000 runs
/// SetCurrentTime (134) with 0, 0, 0, 0, hours, minutes, seconds, 2.5, 0.75,
/// 2, 0, 0.75, 0.5, the time read from GetMorningHours/Minutes/Seconds
/// (219-221), GetNoon* (222-224) or GetNight* (225-227). Same here.
pub const GAME_MENU_TIME_MORNING: i32 = 15;
pub const GAME_MENU_TIME_NOON: i32 = 16;
pub const GAME_MENU_TIME_NIGHT: i32 = 17;
/// Flask upgrades as at a Site of Grace (r165), the steps of the grace script
/// t000001000 without its dialogs: x7 (a charge for Golden Seeds) and x6 (a
/// Sacred Tear for more healing), then x16 (the flasks of the current level
/// become full, up to their allocation). 18 is not used (the C++ side's
/// New screens switch sits between these and the screens).
pub const GAME_MENU_FLASK_CHARGE: i32 = 19;
pub const GAME_MENU_FLASK_POTENCY: i32 = 20;
/// Every gesture a player can earn alone (PLAYABLE_GESTURES), with one notice.
pub const GAME_MENU_GESTURES: i32 = 21;

const COMBINE_MENU_FLAG_AND_EVENT_FLAG: i32 = 49;
const SMITHING_EVENT_FLAG: i32 = 6001;
const SMITHING_MENU_FLAGS: [i32; 4] = [232, 233, 234, 235];
const OPEN_ENHANCE_SHOP: i32 = 24;
const OPEN_REPOSITORY: i32 = 30;
const OPEN_BUDDY_UPGRADE_MENU: i32 = 136;
const OPEN_EQUIPMENT_CHANGE_OF_PURPOSE_SHOP: i32 = 48;
const OPEN_PHYSICK_MENU: i32 = 130;
const OPEN_ESTUS_ALLOT_MENU: i32 = 105;
const OPEN_SOUL: i32 = 31;
const OPEN_CHARA_MAKE_MENU: i32 = 81;
const OPEN_REALLOCATE_ATTRIBUTES: i32 = 113;
const OPEN_REGULAR_SHOP: i32 = 22;
const OPEN_MAGIC_EQUIP: i32 = 28;
const OPEN_GREAT_RUNE_EQUIP_MENU: i32 = 137;
const OPEN_TAILORING_SHOP: i32 = 142;
const TAILORING_ROWS: (i32, i32) = (111000, 111399);
const GOLD_NEEDLE_FLAG: u32 = 60150;
const OPEN_TRANSPOSITION_SHOP: i32 = 111;
const SET_CURRENT_TIME: i32 = 134;
/// First of the three hours/minutes/seconds functions per time of day.
const GET_MORNING_HOURS: i32 = 219;
const ACQUIRE_GESTURE: i32 = 131;
const PLAYER_EQUIPMENT_QUANTITY_CHANGE: i32 = 52;
const REPLACE_TOOL: i32 = 59;
const ESTUS_ALLOCATION_UPDATE: i32 = 108;
const BONFIRE_ACTIVATION: i32 = 109;
const DOES_PLAYER_HAVE_ITEM: i32 = 16;
const COMPARE_PLAYER_INVENTORY_NUMBER: i32 = 47;
const GET_ESTUS_ALLOCATION: i32 = 109;
const GET_TOTAL_BONFIRE_LEVEL: i32 = 110;
const ITEM_GOODS: i32 = 3;
/// CompareType 4, as the grace script uses it: held >= value.
const AT_LEAST: i32 = 4;
const FLASK_FIRST: i32 = 1000;  // Flask of Crimson Tears +0; +50 Cerulean, +2 per level, +1 full
const GOLDEN_SEED: i32 = 10010;
const SACRED_TEAR: i32 = 10020;
/// Golden Seeds for the next charge by charges above the first four (x21).
const SEED_COST: [i32; 10] = [1, 1, 2, 2, 3, 3, 4, 4, 5, 5];
const MAX_FLASK_CHARGES: i32 = 14;
const MAX_FLASK_LEVEL: i32 = 12;
const REMEMBRANCE_ROWS: (i32, i32) = (101898, 101949);
/// begin << 32 | end, so a request never mixes two ranges.
static SHOP_RANGE: AtomicU64 = AtomicU64::new(0);
/// Frames a shop request has waited for the menu before it (F11) to close.
static SHOP_WAIT: AtomicI32 = AtomicI32::new(0);
/// The top in-game menu job, published by the frame task every frame so the
/// Hub never reads menu memory from its own thread (audit 2026-11-08).
static TOP_MENU_JOB: AtomicUsize = AtomicUsize::new(usize::MAX);
/// Frames to wait before the shop opens, so a talk menu that queued it (the
/// ERNativeUI F11 list) has closed first.
static SHOP_DELAY: AtomicI32 = AtomicI32::new(0);
/// Any talk id: the commands above don't read it.
const TALK_ID: i32 = 1000;

/// Pending request (GAME_MENU_*), 0 = none.
static REQUEST: AtomicI32 = AtomicI32::new(0);
/// Result of the last request: 0 none yet, 1 opened, 2 no character loaded,
/// 3 the game refused the command (see EzStateInvokeError), 4 another menu
/// stayed open (shop), 5 the player is dead, 6 other players in the world.
static LAST_RESULT: AtomicI32 = AtomicI32::new(0);
static INSTALL: Mutex<()> = Mutex::new(());
static INSTALLED: AtomicBool = AtomicBool::new(false);

/// The talk script lives as long as the game: the open menu keeps pointers to
/// its NPC menu state until it closes.
struct Opener(Option<Box<TalkScript>>);
// Only touched from the frame task.
unsafe impl Send for Opener {}
static OPENER: Mutex<Opener> = Mutex::new(Opener(None));

/// Queues a screen to open on the next game frame. Returns 1 when queued, 0
/// for an unknown kind or when the game's task scheduler isn't there yet.
#[unsafe(no_mangle)]
pub extern "C" fn nt_open_game_menu(kind: i32) -> u8 {
    let from_hotkey = kind & GAME_MENU_FROM_HOTKEY != 0;
    let kind = kind & !GAME_MENU_FROM_HOTKEY;
    let known = matches!(kind, GAME_MENU_MIRROR | GAME_MENU_LEVEL_UP | GAME_MENU_REBIRTH)
        || (GAME_MENU_STORAGE..=GAME_MENU_TIME_NIGHT).contains(&kind)
        || (GAME_MENU_FLASK_CHARGE..=GAME_MENU_GESTURES).contains(&kind);
    if !known {
        return 0;
    }
    REQUEST_FROM_HOTKEY.store(from_hotkey, Ordering::Release);
    queue_game_menu(kind)
}

/// Added to the kind by a hotkey: the screen opens only when no other menu is
/// open (r165). A hotkey pressed while another screen or its first-time
/// tutorial was open stacked the two, and closing them left a tutorial on
/// screen that no key closed (game stuck, in game test). From the F11 list
/// the screen opens over it, as before (that list counts as an open menu).
pub const GAME_MENU_FROM_HOTKEY: i32 = 0x100;
static REQUEST_FROM_HOTKEY: AtomicBool = AtomicBool::new(false);

/// Queues the item shop over ShopLineupParam rows begin..=end (same frame
/// task as the other screens).
#[unsafe(no_mangle)]
pub extern "C" fn nt_open_shop(begin: i32, end: i32) -> u8 {
    if begin <= 0 || end < begin {
        return 0;
    }
    SHOP_RANGE.store(((begin as u32 as u64) << 32) | end as u32 as u64, Ordering::Release);
    SHOP_DELAY.store(4, Ordering::Release);
    SHOP_WAIT.store(0, Ordering::Release);
    queue_game_menu(GAME_MENU_SHOP)
}

fn queue_game_menu(kind: i32) -> u8 {
    // The talk-script vtables come from the bindings' address tables.
    if supported_version(Program::current()).is_none() {
        return 0;
    }
    crate::game_menus::install_frame_task(&INSTALL, &INSTALLED, open_game_menu_task);
    if !INSTALLED.load(Ordering::Acquire) {
        return 0;
    }
    REQUEST.store(kind, Ordering::Release);
    1
}

/// Registers a FrameBegin task once. A try before the game's task manager
/// exists does not use up the attempt, so the caller can ask again (audit
/// 2026-11-08: with Once, one early failure disabled it for the session).
pub(crate) fn install_frame_task(lock: &Mutex<()>, installed: &AtomicBool, task: fn(&FD4TaskData)) {
    if installed.load(Ordering::Acquire) {
        return;
    }
    let _guard = lock.lock().unwrap_or_else(|poisoned| poisoned.into_inner());
    if installed.load(Ordering::Acquire) {
        return;
    }
    let Ok(task_imp) = (unsafe { CSTaskImp::instance() }) else {
        return;
    };
    let handle = task_imp.run_recurring(task, CSTaskGroupIndex::FrameBegin);
    std::mem::forget(handle);
    installed.store(true, Ordering::Release);
}

/// The main player's flasks, for F11 > Item Shop > Recover flasks: out[0] the
/// Flask of Crimson Tears row (full or empty, any level) or -1, out[1] the
/// Flask of Cerulean Tears, out[2] the Flask of Wondrous Physick, out[3] and
/// out[4] the HP / FP flask allotment the character keeps. Returns 0 when no
/// character is loaded. Read on the game thread (the talk menu callbacks).
#[unsafe(no_mangle)]
pub extern "C" fn nt_flask_state(out: *mut i32) -> u8 {
    if out.is_null() {
        return 0;
    }
    match std::panic::catch_unwind(flask_state) {
        Ok(Some(state)) => {
            unsafe { std::ptr::copy_nonoverlapping(state.as_ptr(), out, state.len()) };
            1
        }
        _ => 0,
    }
}

fn flask_state() -> Option<[i32; 5]> {
    let world = unsafe { WorldChrMan::instance() }.ok()?;
    let player = world.main_player.as_ref()?;
    let data = unsafe { player.player_game_data.as_ref() };
    let mut state = [-1, -1, -1, i32::from(data.max_hp_flask), i32::from(data.max_fp_flask)];
    for entry in data.equipment.equip_inventory_data.items_data.items() {
        if entry.item_id.category() != ItemCategory::Goods {
            continue;
        }
        let id = entry.item_id.param_id() as i32;
        match id {
            1000..=1025 => state[0] = id,
            1050..=1075 => state[1] = id,
            250 | 251 => state[2] = id,
            _ => {}
        }
    }
    Some(state)
}

/// Outcome of the last request, for the Hub's log.
#[unsafe(no_mangle)]
pub extern "C" fn nt_game_menu_last_result() -> i32 {
    LAST_RESULT.load(Ordering::Acquire)
}

fn open_game_menu_task(_: &FD4TaskData) {
    let top = std::panic::catch_unwind(read_top_menu_job).unwrap_or(usize::MAX);
    TOP_MENU_JOB.store(top, Ordering::Release);
    let kind = REQUEST.swap(0, Ordering::AcqRel);
    if kind == 0 {
        return;
    }
    if kind != GAME_MENU_SHOP && REQUEST_FROM_HOTKEY.load(Ordering::Acquire) && top != 0 && top != usize::MAX {
        LAST_RESULT.store(4, Ordering::Release);
        log_line(format_args!("game menu {kind}: another menu is open; not opened"));
        return;
    }
    if kind == GAME_MENU_SHOP {
        // Four frames for the F11 list to close, then wait (up to about five
        // seconds) until no other menu is open.
        let waiting = SHOP_DELAY.fetch_sub(1, Ordering::AcqRel) > 1
            || (top != 0 && top != usize::MAX && SHOP_WAIT.fetch_add(1, Ordering::AcqRel) < 300);
        if waiting {
            // keep it queued unless a newer request replaced it meanwhile
            let _ = REQUEST.compare_exchange(0, kind, Ordering::AcqRel, Ordering::Acquire);
            return;
        }
        if top != 0 && top != usize::MAX {
            LAST_RESULT.store(4, Ordering::Release);
            log_line(format_args!("game menu {kind}: another menu stayed open; not opened"));
            return;
        }
    }
    // A panic must not unwind into the game's task loop.
    if std::panic::catch_unwind(|| open_game_menu(kind)).is_err() {
        LAST_RESULT.store(3, Ordering::Release);
    }
}

/// The item shop opens sorted by item type, which groups items with a gap
/// between groups as the inventory does. Opening the shop sets the
/// "all items" sort (GameDataMan +0x60 = CSMenuSystemSaveLoad, +0x1440
/// sorts[20], index 12) to the game's default, so it is set right after the
/// open command, in the same frame, before the shop builds its list
/// (r157-test15: written earlier, it was overwritten with 0x80000068).
/// 0x80005141 = item type, ascending (the value Glorious Merchant, MIT,
/// documents). It stays the player's saved sort for that list.
fn set_shop_sort_by_type() {
    const MENU_SAVE_LOAD: usize = 0x60;
    const ALL_ITEMS_SORT: usize = 0x1440 + 12 * 4;
    const ITEM_TYPE_ASCENDING: u32 = 0x8000_5141;
    let Ok(game_data) = (unsafe { eldenring::cs::GameDataMan::instance() }) else {
        return;
    };
    let base = game_data as *const _ as *const u8;
    let menu = unsafe { base.add(MENU_SAVE_LOAD).cast::<usize>().read_unaligned() };
    if menu == 0 {
        return;
    }
    let sort = (menu + ALL_ITEMS_SORT) as *mut u32;
    let before = unsafe { sort.read_unaligned() };
    unsafe { sort.write_unaligned(ITEM_TYPE_ASCENDING) };
    log_line(format_args!("item shop sort: {before:#010x} -> {ITEM_TYPE_ASCENDING:#010x}"));
}

/// The game's top in-game menu job (CSPopupMenu +0xB0, as the ERNativeUI
/// talk menu reads it): 0 when no menu is open, usize::MAX when unknown. The
/// Hub polls it to put the armour shop's set layout back once it closes; the
/// value comes from the frame task (game thread), not from the Hub's thread.
#[unsafe(no_mangle)]
pub extern "C" fn nt_top_menu_job() -> usize {
    if !INSTALLED.load(Ordering::Acquire) {
        return usize::MAX;
    }
    TOP_MENU_JOB.load(Ordering::Acquire)
}

fn read_top_menu_job() -> usize {
    let Ok(man) = (unsafe { eldenring::cs::CSMenuManImp::instance() }) else {
        return usize::MAX;
    };
    let Some(popup) = man.popup_menu else {
        return usize::MAX;
    };
    unsafe { (popup.as_ptr() as *const u8).add(0xB0).cast::<usize>().read_unaligned() }
}

fn query(script: &mut TalkScript, id: i32, args: &[i32]) -> Option<i32> {
    let values: Vec<EzStateValue> = args.iter().map(|&a| EzStateValue::Int32(a)).collect();
    match script.env((id, values)) {
        Ok(value) => Some(value.into()),
        Err(error) => {
            log_line(format_args!("query {id} {args:?}: {error:?}"));
            None
        }
    }
}

fn command(script: &mut TalkScript, id: i32, args: &[i32]) -> Result<(), EzStateInvokeError> {
    let values: Vec<EzStateValue> = args.iter().map(|&a| EzStateValue::Int32(a)).collect();
    script.event((id, values))
}

fn has_goods(script: &mut TalkScript, item: i32) -> bool {
    query(script, DOES_PLAYER_HAVE_ITEM, &[ITEM_GOODS, item]) == Some(1)
}

fn holds_at_least(script: &mut TalkScript, item: i32, count: i32) -> bool {
    query(script, COMPARE_PLAYER_INVENTORY_NUMBER, &[ITEM_GOODS, item, AT_LEAST, count, 0]) == Some(1)
}

/// Level of the Crimson flask held (x17), or None without one.
fn flask_level(script: &mut TalkScript) -> Option<i32> {
    (0..=MAX_FLASK_LEVEL).find(|level| {
        let empty = FLASK_FIRST + level * 2;
        has_goods(script, empty) || has_goods(script, empty + 1)
    })
}

/// x16/x18: both flasks of this level full, as many as their allocation.
fn refill_flasks(script: &mut TalkScript, level: i32) -> Result<(), EzStateInvokeError> {
    for mode in 0..2 {
        let Some(allocation) = query(script, GET_ESTUS_ALLOCATION, &[mode]) else { continue };
        if allocation <= 0 {
            continue;
        }
        let empty = FLASK_FIRST + mode * 50 + level * 2;
        if !has_goods(script, empty) && !has_goods(script, empty + 1) {
            continue;
        }
        if has_goods(script, empty) {
            command(script, REPLACE_TOOL, &[empty, empty + 1, 1])?;
        }
        for _ in 0..32 {
            if holds_at_least(script, empty + 1, allocation) {
                break;
            }
            command(script, PLAYER_EQUIPMENT_QUANTITY_CHANGE, &[ITEM_GOODS, empty + 1, 1])?;
        }
    }
    Ok(())
}

/// x7: one more Crimson charge for Golden Seeds.
fn flask_charge(script: &mut TalkScript) -> Result<(), EzStateInvokeError> {
    let crimson = query(script, GET_ESTUS_ALLOCATION, &[0]).unwrap_or(-1);
    let cerulean = query(script, GET_ESTUS_ALLOCATION, &[1]).unwrap_or(-1);
    let Some(level) = flask_level(script) else {
        log_line(format_args!("flask charge: no Flask of Crimson Tears"));
        return Ok(());
    };
    let total = crimson + cerulean;
    if crimson < 0 || cerulean < 0 || total >= MAX_FLASK_CHARGES {
        log_line(format_args!("flask charge: {crimson}+{cerulean} charges; at the maximum"));
        return Ok(());
    }
    let cost = SEED_COST[(total - 4).clamp(0, 9) as usize];
    if !holds_at_least(script, GOLDEN_SEED, cost) {
        log_line(format_args!("flask charge: needs {cost} Golden Seed(s)"));
        return Ok(());
    }
    // The upgrade first, the payment after: a failed command never takes
    // the items without giving the upgrade (audit 5-12 b).
    command(script, ESTUS_ALLOCATION_UPDATE, &[crimson + 1, 0])?;
    command(script, PLAYER_EQUIPMENT_QUANTITY_CHANGE, &[ITEM_GOODS, GOLDEN_SEED, -cost])?;
    refill_flasks(script, level)?;
    log_line(format_args!("flask charge: {crimson}+{cerulean} -> {}+{cerulean} for {cost} seed(s)", crimson + 1));
    Ok(())
}

/// x6, x19/x20: a Sacred Tear raises the flasks one level.
fn flask_potency(script: &mut TalkScript) -> Result<(), EzStateInvokeError> {
    let Some(level) = flask_level(script) else {
        log_line(format_args!("flask potency: no Flask of Crimson Tears"));
        return Ok(());
    };
    let total = query(script, GET_TOTAL_BONFIRE_LEVEL, &[]).unwrap_or(-1);
    if level >= MAX_FLASK_LEVEL || !(1..=13).contains(&total) {
        log_line(format_args!("flask potency: flask +{level}, level {total}; at the maximum"));
        return Ok(());
    }
    // The grace keeps the level as flask level + 1; anything else (an edited
    // save) would make a flask id that does not exist (audit 5-12).
    if total != level + 1 {
        log_line(format_args!("flask potency: flask +{level} but level {total}; nothing changed"));
        return Ok(());
    }
    if !holds_at_least(script, SACRED_TEAR, 1) {
        log_line(format_args!("flask potency: needs a Sacred Tear"));
        return Ok(());
    }
    command(script, BONFIRE_ACTIVATION, &[total + 1])?;
    let new_level = level + 1;
    for mode in 0..2 {
        for full in 0..2 {
            let old = FLASK_FIRST + mode * 50 + level * 2 + full;
            if has_goods(script, old) {
                command(script, REPLACE_TOOL, &[old, FLASK_FIRST + mode * 50 + full + 2 * new_level, 1])?;
            }
        }
    }
    // Paid once the flasks are replaced (audit 5-12 b).
    command(script, PLAYER_EQUIPMENT_QUANTITY_CHANGE, &[ITEM_GOODS, SACRED_TEAR, -1])?;
    refill_flasks(script, new_level)?;
    log_line(format_args!("flask potency: +{level} -> +{new_level}"));
    Ok(())
}

/// Gestures any player can earn alone (GestureParam ids). Left out:
/// 55, 96, 110 (cut), The Ring 108/109 and Ring of Miquella 113/116 (pre-order
/// bonuses, otherwise only shared by a boss kill with a pre-order owner).
/// 111 May the Best Win, 112 The Two Fingers, 114 Let Us Go Together,
/// 115 O Mother are the DLC ones found in the world.
const PLAYABLE_GESTURES: [u32; 50] = [
    0, 1, 2, 3, 4, 5, 6, 7, 8, 9, 10, 20, 21, 22, 23, 24, 25, 30, 40, 41,
    50, 51, 52, 53, 54, 60, 70, 71, 72, 73, 80, 90, 91, 92, 93, 94, 95, 97, 98,
    100, 101, 102, 103, 104, 105, 106, 111, 112, 114, 115,
];

/// GestureGameData (2.7): the pointer right after PlayerGameData.storage; at
/// +8, 64 slots of `gesture id * 2 | owned`, -2 when empty (read in game
/// 2026-12-05: the 57 GestureParam rows in id order).
const GESTURE_SLOTS: usize = 64;

/// The first slot, or None when the table does not look as expected. Game
/// memory the game also writes (AcquireGesture): only raw pointers and
/// volatile accesses, no Rust references to it (audit 5-12).
fn gesture_slots() -> Option<*mut i32> {
    let world = unsafe { eldenring::cs::WorldChrMan::instance() }.ok()?;
    let player = world.main_player.as_deref()?;
    let game_data = unsafe { player.player_game_data.as_ref() };
    let field = game_data as *const _ as usize
        + std::mem::offset_of!(eldenring::cs::PlayerGameData, storage)
        + std::mem::size_of::<usize>();
    let object = unsafe { std::ptr::read_volatile(field as *const usize) };
    if object == 0 {
        return None;
    }
    let first = (object + 8) as *mut i32;
    // Every slot a gesture entry or empty, and Bow (0) in the first one.
    let slot = |i: usize| unsafe { std::ptr::read_volatile(first.add(i)) };
    let sane = (slot(0) >> 1) == 0 && (0..GESTURE_SLOTS).all(|i| slot(i) == -2 || (0..=511).contains(&slot(i)));
    sane.then_some(first)
}

/// Marks every playable gesture owned in place, without the game's "NEW"
/// box for each, then has the game give the last one so a single box shows.
/// Returns the gestures added.
fn unlock_gestures(script: &mut TalkScript) -> usize {
    let Some(first) = gesture_slots() else {
        log_line(format_args!("gestures: gesture data not found; nothing changed"));
        return 0;
    };
    let read = |i: usize| unsafe { std::ptr::read_volatile(first.add(i)) };
    let mark_owned = |i: usize| unsafe { std::ptr::write_volatile(first.add(i), read(i) | 1) };
    let mut added: Vec<u32> = Vec::new();
    let mut last: Option<usize> = None;
    for i in 0..GESTURE_SLOTS {
        let value = read(i);
        if value < 0 || value & 1 == 1 {
            continue;
        }
        let id = (value >> 1) as u32;
        if !PLAYABLE_GESTURES.contains(&id) {
            continue;
        }
        if let Some(previous) = last.replace(i) {
            mark_owned(previous);
        }
        added.push(id);
    }
    if let Some(i) = last {
        let id = read(i) >> 1;
        if command(script, ACQUIRE_GESTURE, &[id]).is_err() {
            mark_owned(i);
        }
    }
    log_line(format_args!("gestures added: {added:?}"));
    added.len()
}

/// Turns on the Gold Sewing Needle's tailoring flag (see GAME_MENU_SPELLS).
fn unlock_gold_needle_garments() {
    let Ok(flags) = (unsafe { eldenring::cs::CSEventFlagMan::instance_mut() }) else {
        log_line(format_args!("garments: no event flag manager"));
        return;
    };
    let was = flags.virtual_memory_flag.get_flag(GOLD_NEEDLE_FLAG);
    if !was {
        flags.virtual_memory_flag.set_flag(GOLD_NEEDLE_FLAG, true);
    }
    let now = flags.virtual_memory_flag.get_flag(GOLD_NEEDLE_FLAG);
    log_line(format_args!("garments: flag {GOLD_NEEDLE_FLAG} was {was}, now {now}"));
}

fn open_game_menu(kind: i32) {
    let Ok(world_chr_man) = (unsafe { WorldChrMan::instance() }) else {
        LAST_RESULT.store(2, Ordering::Release);
        return;
    };
    let Some(player) = world_chr_man.main_player.as_ref() else {
        LAST_RESULT.store(2, Ordering::Release);
        return;
    };
    // Not while dead (the menu would run over the death sequence), and the
    // mirror, level up and rebirth not with other players in the world, as
    // the game itself never offers them then (audit 2026-11-08).
    if player.chr_ins.modules.data.hp <= 0 {
        LAST_RESULT.store(5, Ordering::Release);
        log_line(format_args!("game menu {kind}: the player is dead; not opened"));
        return;
    }
    if kind != GAME_MENU_SHOP && world_chr_man.player_chr_set.characters().count() > 1 {
        LAST_RESULT.store(6, Ordering::Release);
        log_line(format_args!("game menu {kind}: other players are in the world; not opened"));
        return;
    }
    let handle = player.chr_ins.field_ins_handle;
    // a panic while it was held must not disable the menus for good
    let mut opener = OPENER.lock().unwrap_or_else(|poisoned| poisoned.into_inner());
    let script = opener
        .0
        .get_or_insert_with(|| Box::new(TalkScript::new(BlockId::none(), TALK_ID, handle)));
    script.npc_talk.base.field_ins_handle = handle;
    let result = match kind {
        GAME_MENU_MIRROR => script.event((OPEN_CHARA_MAKE_MENU, [EzStateValue::Int32(1)])),
        GAME_MENU_LEVEL_UP => script.event(OPEN_SOUL),
        GAME_MENU_REBIRTH => script.event(OPEN_REALLOCATE_ATTRIBUTES),
        GAME_MENU_STORAGE => script.event(OPEN_REPOSITORY),
        GAME_MENU_SPIRIT_UPGRADE => script.event(OPEN_BUDDY_UPGRADE_MENU),
        GAME_MENU_ASHES_OF_WAR => script.event(OPEN_EQUIPMENT_CHANGE_OF_PURPOSE_SHOP),
        GAME_MENU_PHYSICK => script.event(OPEN_PHYSICK_MENU),
        GAME_MENU_FLASKS => script.event(OPEN_ESTUS_ALLOT_MENU),
        GAME_MENU_SPELLS => script.event((OPEN_MAGIC_EQUIP, [EzStateValue::Int32(-1), EzStateValue::Int32(-1)])),
        GAME_MENU_GREAT_RUNE => script.event(OPEN_GREAT_RUNE_EQUIP_MENU),
        GAME_MENU_GARMENTS => {
            unlock_gold_needle_garments();
            script.event((
                OPEN_TAILORING_SHOP,
                [EzStateValue::Int32(TAILORING_ROWS.0), EzStateValue::Int32(TAILORING_ROWS.1)],
            ))
        }
        GAME_MENU_REMEMBRANCE => script.event((
            OPEN_TRANSPOSITION_SHOP,
            [EzStateValue::Int32(REMEMBRANCE_ROWS.0), EzStateValue::Int32(REMEMBRANCE_ROWS.1)],
        )),
        GAME_MENU_TIME_MORNING | GAME_MENU_TIME_NOON | GAME_MENU_TIME_NIGHT => {
            let first = GET_MORNING_HOURS + 3 * (kind - GAME_MENU_TIME_MORNING);
            let mut hms = [0i32; 3];
            for (i, slot) in hms.iter_mut().enumerate() {
                match script.env(first + i as i32) {
                    Ok(EzStateValue::Int32(value)) => *slot = value,
                    Ok(EzStateValue::Float32(value)) => *slot = value as i32,
                    other => {
                        LAST_RESULT.store(3, Ordering::Release);
                        log_line(format_args!("game menu {kind}: time query {}: {other:?}", first + i as i32));
                        return;
                    }
                }
            }
            log_line(format_args!("game menu {kind}: time {:02}:{:02}:{:02}", hms[0], hms[1], hms[2]));
            let int = EzStateValue::Int32;
            let float = EzStateValue::Float32;
            script.event((
                SET_CURRENT_TIME,
                [
                    int(0), int(0), int(0), int(0), int(hms[0]), int(hms[1]), int(hms[2]),
                    float(2.5), float(0.75), int(2), int(0), float(0.75), float(0.5),
                ],
            ))
        }
        GAME_MENU_FLASK_CHARGE => flask_charge(script),
        GAME_MENU_FLASK_POTENCY => flask_potency(script),
        GAME_MENU_GESTURES => {
            let count = unlock_gestures(script);
            log_line(format_args!("game menu {kind}: {count} gesture(s) added"));
            Ok(())
        }
        GAME_MENU_SMITHING => {
            for flag in SMITHING_MENU_FLAGS {
                let set = script.event((
                    COMBINE_MENU_FLAG_AND_EVENT_FLAG,
                    [EzStateValue::Int32(SMITHING_EVENT_FLAG), EzStateValue::Int32(flag)],
                ));
                if let Err(error) = set {
                    log_line(format_args!("game menu {kind}: menu flag {flag}: {error:?}"));
                }
            }
            script.event((OPEN_ENHANCE_SHOP, [EzStateValue::Int32(0)]))
        }
        GAME_MENU_SHOP => {
            let range = SHOP_RANGE.load(Ordering::Acquire);
            script.event((
                OPEN_REGULAR_SHOP,
                [EzStateValue::Int32((range >> 32) as u32 as i32), EzStateValue::Int32(range as u32 as i32)],
            ))
        }
        _ => return,
    };
    if kind == GAME_MENU_SHOP && result.is_ok() {
        set_shop_sort_by_type();
    }
    LAST_RESULT.store(if result.is_ok() { 1 } else { 3 }, Ordering::Release);
    log_line(format_args!("game menu {kind}: {result:?}"));
}
