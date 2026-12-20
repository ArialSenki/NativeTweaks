//! The talk menu (F11): the game's own talk-list dialog (as a
//! merchant's), driven from Rust through TalkScript (fromsoftware-rs
//! examples/invoke-esd) with our own texts (texts.rs). It works without
//! ERNativeUI: every setting of a spawn, and lists of every character by
//! type or by the zone of the maps where it is placed, a page at a time.
//! Every choice reopens a page, except Leave.

use eldenring::{
    cs::{BlockId, EzStateInvokeError, FieldInsHandle, MenuType, TalkScript},
    ez_state::EzStateValue,
};

use crate::{
    arena::{OneAct, SpawnedRow, Template},
    catalog,
    config::{self, AiMode, Config, Formation, Placement},
    hotkeys, log, texts,
};

const SHOW_SHOP_MESSAGE: i32 = 10;
const ADD_TALK_LIST_DATA: i32 = 19;
const CLEAR_TALK_LIST_DATA: i32 = 20;
const GET_TALK_LIST_MENU_RESULT: i32 = 23;
const CHECK_SPECIFIC_PERSON_GENERIC_DIALOG_IS_OPEN: i32 = 58;
const CHECK_SPECIFIC_PERSON_MENU_IS_OPEN: i32 = 59;
/// The game's "Leave" text, used when our texts are unavailable.
const MSG_LEAVE: i32 = 20000009;
/// Characters per page of a group list.
const PER_PAGE: usize = 20;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Page {
    Main,
    /// A page of settings (the same sections as the NativeTweaks tab).
    Settings(Section),
    Pick,
    /// Types of character of a place (bosses, enemies...), with counts.
    Kinds(Scope),
    Areas,
    /// The zones of an area.
    Zones(usize),
    /// A list, page n.
    List(ListKind, usize),
    /// Every hotkey.
    Hotkeys,
    /// One hotkey (hotkeys::ACTIONS index).
    Hotkey(usize),
    /// The spawned characters.
    Spawned,
    /// One spawned character (Spawned::id).
    One(u32),
    /// The parts of a spawned character's model.
    Parts(u32),
    /// The equipment of a spawned human (which piece costs what).
    Equip(u32),
    /// Groups and fights.
    Fight,
    Favorites,
    Presets,
    /// One preset (index in presets::presets()).
    Preset(usize),
}

/// The settings pages, in the order both menus show them.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Section {
    /// How many, where, distance, formation, facing, the spawn point.
    Where,
    /// Side, AI, allies following you.
    Behaviour,
    /// Health, damage, NG+ scaling, size, boss bar.
    Health,
    /// How lists show characters, saving the settings.
    Advanced,
}

/// Where a list looks.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Scope {
    /// The whole game.
    All,
    /// Every zone of an area.
    Area(usize),
    /// One zone.
    Zone(u16),
}

impl Scope {
    fn name(self) -> &'static str {
        match self {
            Scope::All => "the game",
            Scope::Area(a) => catalog::areas().get(a).copied().unwrap_or(""),
            Scope::Zone(z) => catalog::zones().get(z as usize).map_or("", |z| z.name),
        }
    }

    /// The page Back returns to from its types.
    fn parent(self) -> Page {
        match self {
            Scope::All => Page::Pick,
            Scope::Area(a) => Page::Zones(a),
            Scope::Zone(z) => Page::Zones(area_of(z)),
        }
    }
}

/// What a list shows: a place and a type of catalog::TYPES (None = all,
/// sorted by type).
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct ListKind {
    pub scope: Scope,
    pub kind: Option<usize>,
}

impl ListKind {
    fn filter(self, all: bool) -> catalog::Filter {
        let mut f = catalog::Filter { all, kind: self.kind, ..Default::default() };
        match self.scope {
            Scope::All => {}
            Scope::Area(a) => f.area = Some(a),
            Scope::Zone(z) => f.zone = Some(z),
        }
        f
    }
}

fn area_of(zone: u16) -> usize {
    let name = catalog::zones().get(zone as usize).map_or("", |z| z.area);
    catalog::areas().iter().position(|a| *a == name).unwrap_or(0)
}

/// What a dialog choice asks for; lib.rs runs it.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Choice {
    Spawn,
    Count,
    Placement,
    Ai,
    Team,
    Repeat,
    RemoveLast,
    Reset,
    RemoveAll,
    Formation,
    Distance,
    Face,
    Health,
    InfiniteHp,
    Invulnerable,
    SavePoint,
    Follow,
    Looks,
    BuddyAi,
    ShowAll,
    SaveIni,
    PickNearest,
    PickRecent(usize),
    PickHit(usize),
    /// NpcParam id and AI (0 = the id) from a group list.
    /// A listed character: NpcParam id, AI, and the side of its variant.
    PickListed(u32, u32, config::Team),
    OpenSection(Section),
    OpenPick,
    OpenKinds(Scope),
    OpenAreas,
    OpenZones(usize),
    /// A list, page to show.
    Turn(ListKind, usize),
    OpenHotkeys,
    OpenHotkey(usize),
    OpenSpawned,
    OpenOne(u32),
    /// The model parts page of a spawned character.
    OpenParts(u32),
    /// The equipment page of a spawned human.
    OpenEquip(u32),
    OpenFight,
    /// Group of the next spawns: none, A, B.
    Group,
    Fight,
    /// The fight to the characters already spawned.
    ApplyFight,
    DamageTaken,
    BossBar,
    KeepBodies,
    Scaling,
    Size,
    OpenFavorites,
    OpenPresets,
    OpenPreset(usize),
    /// The chosen character: into the favourites, or out of them.
    FavoriteToggle,
    /// The current choice and spawn settings become a preset.
    SavePreset,
    PresetSpawn(usize),
    PresetLoad(usize),
    PresetDelete(usize),
    /// An action on one spawned character (Spawned::id).
    One(u32, OneAct),
    /// The menu closes and the next keys pressed become this hotkey.
    Capture(usize),
    /// This hotkey: none.
    Unbind(usize),
    HotkeysOn,
    HotkeysDefault,
    Back,
    Leave,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum State {
    Idle,
    Enter(Page),
    Open(Page),
}

pub struct Dialog {
    talk: Option<Box<TalkScript>>,
    state: State,
    entries: Vec<Choice>,
}

unsafe impl Send for Dialog {}

impl Default for Dialog {
    fn default() -> Self {
        Dialog { talk: None, state: State::Idle, entries: Vec::new() }
    }
}

pub struct View<'a> {
    pub cfg: &'a Config,
    pub spawned: usize,
    pub recent: &'a [Template],
    /// Results of the last name search in the menu.
    pub hits: &'a [String],
    pub has_last: bool,
    pub describe: &'a dyn Fn(&Template) -> String,
    /// The spawned characters, as the frame task last saw them.
    pub rows: &'a [SpawnedRow],
    pub favorites: &'a [crate::presets::Favorite],
    /// The game's NG+ scaling rows: SpEffect id, health and attack rates.
    pub scalings: &'a [(i32, f32, f32)],
    /// Names of the presets.
    pub presets: &'a [String],
}

fn template_of(id: u32) -> Template {
    let id = id as i32;
    Template { chr_id: Config::resolve_chr_id(id, 0), npc_param_id: id, think_id: 0, chara_init_id: -1 }
}

fn ai_name(ai: AiMode) -> &'static str {
    match ai {
        AiMode::Active => "active",
        AiMode::Paused => "paused",
        AiMode::Still => "still",
    }
}

fn health(r: &SpawnedRow) -> String {
    if r.dead {
        "dead".to_string()
    } else {
        format!("{} %", (r.hp as i64 * 100 / r.max_hp.max(1) as i64).clamp(0, 100))
    }
}

fn placement_name(p: Placement) -> &'static str {
    match p {
        Placement::Front => "in front of me",
        Placement::Player => "on me",
        Placement::Target => "on my target",
        Placement::Saved => "on the saved point",
        Placement::Random => "at random around me",
    }
}

fn on_off(b: bool) -> &'static str {
    if b { "on" } else { "off" }
}

pub fn next_count(n: u32) -> u32 {
    match n {
        0..=1 => 2,
        2 => 3,
        3..=4 => 5,
        5..=9 => 10,
        10..=19 => 20,
        _ => 1,
    }
}

pub fn next_placement(p: Placement) -> Placement {
    match p {
        Placement::Front => Placement::Player,
        Placement::Player => Placement::Target,
        Placement::Target => Placement::Saved,
        Placement::Saved => Placement::Random,
        Placement::Random => Placement::Front,
    }
}

pub fn next_formation(f: Formation) -> Formation {
    match f {
        Formation::Line => Formation::Circle,
        Formation::Circle => Formation::Grid,
        Formation::Grid => Formation::Line,
    }
}

pub fn next_distance(d: f32) -> f32 {
    [2.0, 5.0, 10.0, 15.0, 20.0, 30.0].into_iter().find(|x| *x > d + 0.01).unwrap_or(1.0)
}

pub fn next_damage_taken(p: u32) -> u32 {
    [100, 50, 25, 0, 150, 200, 400].iter().skip_while(|x| **x != p).nth(1).copied().unwrap_or(100)
}

pub fn next_size(p: u32) -> u32 {
    [100, 150, 200, 300, 50, 75].iter().skip_while(|x| **x != p).nth(1).copied().unwrap_or(100)
}

/// The next scaling row after `id` (0 = none), then none again.
pub fn next_scaling(id: i32, rows: &[(i32, f32, f32)]) -> i32 {
    match rows.iter().position(|r| r.0 == id) {
        Some(i) => rows.get(i + 1).map_or(0, |r| r.0),
        None if id == 0 => rows.first().map_or(0, |r| r.0),
        None => 0,
    }
}

fn scaling_name(id: i32, rows: &[(i32, f32, f32)]) -> String {
    match rows.iter().find(|r| r.0 == id) {
        _ if id == 0 => "none".to_string(),
        Some((_, hp, atk)) => format!("x{hp:.2} health, x{atk:.2} attack (NG+ row {id})"),
        None => format!("SpEffect {id}"),
    }
}

pub fn next_follow(d: f32) -> f32 {
    [10.0, 20.0, 30.0, 50.0].into_iter().find(|x| *x > d + 0.01).unwrap_or(0.0)
}

pub fn next_health(p: u32) -> u32 {
    match p {
        100.. => 10,
        75.. => 100,
        50.. => 75,
        25.. => 50,
        _ => 25,
    }
}

/// "Looks" (CharaInitParam) for the chosen character, when its rows have
/// several (Millicent with and without her prosthesis...).
fn looks_row(c: &Config) -> Option<(Choice, String)> {
    if c.npc_param_id <= 0 {
        return None;
    }
    let looks = crate::catalog::looks_of(c.npc_param_id as u32);
    // Once per character: what the menu found.
    static LOGGED: std::sync::atomic::AtomicI32 = std::sync::atomic::AtomicI32::new(0);
    if LOGGED.swap(c.npc_param_id, std::sync::atomic::Ordering::Relaxed) != c.npc_param_id {
        crate::log(format!(
            "talk menu: npc {} has {} looks: {:?}",
            c.npc_param_id,
            looks.len(),
            looks.iter().map(|l| l.0).collect::<Vec<_>>()
        ));
    }
    if looks.len() < 2 {
        return None;
    }
    let label = match looks.iter().position(|l| l.0 == c.chara_init_id) {
        Some(i) => format!(
            "Looks: {} of {}{} (CharaInit {})",
            i + 1,
            looks.len(),
            if looks[i].1.is_empty() { String::new() } else { format!(", as in {}", looks[i].1) },
            looks[i].0
        ),
        None => format!("Looks: as in the game ({} to choose from)", looks.len()),
    };
    Some((Choice::Looks, label))
}

impl Dialog {
    pub fn is_open(&self) -> bool {
        self.state != State::Idle
    }

    pub fn open(&mut self) {
        self.open_at(Page::Main);
    }

    pub fn open_at(&mut self, page: Page) {
        if self.state == State::Idle {
            self.state = State::Enter(page);
        }
    }

    pub fn close(&mut self) {
        self.state = State::Idle;
        texts::unhook();
    }

    pub fn rows(page: Page, v: &View) -> Vec<(Choice, String)> {
        let c = v.cfg;
        match page {
            Page::Main => {
                let what = if c.npc_param_id > 0 {
                    (v.describe)(&Template {
                        chr_id: Config::resolve_chr_id(c.npc_param_id, c.chr_id),
                        npc_param_id: c.npc_param_id,
                        think_id: c.think_id,
                        chara_init_id: c.chara_init_id,
                    })
                } else {
                    "a copy of the nearest enemy".to_string()
                };
                let mut r = vec![
                    (Choice::Spawn, format!("Spawn {}{what}", if c.count > 1 { format!("{} x ", c.count) } else { String::new() })),
                    (Choice::OpenPick, "Choose what to spawn...".to_string()),
                ];
                if let Some(row) = looks_row(c) {
                    r.push(row);
                }
                if v.has_last {
                    r.push((Choice::Repeat, "Spawn the last one again".to_string()));
                }
                r.extend([
                    (
                        Choice::OpenSection(Section::Where),
                        format!("Where and how many... ({}, {})", c.count, placement_name(c.placement)),
                    ),
                    (
                        Choice::OpenSection(Section::Behaviour),
                        format!("Side and behaviour... (side {}, AI {})", c.team.name(), ai_name(c.ai)),
                    ),
                    (Choice::OpenSection(Section::Health), "Health and damage...".to_string()),
                    (
                        Choice::OpenFight,
                        if c.fight == config::Fight::Off {
                            format!("Groups and fights... (group {})", config::group_name(c.group))
                        } else {
                            format!("Groups and fights... ({}, group {})", c.fight.name(), config::group_name(c.group))
                        },
                    ),
                ]);
                // Removing and resetting are on its page: the game's list
                // shows about 12 rows at once.
                if v.spawned > 0 {
                    r.push((Choice::OpenSpawned, format!("Spawned characters ({}): remove, reset...", v.spawned)));
                }
                r.push((Choice::OpenHotkeys, "Hotkeys...".to_string()));
                r.push((Choice::OpenSection(Section::Advanced), "Advanced...".to_string()));
                r.push((Choice::Leave, "Leave".to_string()));
                r
            }
            Page::Settings(Section::Where) => vec![
                (Choice::Count, format!("How many: {}", c.count)),
                (Choice::Placement, format!("Where: {}", placement_name(c.placement))),
                (Choice::Distance, format!("Distance: {} m", c.distance)),
                (
                    Choice::Formation,
                    format!(
                        "Formation: {}",
                        match c.formation {
                            Formation::Line => "line",
                            Formation::Circle => "circle",
                            Formation::Grid => "grid",
                        }
                    ),
                ),
                (Choice::Face, format!("Turn towards me: {}", on_off(c.face_player))),
                (Choice::SavePoint, "Save my position as the spawn point".to_string()),
                (Choice::Back, "Back".to_string()),
            ],
            Page::Settings(Section::Behaviour) => vec![
                (Choice::Team, format!("Side: {}", c.team.name())),
                (Choice::Ai, format!("AI: {}", ai_name(c.ai))),
                (Choice::BuddyAi, format!("Allies follow you and fight like spirit ashes: {}", on_off(c.buddy_ai))),
                (
                    Choice::Follow,
                    if c.follow_distance > 0.0 {
                        format!("Allies left behind catch up: beyond {} m, out of sight", c.follow_distance)
                    } else {
                        "Allies left behind catch up: off".to_string()
                    },
                ),
                (Choice::Back, "Back".to_string()),
            ],
            Page::Settings(Section::Health) => vec![
                (Choice::Health, format!("Health at spawn: {} %", c.hp_percent)),
                (Choice::InfiniteHp, format!("Infinite health: {}", on_off(c.infinite_hp))),
                (Choice::Invulnerable, format!("Invulnerable: {}", on_off(c.invulnerable))),
                (Choice::DamageTaken, format!("Damage they take: {} %", c.damage_taken)),
                (Choice::Scaling, format!("NG+ scaling: {}", scaling_name(c.scaling, v.scalings))),
                (Choice::Size, format!("Size: {} % (looks only)", c.size)),
                (Choice::BossBar, format!("Boss health bar for bosses: {} (experimental)", on_off(c.boss_bar))),
                (Choice::KeepBodies, format!("Spawned bodies stay: {}", on_off(c.keep_bodies))),
                (Choice::Back, "Back".to_string()),
            ],
            Page::Settings(Section::Advanced) => vec![
                (
                    Choice::ShowAll,
                    format!(
                        "Lists and search: {}",
                        if c.search_all { "every row of the game" } else { "each character as boss, enemy, ally, NPC" }
                    ),
                ),
                (Choice::SaveIni, "Save these settings to NpcSpawner.ini".to_string()),
                (Choice::Back, "Back".to_string()),
            ],
            Page::Hotkeys => {
                let mut r = Vec::new();
                r.push((Choice::HotkeysOn, format!("Hotkeys: {}", on_off(c.hotkeys_on))));
                for (i, (_, label)) in hotkeys::ACTIONS.iter().enumerate() {
                    if i == hotkeys::DUMP && !c.research {
                        continue;
                    }
                    let note = if i == hotkeys::TALK_MENU && crate::talk::registered() {
                        " (off: F11 menu)"
                    } else {
                        ""
                    };
                    r.push((Choice::OpenHotkey(i), format!("{label}: {}{note}", c.hotkeys[i].name())));
                }
                r.push((Choice::HotkeysDefault, "All back to the defaults".to_string()));
                r.push((Choice::Back, "Back".to_string()));
                r
            }
            Page::Fight => vec![
                (Choice::Group, format!("Group of the next spawns: {}", config::group_name(c.group))),
                (Choice::Fight, format!("Fight: {}", c.fight.name())),
                (Choice::ApplyFight, "Apply it to the characters already spawned".to_string()),
                (Choice::Back, "Back".to_string()),
            ],
            Page::Favorites => {
                let mut r: Vec<(Choice, String)> = v
                    .favorites
                    .iter()
                    .map(|f| (Choice::PickListed(f.id, f.think, config::Team::AsSpawned), (v.describe)(&template_of(f.id))))
                    .collect();
                r.push((Choice::Back, "Back".to_string()));
                r
            }
            Page::Presets => {
                let mut r: Vec<(Choice, String)> =
                    v.presets.iter().enumerate().map(|(i, n)| (Choice::OpenPreset(i), format!("{n}..."))).collect();
                r.push((Choice::Back, "Back".to_string()));
                r
            }
            Page::Preset(i) => {
                let Some(name) = v.presets.get(i) else {
                    return vec![(Choice::OpenPresets, "Back to the presets".to_string()), (Choice::Back, "Back".to_string())];
                };
                vec![
                    (Choice::PresetSpawn(i), format!("Spawn {name}")),
                    (Choice::PresetLoad(i), "Use its settings (without spawning)".to_string()),
                    (Choice::PresetDelete(i), "Delete this preset".to_string()),
                    (Choice::Back, "Back".to_string()),
                ]
            }
            Page::Spawned => {
                let mut r: Vec<(Choice, String)> = Vec::new();
                if v.spawned > 0 {
                    r.push((Choice::RemoveLast, "Remove the last one".to_string()));
                    r.push((Choice::Reset, format!("Reset all: heal them, back to where they appeared ({})", v.spawned)));
                }
                r.extend(v
                    .rows
                    .iter()
                    .take(60)
                    .enumerate()
                    .map(|(n, row)| {
                        (
                            Choice::OpenOne(row.id),
                            format!(
                                "{}. {}{}: {}, {}, AI {}",
                                n + 1,
                                (v.describe)(&row.template),
                                if row.group > 0 { format!(" [{}]", config::group_name(row.group)) } else { String::new() },
                                health(row),
                                row.team.name(),
                                ai_name(row.ai)
                            ),
                        )
                    }),
                );
                if v.spawned > 0 {
                    r.push((Choice::RemoveAll, "Remove all".to_string()));
                }
                r.push((Choice::Back, "Back".to_string()));
                r
            }
            Page::One(id) => {
                let Some(row) = v.rows.iter().find(|r| r.id == id) else {
                    return vec![
                        (Choice::Back, "No longer spawned: back".to_string()),
                    ];
                };
                let name = (v.describe)(&row.template);
                vec![
                    (Choice::One(id, OneAct::Bring), format!("Bring {name} in front of me")),
                    (
                        Choice::One(id, OneAct::Heal),
                        if row.dead {
                            "Spawn it again (it is dead)".to_string()
                        } else {
                            format!("Heal it (health {})", health(row))
                        },
                    ),
                    (Choice::One(id, OneAct::NextAi), format!("AI: {}", ai_name(row.ai))),
                    (Choice::One(id, OneAct::NextTeam), format!("Side: {} (changing it spawns it again)", row.team.name())),
                    (Choice::One(id, OneAct::NextGroup), format!("Group: {}", config::group_name(row.group))),
                    (Choice::One(id, OneAct::Remove), "Remove it".to_string()),
                ]
                .into_iter()
                .chain(
                    (row.mask.is_some() && !crate::catalog::model_parts(row.template.chr_id.max(0) as u32).is_empty())
                        .then(|| (Choice::OpenParts(id), "Model parts (show or hide pieces)...".to_string())),
                )
                .chain(
                    (row.template.chr_id == 0 && row.template.chara_init_id >= 0)
                        .then(|| (Choice::OpenEquip(id), "Equipment (take pieces off)...".to_string())),
                )
                // The lists show one name; the community (English) name,
                // when it is another, is here.
                .chain(
                    crate::catalog::other_name(row.template.npc_param_id)
                        .map(|o| (Choice::One(id, OneAct::Info), format!("Also called: {o}"))),
                )
                .chain(crate::catalog::details_of(row.template.npc_param_id.max(0) as u32).into_iter().flat_map(|(place, strength)| {
                    [
                        (Choice::One(id, OneAct::Info), format!("Found in: {place}")),
                        (Choice::One(id, OneAct::Info), format!("Health: {strength}")),
                    ]
                }))
                .chain([(Choice::Back, "Back".to_string())])
                .collect()
            }
            Page::Equip(id) => {
                let Some(row) = v.rows.iter().find(|r| r.id == id) else {
                    return vec![
                        (Choice::Back, "No longer spawned: back".to_string()),
                    ];
                };
                let mut r: Vec<(Choice, String)> = crate::arena::EQUIP_SLOTS
                    .iter()
                    .enumerate()
                    .map(|(n, name)| {
                        let off = row.equip_off & (1 << n) != 0;
                        (Choice::One(id, OneAct::ToggleEquip(n as u8)), format!("{name}: {}", if off { "taken off" } else { "worn" }))
                    })
                    .collect();
                r.push((Choice::Back, "Back".to_string()));
                r
            }
            Page::Parts(id) => {
                let Some(row) = v.rows.iter().find(|r| r.id == id) else {
                    return vec![
                        (Choice::Back, "No longer spawned: back".to_string()),
                    ];
                };
                let mask = row.mask.unwrap_or(0);
                let mut r: Vec<(Choice, String)> = crate::catalog::model_parts(row.template.chr_id.max(0) as u32)
                    .into_iter()
                    .map(|n| {
                        let on = mask & (1 << n) != 0;
                        (Choice::One(id, OneAct::TogglePart(n)), format!("Part {n}: {}", if on { "shown" } else { "hidden" }))
                    })
                    .collect();
                r.push((Choice::Back, "Back".to_string()));
                r
            }
            Page::Hotkey(i) => {
                let i = i.min(hotkeys::COUNT - 1);
                vec![
                    (
                        Choice::Capture(i),
                        format!(
                            "New keys (now {}): menu closes, press them in 10 s",
                            c.hotkeys[i].name()
                        ),
                    ),
                    (Choice::Unbind(i), "No hotkey".to_string()),
                    (Choice::Back, "Back".to_string()),
                ]
            }
            Page::Pick => {
                let mut r = vec![
                    (Choice::PickNearest, "A copy of the nearest enemy".to_string()),
                    (Choice::OpenKinds(Scope::All), "By type...".to_string()),
                    (Choice::OpenAreas, "By zone of the game...".to_string()),
                ];
                if !v.favorites.is_empty() {
                    r.push((Choice::OpenFavorites, format!("Favourites ({})...", v.favorites.len())));
                }
                if !v.presets.is_empty() {
                    r.push((Choice::OpenPresets, format!("Presets ({})...", v.presets.len())));
                }
                if c.npc_param_id > 0 {
                    let what = (v.describe)(&template_of(c.npc_param_id as u32));
                    let fav = v.favorites.iter().any(|f| f.id == c.npc_param_id as u32);
                    r.push((
                        Choice::FavoriteToggle,
                        if fav { format!("Remove {what} from the favourites") } else { format!("Add {what} to the favourites") },
                    ));
                }
                r.push((Choice::SavePreset, "Save what and how to spawn as a preset".to_string()));
                for (i, h) in v.hits.iter().enumerate().take(10) {
                    r.push((Choice::PickHit(i), format!("Search: {h}")));
                }
                for (i, t) in v.recent.iter().enumerate().take(8) {
                    r.push((Choice::PickRecent(i), format!("Recent: {}", (v.describe)(t))));
                }
                r.push((Choice::Back, "Back".to_string()));
                r
            }
            Page::Kinds(scope) => {
                let mut r = Vec::new();
                if scope != Scope::All {
                    let k = ListKind { scope, kind: None };
                    let n = catalog::count(k.filter(c.search_all));
                    r.push((Choice::Turn(k, 0), format!("Everything in {} ({n})", scope.name())));
                }
                for (i, (name, _)) in catalog::TYPES.iter().enumerate() {
                    let k = ListKind { scope, kind: Some(i) };
                    let n = catalog::count(k.filter(c.search_all));
                    if n > 0 {
                        r.push((Choice::Turn(k, 0), format!("{name} ({n})")));
                    }
                }
                r.push((Choice::Back, "Back".to_string()));
                r
            }
            Page::Areas => {
                let mut r = Vec::new();
                for (a, name) in catalog::areas().iter().enumerate() {
                    let n = catalog::count(ListKind { scope: Scope::Area(a), kind: None }.filter(c.search_all));
                    if n > 0 {
                        r.push((Choice::OpenZones(a), format!("{name} ({n})...")));
                    }
                }
                r.push((Choice::Back, "Back".to_string()));
                r
            }
            Page::Zones(a) => {
                let area = catalog::areas().get(a).copied().unwrap_or("");
                let all = catalog::count(ListKind { scope: Scope::Area(a), kind: None }.filter(c.search_all));
                let mut r = vec![(Choice::OpenKinds(Scope::Area(a)), format!("All of {area} ({all})..."))];
                for z in catalog::zones_of_area(a) {
                    let n = catalog::count(ListKind { scope: Scope::Zone(z), kind: None }.filter(c.search_all));
                    if n > 0 {
                        let name = catalog::zones()[z as usize].name;
                        r.push((Choice::OpenKinds(Scope::Zone(z)), format!("{name} ({n})...")));
                    }
                }
                r.push((Choice::Back, "Back".to_string()));
                r
            }
            Page::List(kind, p) => {
                let all = catalog::list(kind.filter(c.search_all));
                let pages = all.len().div_ceil(PER_PAGE).max(1);
                let p = p.min(pages - 1);
                let mut r = Vec::new();
                if p + 1 < pages {
                    r.push((Choice::Turn(kind, p + 1), format!("Next page ({}/{pages})", p + 2)));
                }
                if p > 0 {
                    r.push((Choice::Turn(kind, p - 1), format!("Previous page ({p}/{pages})")));
                }
                if pages > 10 {
                    let jump = (p + 10) % pages;
                    r.push((Choice::Turn(kind, jump), format!("Ten pages on ({}/{pages})", jump + 1)));
                }
                for h in all.iter().skip(p * PER_PAGE).take(PER_PAGE) {
                    r.push((Choice::PickListed(h.id, h.think, h.side), h.label.clone()));
                }
                r.push((Choice::Back, "Back".to_string()));
                r
            }
        }
    }

    /// Page shown after a choice on `page` (None = the menu closes).
    pub fn next_page(page: Page, choice: Choice) -> Option<Page> {
        Some(match choice {
            Choice::Leave => return None,
            Choice::OpenPick => Page::Pick,
            Choice::OpenSection(x) => Page::Settings(x),
            Choice::OpenKinds(scope) => Page::Kinds(scope),
            Choice::OpenAreas => Page::Areas,
            Choice::OpenZones(a) => Page::Zones(a),
            Choice::Turn(k, p) => Page::List(k, p),
            Choice::OpenHotkeys => Page::Hotkeys,
            Choice::OpenSpawned => Page::Spawned,
            Choice::OpenFight => Page::Fight,
            Choice::Group | Choice::Fight | Choice::ApplyFight => page,
            Choice::OpenFavorites => Page::Favorites,
            Choice::OpenPresets => Page::Presets,
            Choice::OpenPreset(i) => Page::Preset(i),
            Choice::FavoriteToggle | Choice::SavePreset => page,
            Choice::PresetDelete(_) => Page::Presets,
            Choice::PresetSpawn(_) | Choice::PresetLoad(_) => Page::Main,
            Choice::OpenOne(id) => Page::One(id),
            Choice::OpenParts(id) => Page::Parts(id),
            Choice::OpenEquip(id) => Page::Equip(id),
            Choice::One(id, OneAct::ToggleEquip(_)) => Page::Equip(id),
            Choice::One(id, OneAct::TogglePart(_)) => Page::Parts(id),
            Choice::One(_, OneAct::Remove | OneAct::NextTeam) => Page::Spawned,
            Choice::One(id, _) => Page::One(id),
            Choice::RemoveAll if page == Page::Spawned => Page::Main,
            Choice::RemoveLast | Choice::Reset if page == Page::Spawned => Page::Spawned,
            Choice::OpenHotkey(i) => Page::Hotkey(i),
            Choice::Capture(_) => return None,
            Choice::Unbind(_) => Page::Hotkeys,
            Choice::HotkeysOn | Choice::HotkeysDefault => page,
            Choice::Back => match page {
                Page::List(k, _) => Page::Kinds(k.scope),
                Page::Kinds(scope) => scope.parent(),
                Page::Zones(_) => Page::Areas,
                Page::Areas => Page::Pick,
                Page::Hotkeys => Page::Main,
                Page::Hotkey(_) => Page::Hotkeys,
                Page::One(_) => Page::Spawned,
                Page::Parts(id) | Page::Equip(id) => Page::One(id),
                Page::Favorites | Page::Presets => Page::Pick,
                Page::Fight => Page::Main,
                Page::Preset(_) => Page::Presets,
                _ => Page::Main,
            },
            // Settings of the options page keep it open.
            _ if matches!(page, Page::Settings(_)) => page,
            _ => Page::Main,
        })
    }

    /// One step per frame. Returns the player's choice when the menu closes.
    pub fn step(&mut self, player: FieldInsHandle, view: &View) -> Option<Choice> {
        if self.state == State::Idle {
            return None;
        }
        let talk = self.talk.get_or_insert_with(|| Box::new(TalkScript::new(BlockId::none(), 1000, player)));
        talk.npc_talk.base.field_ins_handle = player;
        let result: Result<Option<Choice>, EzStateInvokeError> = (|| match self.state {
            State::Enter(page) => {
                talk.event(CLEAR_TALK_LIST_DATA)?;
                let rows = Self::rows(page, view);
                self.entries.clear();
                let hooked = texts::hook_for_dialog();
                for (i, (choice, text)) in rows.into_iter().enumerate() {
                    let msg = if hooked && i < texts::SLOTS {
                        texts::set(i, &text);
                        texts::id(i)
                    } else if choice == Choice::Leave {
                        MSG_LEAVE
                    } else {
                        continue;
                    };
                    self.entries.push(choice);
                    let index = self.entries.len() as i32;
                    talk.event((
                        ADD_TALK_LIST_DATA,
                        [EzStateValue::Int32(index), EzStateValue::Int32(msg), EzStateValue::Int32(-1)],
                    ))?;
                }
                talk.event((SHOW_SHOP_MESSAGE, [EzStateValue::Int32(1)]))?;
                self.state = State::Open(page);
                Ok(None)
            }
            State::Open(page) => {
                let menu: i32 = talk
                    .env((
                        CHECK_SPECIFIC_PERSON_MENU_IS_OPEN,
                        [EzStateValue::Int32(MenuType::TalkList as i32), EzStateValue::Int32(0)],
                    ))?
                    .into();
                let generic: i32 = talk
                    .env((CHECK_SPECIFIC_PERSON_GENERIC_DIALOG_IS_OPEN, [EzStateValue::Int32(0)]))?
                    .into();
                if menu == 1 && generic == 0 {
                    return Ok(None);
                }
                let r: i32 = talk.env(GET_TALK_LIST_MENU_RESULT)?.into();
                let choice = (r >= 1).then(|| self.entries.get(r as usize - 1).copied()).flatten();
                // Closed without a choice (Q): back a page, as in NativeTweaks'
                // talk menu; on the first page it closes.
                if choice.is_none() && page != Page::Main {
                    if let Some(p) = Self::next_page(page, Choice::Back) {
                        self.state = State::Enter(p);
                        return Ok(None);
                    }
                }
                self.state = match choice.and_then(|c| Self::next_page(page, c)) {
                    Some(p) => State::Enter(p),
                    None => {
                        texts::unhook();
                        State::Idle
                    }
                };
                Ok(choice)
            }
            State::Idle => Ok(None),
        })();
        match result {
            Ok(c) => c,
            Err(e) => {
                log(format!("dialog error: {e:?}"));
                self.state = State::Idle;
                texts::unhook();
                None
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn cycles_wrap() {
        assert_eq!(next_health(next_health(next_health(next_health(next_health(100))))), 100);
        assert_eq!(next_distance(30.0), 1.0);
        assert_eq!(next_follow(50.0), 0.0);
        assert_eq!(next_follow(0.0), 10.0);
        assert_eq!(next_distance(5.0), 10.0);
        assert_eq!(next_formation(next_formation(next_formation(Formation::Line))), Formation::Line);
    }

    #[test]
    fn pages_after_choices() {
        assert_eq!(Dialog::next_page(Page::Main, Choice::Leave), None);
        let where_ = Page::Settings(Section::Where);
        assert_eq!(Dialog::next_page(where_, Choice::Face), Some(where_));
        assert_eq!(Dialog::next_page(Page::Main, Choice::OpenSection(Section::Health)), Some(Page::Settings(Section::Health)));
        assert_eq!(Dialog::next_page(Page::Settings(Section::Health), Choice::Back), Some(Page::Main));
        let zone = ListKind { scope: Scope::Zone(0), kind: Some(1) };
        assert_eq!(Dialog::next_page(Page::List(zone, 3), Choice::Back), Some(Page::Kinds(Scope::Zone(0))));
        assert_eq!(Dialog::next_page(Page::Kinds(Scope::Zone(0)), Choice::Back), Some(Page::Zones(area_of(0))));
        assert_eq!(Dialog::next_page(Page::Kinds(Scope::All), Choice::Back), Some(Page::Pick));
        assert_eq!(Dialog::next_page(Page::List(zone, 3), Choice::PickListed(1, 0, config::Team::AsSpawned)), Some(Page::Main));
        assert_eq!(Dialog::next_page(Page::Zones(2), Choice::Back), Some(Page::Areas));
        assert_eq!(Dialog::next_page(Page::Main, Choice::OpenHotkeys), Some(Page::Hotkeys));
        assert_eq!(Dialog::next_page(Page::Hotkeys, Choice::HotkeysOn), Some(Page::Hotkeys));
        assert_eq!(Dialog::next_page(Page::Hotkeys, Choice::OpenHotkey(3)), Some(Page::Hotkey(3)));
        assert_eq!(Dialog::next_page(Page::Hotkey(3), Choice::Capture(3)), None);
        assert_eq!(Dialog::next_page(Page::Hotkey(3), Choice::Unbind(3)), Some(Page::Hotkeys));
        assert_eq!(Dialog::next_page(Page::Hotkey(3), Choice::Back), Some(Page::Hotkeys));
        assert_eq!(Dialog::next_page(Page::Hotkeys, Choice::Back), Some(Page::Main));
        assert_eq!(Dialog::next_page(Page::Main, Choice::OpenSpawned), Some(Page::Spawned));
        assert_eq!(Dialog::next_page(Page::Spawned, Choice::OpenOne(7)), Some(Page::One(7)));
        assert_eq!(Dialog::next_page(Page::One(7), Choice::One(7, OneAct::Heal)), Some(Page::One(7)));
        assert_eq!(Dialog::next_page(Page::One(7), Choice::One(7, OneAct::Remove)), Some(Page::Spawned));
        assert_eq!(Dialog::next_page(Page::One(7), Choice::One(7, OneAct::NextTeam)), Some(Page::Spawned));
        assert_eq!(Dialog::next_page(Page::One(7), Choice::Back), Some(Page::Spawned));
        assert_eq!(Dialog::next_page(Page::Spawned, Choice::Back), Some(Page::Main));
        assert_eq!(Dialog::next_page(Page::Spawned, Choice::RemoveLast), Some(Page::Spawned));
        assert_eq!(Dialog::next_page(Page::Spawned, Choice::Reset), Some(Page::Spawned));
        assert_eq!(Dialog::next_page(Page::Spawned, Choice::RemoveAll), Some(Page::Main));
        assert_eq!(Dialog::next_page(Page::Pick, Choice::OpenFavorites), Some(Page::Favorites));
        assert_eq!(Dialog::next_page(Page::Main, Choice::OpenFight), Some(Page::Fight));
        assert_eq!(Dialog::next_page(Page::Fight, Choice::Fight), Some(Page::Fight));
        assert_eq!(Dialog::next_page(Page::Fight, Choice::ApplyFight), Some(Page::Fight));
        assert_eq!(Dialog::next_page(Page::Fight, Choice::Back), Some(Page::Main));
        let health = Page::Settings(Section::Health);
        assert_eq!(Dialog::next_page(health, Choice::Size), Some(health));
        assert_eq!(next_damage_taken(100), 50);
        assert_eq!(next_damage_taken(400), 100);
        assert_eq!(next_damage_taken(33), 100);
        assert_eq!(next_size(75), 100);
        let rows = [(7400, 1.0, 1.0), (7450, 1.5, 1.2)];
        assert_eq!(next_scaling(0, &rows), 7400);
        assert_eq!(next_scaling(7400, &rows), 7450);
        assert_eq!(next_scaling(7450, &rows), 0);
        assert_eq!(next_scaling(9999, &rows), 0);
        assert_eq!(Dialog::next_page(Page::Pick, Choice::FavoriteToggle), Some(Page::Pick));
        assert_eq!(Dialog::next_page(Page::Favorites, Choice::PickListed(1, 0, config::Team::AsSpawned)), Some(Page::Main));
        assert_eq!(Dialog::next_page(Page::Favorites, Choice::Back), Some(Page::Pick));
        assert_eq!(Dialog::next_page(Page::Presets, Choice::OpenPreset(2)), Some(Page::Preset(2)));
        assert_eq!(Dialog::next_page(Page::Preset(2), Choice::PresetDelete(2)), Some(Page::Presets));
        assert_eq!(Dialog::next_page(Page::Preset(2), Choice::PresetSpawn(2)), Some(Page::Main));
        assert_eq!(Dialog::next_page(Page::Preset(2), Choice::Back), Some(Page::Presets));
        assert_eq!(Dialog::next_page(Page::Pick, Choice::OpenAreas), Some(Page::Areas));
    }
}
