//! A catalogue of every NpcParam row, built from the running game: id, model,
//! name, kind, team, HP, runes. Written to NpcSpawner-catalog.tsv and kept
//! for the name search. Names, best first:
//!  1. the row's own NpcName (game's texts, in the game's language);
//!  2. the community row name from Smithbox (English, MIT, data/npcparam_names.tsv,
//!     embedded; see THIRD-PARTY-NOTICES.txt);
//!  3. the boss-bar name of the row's model (90CCCC00V in NpcName).
//!
//! Zones: where each row is placed in the game's maps, and the AI (ThinkParam)
//! the maps give it (data/npc_zones.tsv, made by tools/zones.py from every
//! MSB of the game, read with Smithbox's libraries; zone names from Smithbox's
//! MapNames.json, MIT).
//!
//! Names: NpcParam.nameId is looked up in the NpcName message files. The
//! lookup at WW 2.7.2.0 0x140D12AD0 tries categories 0x6D, 0x1B, 0x13E, 0x1A2
//! in turn; 18 / 318 / 418 (base game and the two DLC banks) are the usual
//! NpcName ids, so all of them are tried and the log tells which one answers.

use std::{
    sync::{
        Mutex,
        atomic::{AtomicBool, Ordering},
    },
    time::{Duration, Instant},
};

use eldenring::cs::{NpcParam, NpcThinkParam, SoloParamRepository, SpEffectParam};
use fromsoftware_shared::FromStatic;

use crate::config::Team;

use crate::{log, texts};

/// Categories tried for NPC names, in order.
/// The game's NPC-name lookup (WW 2.7.2.0 0x140D13910) tries these in this order
/// (patch overrides, base game, then the DLC files).
pub const NAME_CATEGORIES: [u32; 4] = [0x77, 0x12, 0x148, 0x1AC];

#[derive(Clone, Debug)]
pub struct Entry {
    pub id: u32,
    /// Model (cXXXX): the one the game's maps give the row (human NPCs and
    /// invaders are c0000), else (id / 10000) % 10000.
    pub chr: u32,
    /// CharaInitParam (equipment and looks of human characters) the maps
    /// give the row; -1 = none.
    pub chara_init: i32,
    /// A boss: the row gives its runes as a boss (isSoulGetByBoss), has the
    /// boss team (7), or shares a boss's model.
    pub boss: bool,
    /// NpcName text of its boss health bar (90CCCC00V), -1 = none.
    pub boss_name_id: i32,
    /// The model parts it shows (NpcParam modelDispMask0-31, bit n = part n).
    pub mask: u32,
    pub name: String,
    /// "game" (the row's own nameId), "smithbox" or "model".
    pub name_source: &'static str,
    /// Community (English) name, also searched.
    pub english: String,
    /// NpcThinkParam (AI) spawned with this row: the one the game's maps give
    /// it, else the row with the same id, else the nearest base row of the
    /// same character (id rounded down to 10 / 100 / 1000 / 10000).
    /// None = no AI row found.
    pub think: Option<u32>,
    /// Zones of the game's maps where this row is placed.
    pub zones: &'static [u16],
    /// Named, with health, able to fight, not a dummy or corpse.
    pub fighter: bool,
    /// Battle goal of that AI: 0 / -1 = no combat (story or idle NPC).
    pub battle_goal: Option<i32>,
    /// Shown by the filtered search: one row per name and model, named,
    /// with health, able to fight, not a dummy or corpse.
    pub useful: bool,
    pub title: String,
    pub kind: &'static str,
    pub team: u8,
    pub npc_type: u8,
    pub hp: u32,
    pub runes: u32,
    pub threat: u32,
}

static CATALOG: Mutex<Vec<Entry>> = Mutex::new(Vec::new());

/// Smithbox's NpcParam row names (id TAB name, sorted by id).
const COMMUNITY_NAMES: &str = include_str!("../data/npcparam_names.tsv");
/// Zones (Z lines) and placements (id, zones, map AI) from the game's maps.
const ZONE_DATA: &str = include_str!("../data/npc_zones.tsv");

/// A map zone: its area (group of zones) and name.
pub struct Zone {
    pub area: &'static str,
    pub name: &'static str,
}

struct Zones {
    zones: Vec<Zone>,
    /// Area names in order.
    areas: Vec<&'static str>,
    /// NpcParam id -> (zones, map AI, map model or -1, CharaInitParam or -1),
    /// sorted by id.
    placed: Vec<(u32, Vec<u16>, u32, i32, i32)>,
}

fn zone_data() -> &'static Zones {
    static Z: std::sync::OnceLock<Zones> = std::sync::OnceLock::new();
    Z.get_or_init(|| {
        let mut z = Zones { zones: Vec::new(), areas: Vec::new(), placed: Vec::new() };
        for l in ZONE_DATA.lines() {
            let f: Vec<&'static str> = l.split('\t').collect();
            if f[0] == "Z" && f.len() >= 4 {
                if !z.areas.contains(&f[2]) {
                    z.areas.push(f[2]);
                }
                z.zones.push(Zone { area: f[2], name: f[3] });
            } else if f.len() >= 3 {
                let (Ok(id), Ok(think)) = (f[0].parse(), f[2].parse()) else { continue };
                let zs = f[1].split(',').filter_map(|x| x.parse().ok()).collect();
                let model = f.get(3).and_then(|v| v.parse().ok()).unwrap_or(-1);
                let init = f.get(4).and_then(|v| v.parse().ok()).unwrap_or(-1);
                z.placed.push((id, zs, think, model, init));
            }
        }
        z.placed.sort_by_key(|p| p.0);
        z
    })
}

pub fn zones() -> &'static [Zone] {
    &zone_data().zones
}

pub fn areas() -> &'static [&'static str] {
    &zone_data().areas
}

/// Zone indexes of an area.
pub fn zones_of_area(area: usize) -> Vec<u16> {
    let d = zone_data();
    let Some(a) = d.areas.get(area) else { return Vec::new() };
    (0..d.zones.len() as u16).filter(|i| d.zones[*i as usize].area == *a).collect()
}

fn placement(id: u32) -> Option<&'static (u32, Vec<u16>, u32, i32, i32)> {
    let d = zone_data();
    d.placed.binary_search_by_key(&id, |p| p.0).ok().map(|i| &d.placed[i])
}

fn community_names() -> Vec<(u32, &'static str)> {
    COMMUNITY_NAMES
        .lines()
        .filter_map(|l| {
            let (id, name) = l.split_once('\t')?;
            Some((id.parse().ok()?, name))
        })
        .collect()
}

/// What a team type means, for the catalogue's Kind column. Only 6 (enemy)
/// and 47 (spirit ash) are confirmed in game; the rest stay "team N".
pub fn kind_of(team: u8, phantom: bool) -> &'static str {
    match team {
        6 => "enemy",
        47 => "spirit ash",
        _ if phantom => "phantom",
        0 => "neutral NPC",
        _ => "other",
    }
}

fn name_of(name_id: i32, hits: &mut [u32; NAME_CATEGORIES.len()]) -> String {
    if name_id <= 0 {
        return String::new();
    }
    for (i, c) in NAME_CATEGORIES.iter().enumerate() {
        if let Some(n) = texts::lookup(*c, name_id) {
            hits[i] += 1;
            return n.replace(['\t', '\n', '\r'], " ");
        }
    }
    String::new()
}

/// Builds the catalogue (a few milliseconds for ~7000 rows) and writes it.
/// `write`: also write the catalogue next to the DLL (Research = 1).
pub fn build(dir: &std::path::Path, write: bool) -> usize {
    let Ok(repo) = (unsafe { SoloParamRepository::instance() }) else {
        log("catalog: params not loaded yet");
        return 0;
    };
    let mut hits = [0u32; NAME_CATEGORIES.len()];
    // Boss-bar names are NpcName ids 90CCCC00V (CCCC = model, V = variant),
    // e.g. 902130000 Margit, 902130002 Morgott (both c2130). All banks.
    BUILT_WITH_TEXTS.store(texts::ready(), Ordering::Release);
    let mut all_names: Vec<(i32, String)> = Vec::new();
    let mut seen = std::collections::HashSet::new();
    let mut per_bank = Vec::new();
    for b in 0..texts::bank_count().min(16) {
        for c in NAME_CATEGORIES {
            let n = texts::all_of(b, c);
            per_bank.push((b, c, n.len()));
            for (id, t) in n {
                if seen.insert(id) {
                    all_names.push((id, t));
                }
            }
        }
    }
    let mut by_model: std::collections::BTreeMap<u32, Vec<String>> = Default::default();
    // Boss-bar names of each model, by id (variant order).
    let mut boss_names: std::collections::BTreeMap<u32, Vec<(i32, String)>> = Default::default();
    for (id, t) in &all_names {
        if (900_000_000..1_000_000_000).contains(id) {
            let chr = ((*id / 1000) % 10_000) as u32;
            let names = by_model.entry(chr).or_default();
            if !names.contains(t) && names.len() < 3 {
                names.push(t.clone());
            }
            boss_names.entry(chr).or_default().push((*id, t.clone()));
        }
    }
    for v in boss_names.values_mut() {
        v.sort_by_key(|x| x.0);
    }
    let community = community_names();
    let mut out = Vec::new();
    for (id, row) in repo.rows::<NpcParam>() {
        let own = name_of(row.name_id(), &mut hits);
        // Rows without a name of their own point at the placeholder text 0.
        let own = if own == "DLC dummy" { String::new() } else { own };
        let placed = placement(id);
        let chr = placed.map(|p| p.3).filter(|m| *m >= 0).map_or((id / 10000) % 10000, |m| m as u32);
        let english = community
            .binary_search_by_key(&id, |(i, _)| *i)
            .ok()
            .map(|i| community[i].1.to_string())
            .unwrap_or_default();
        let (name, name_source) = if !own.is_empty() {
            (own, "game")
        } else if !english.is_empty() {
            (english.clone(), "smithbox")
        } else if let Some(n) = by_model.get(&chr) {
            (n.join(" / "), "model")
        } else {
            (String::new(), "")
        };
        let title = name_of(row.role_name_id(), &mut [0; NAME_CATEGORIES.len()]);
        let think = placed
            .map(|p| p.2)
            .filter(|t| *t > 1 && repo.get::<NpcThinkParam>(*t).is_some())
            .or_else(|| {
                [1, 10, 100, 1000, 10_000]
                    .iter()
                    .map(|m| id - id % m)
                    .find(|t| repo.get::<NpcThinkParam>(*t).is_some())
            });
        let battle_goal = think.and_then(|t| repo.get::<NpcThinkParam>(t)).map(|t| t.battle_goal_id());
        let team = row.team_type();
        out.push(Entry {
            id,
            chr,
            chara_init: placed.map_or(-1, |p| p.4),
            boss: row.is_soul_get_by_boss() || team == 7,
            boss_name_id: if row.name_id() > 0 { row.name_id() } else { -1 },
            mask: npc_mask(row),
            name,
            name_source,
            english,
            think,
            zones: placed.map_or(&[][..], |p| &p.1[..]),
            fighter: false,
            battle_goal,
            useful: false,
            title,
            kind: kind_of(team, row.phantom_shader_id() > 0),
            team,
            npc_type: row.npc_type(),
            hp: row.hp(),
            runes: row.get_soul(),
            threat: row.threat_lv(),
        });
    }
    inherit_from_siblings(&mut out);
    mark_bosses(&mut out, &boss_names);
    fix_forms(&mut out);
    mark_useful(&mut out);
    let named = out.iter().filter(|e| e.name_source == "game").count();
    let by_smithbox = out.iter().filter(|e| e.name_source == "smithbox").count();
    let by_model_n = out.iter().filter(|e| e.name_source == "model").count();
    log(format!(
        "catalog: {} NpcParam rows ({} useful, {} with a base AI): {named} game names, {by_smithbox} Smithbox names, {by_model_n} model names ({} models); \
         names per category {:?} = {:?}; NpcName texts (bank, category, count) {:?}",
        out.len(),
        out.iter().filter(|e| e.useful).count(),
        out.iter().filter(|e| e.think.is_some_and(|t| t != e.id)).count(),
        by_model.len(),
        NAME_CATEGORIES,
        hits,
        per_bank
    ));
    let mut tsv = String::from(
        "NpcParamId\tModel\tName\tNameFrom\tEnglishName\tTitle\tRole\tUseful\tThinkId\tZones\tBattleGoal\tKind\tTeamType\tNpcType\tHP\tRunes\tThreat\tCharaInit\tBossBarName\n",
    );
    for e in &out {
        tsv.push_str(&format!(
            "{}\tc{:04}\t{}\t{}\t{}\t{}\t{}\t{}\t{}\t{}\t{}\t{}\t{}\t{}\t{}\t{}\t{}\t{}\t{}\n",
            e.id,
            e.chr,
            e.name,
            e.name_source,
            e.english,
            e.title,
            role_of(e).0,
            e.useful as u8,
            e.think.map_or("-".to_string(), |t| t.to_string()),
            e.zones.iter().filter_map(|z| zones().get(*z as usize)).map(|z| z.name).collect::<Vec<_>>().join(", "),
            e.battle_goal.map_or("-".to_string(), |g| g.to_string()),
            e.kind,
            e.team,
            e.npc_type,
            e.hp,
            e.runes,
            e.threat,
            e.chara_init,
            e.boss_name_id
        ));
    }
    let names = &all_names;
    let mut ntsv = String::from("NameId\tText\n");
    for (id, t) in names {
        ntsv.push_str(&format!("{id}\t{}\n", t.replace(['\t', '\n', '\r'], " ")));
    }
    if write {
        let _ = std::fs::write(dir.join("NpcSpawner-npcnames.tsv"), ntsv);
        log(format!("catalog: {} NPC name texts (all name files) written to NpcSpawner-npcnames.tsv", names.len()));
        match std::fs::write(dir.join("NpcSpawner-catalog.tsv"), tsv) {
            Ok(()) => log("catalog: written to NpcSpawner-catalog.tsv"),
            Err(e) => log(format!("catalog: could not write the file: {e}")),
        }
    }
    let n = out.len();
    *CATALOG.lock().unwrap_or_else(|e| e.into_inner()) = out;
    n
}

/// Words of rows that are not characters to fight: training dummies,
/// corpses, dead or "base" parts of a boss (lower case, English names).
const NOT_USEFUL: [&str; 6] = ["dummy", "corpse", " - dead", "(dead)", ": base ", "(base)"];

/// Forms the maps do not place, found in game by their model parts. Malenia
/// (c2120): part 10 is her first form's body, 11 her second's (wings and
/// torso), 0 her sword, 13 her prosthesis, 21 her legs and face; 21201000
/// shows 0, 11, 13 and 21 with an AI of its own: the Goddess of Rot. The
/// rows the maps place five times around her (21202xxx) show only part 20:
/// a piece of her Scarlet Aeonia, not her.
const FORM_NAMES: [(u32, &str, i32); 2] =
    [(21201000, "Malenia, Goddess of Rot", 902120001), (21201100, "Malenia, Goddess of Rot", 902120001)];
const NOT_CHARACTERS: [(u32, &str); 2] =
    [(21202000, "Malenia's Scarlet Aeonia (a part of her)"), (21202056, "Malenia's Scarlet Aeonia (a part of her)")];

fn fix_forms(rows: &mut [Entry]) {
    for e in rows.iter_mut() {
        if let Some(f) = FORM_NAMES.iter().find(|f| f.0 == e.id) {
            e.name = f.1.to_string();
            e.boss_name_id = f.2;
            e.boss = true;
        }
        if let Some(f) = NOT_CHARACTERS.iter().find(|f| f.0 == e.id) {
            e.name = f.1.to_string();
        }
    }
}

/// Shown by default: named, with health, not a dummy or corpse. Characters
/// that do not fight (story NPCs) stay, under "Other NPCs".
fn is_fighter(e: &Entry) -> bool {
    let english = e.english.to_ascii_lowercase();
    // c1000 is the game's invisible stand-in for things you talk to or use
    // (bonfires, summoning pools, altars, Blaidd's howl in Limgrave, Ranni at
    // the Church of Elleh): spawned, it is a bare black figure.
    matches!(e.name_source, "game" | "smithbox")
        && e.hp > 1
        && e.chr != 1000
        && !NOT_CHARACTERS.iter().any(|n| n.0 == e.id)
        && !NOT_USEFUL.iter().any(|w| english.contains(w))
}

/// Rows the maps never place (Millicent 523480000 as an NPC, 543480000 as an
/// invader) take the model and CharaInitParam of a placed sibling: the same id
/// but its last two digits, else its last three (only nine-digit ids: their
/// id does not encode the model).
fn inherit_from_siblings(rows: &mut [Entry]) {
    let mut by_prefix: std::collections::HashMap<(u32, u32), (u32, i32)> = Default::default();
    for p in zone_data().placed.iter().filter(|p| p.3 >= 0 && p.0 >= 100_000_000) {
        for div in [100, 1000] {
            by_prefix.entry((div, p.0 / div)).or_insert((p.3 as u32, p.4));
        }
    }
    for e in rows.iter_mut().filter(|e| e.id >= 100_000_000 && e.zones.is_empty()) {
        if let Some(&(chr, init)) = [100, 1000].iter().find_map(|div| by_prefix.get(&(*div, e.id / div))) {
            e.chr = chr;
            if e.chara_init < 0 {
                e.chara_init = init;
            }
        }
    }
}

/// Bosses: rows marked as bosses, and the other rows of their models (the
/// base and area rows are not marked; c0000 / c0100 / c1000 are shared by
/// every human and are left alone). A boss whose forms the maps place as
/// separate characters with one name (Malenia, Blade of Miquella / Goddess of
/// Rot) gets its forms named after its boss health bars, in order.
fn mark_bosses(rows: &mut [Entry], boss_names: &std::collections::BTreeMap<u32, Vec<(i32, String)>>) {
    let models: std::collections::HashSet<u32> =
        rows.iter().filter(|e| e.boss && !matches!(e.chr, 0 | 100 | 1000)).map(|e| e.chr).collect();
    for e in rows.iter_mut() {
        if models.contains(&e.chr) {
            e.boss = true;
        }
    }
    // Forms (thousands digit) of each boss name and model that the maps place.
    let form = |id: u32| (id / 1000) % 10;
    let mut forms: std::collections::BTreeMap<(String, u32), std::collections::BTreeSet<u32>> = Default::default();
    for e in rows.iter().filter(|e| e.boss && !e.zones.is_empty() && !e.name.is_empty()) {
        forms.entry((fold(&e.name), e.chr)).or_default().insert(form(e.id));
    }
    for ((name, chr), fs) in forms {
        let bars: Vec<&(i32, String)> = boss_names.get(&chr).map(|v| v.iter().collect()).unwrap_or_default();
        let mut distinct: Vec<&(i32, String)> = Vec::new();
        for b in bars {
            if !distinct.iter().any(|d| d.1 == b.1) {
                distinct.push(b);
            }
        }
        let fs: Vec<u32> = fs.into_iter().collect();
        for e in rows.iter_mut().filter(|e| e.boss && e.chr == chr && fold(&e.name) == name) {
            let Some(i) = fs.iter().position(|f| *f == form(e.id)) else { continue };
            if fs.len() > 1 && distinct.len() == fs.len() {
                e.name = distinct[i].1.clone();
                e.boss_name_id = distinct[i].0;
            } else {
                if fs.len() > 1 && i > 0 {
                    e.name = format!("{} (form {})", e.name, i + 1);
                }
                if e.boss_name_id < 0 {
                    e.boss_name_id = distinct.first().map_or(-1, |d| d.0);
                }
            }
        }
    }
    for e in rows.iter_mut().filter(|e| e.boss && e.boss_name_id < 0) {
        e.boss_name_id = boss_names.get(&e.chr).and_then(|v| v.first()).map_or(-1, |d| d.0);
    }
}

/// Which of two rows of one character to show: placed in the maps first,
/// then with an AI, then the lowest id (the base row).
fn rank(e: &Entry) -> (bool, bool, bool, u32) {
    // Among allies, the co-op summon (team 2, a summon sign's NPC) first: its
    // AI is a companion's and follows the player; a friendly NPC's (28) not.
    (e.team == 28, e.zones.is_empty(), e.think.is_none(), e.id)
}

/// Keeps one row per name, model and type (the best by rank): a character
/// with NPC, invader and ally versions (Millicent) shows one of each. Among
/// a character's allies, the row with the AI most of its summon rows share
/// comes first: one summon sign can have an AI of its own that does not
/// follow the player (Millicent's at Miquella's Haligtree, 533481000;
/// 533480000 elsewhere follows).
fn one_per_character<'a>(rows: impl Iterator<Item = &'a Entry>) -> Vec<&'a Entry> {
    let mut groups: std::collections::HashMap<(String, u32, &'static str), Vec<&Entry>> = Default::default();
    for e in rows {
        groups.entry((fold(&e.name), e.chr, role_of(e).0)).or_default().push(e);
    }
    groups
        .into_iter()
        .filter_map(|((_, _, role), list)| {
            let shared = |e: &Entry| -> usize {
                if role != "ally" {
                    return 0;
                }
                let t = e.think;
                list.iter().filter(|o| o.team != 28 && t.is_some() && o.think == t).count()
            };
            list.iter()
                .copied()
                .min_by_key(|e| {
                    let (friendly, unplaced, no_ai, id) = rank(e);
                    (friendly, std::cmp::Reverse(shared(e)), unplaced, no_ai, id)
                })
        })
        .collect()
}

/// Marks fighters, and the rows the filtered search shows without a zone:
/// one fighter per name and model.
fn mark_useful(rows: &mut [Entry]) {
    for e in rows.iter_mut() {
        e.fighter = is_fighter(e);
    }
    let ids: std::collections::HashSet<u32> =
        one_per_character(rows.iter().filter(|e| e.fighter)).into_iter().map(|e| e.id).collect();
    for e in rows.iter_mut() {
        e.useful = ids.contains(&e.id);
    }
}

/// The catalogue was built with the game's message lookup at hand.
static BUILT_WITH_TEXTS: AtomicBool = AtomicBool::new(false);
static LAST_BUILD: Mutex<Option<Instant>> = Mutex::new(None);

/// True when the catalogue should be built (again): not built yet, or built
/// before the game's texts could be read. At most every 5 s (a build takes
/// tens of milliseconds), and once for the texts.
pub fn needs_build(texts_ready: bool) -> bool {
    if is_built() && (!texts_ready || BUILT_WITH_TEXTS.load(Ordering::Acquire)) {
        return false;
    }
    let mut last = LAST_BUILD.lock().unwrap_or_else(|e| e.into_inner());
    if last.is_some_and(|t| t.elapsed() < Duration::from_secs(5)) {
        return false;
    }
    *last = Some(Instant::now());
    true
}

pub fn is_built() -> bool {
    !CATALOG.lock().unwrap_or_else(|e| e.into_inner()).is_empty()
}

/// AI a row spawns with by default (catalogue built): the maps' one, or its
/// own, or its base row's.
pub fn think_of(id: u32) -> Option<u32> {
    let c = CATALOG.lock().unwrap_or_else(|e| e.into_inner());
    let i = c.binary_search_by_key(&id, |e| e.id).ok()?;
    c[i].think
}

/// Name of a row from the catalogue (None when unnamed or not built).
pub fn name(id: i32) -> Option<String> {
    let c = CATALOG.lock().unwrap_or_else(|e| e.into_inner());
    let i = c.binary_search_by_key(&(id as u32), |e| e.id).ok()?;
    let e = &c[i];
    (!e.name.is_empty()).then(|| e.name.clone())
}

/// Short role tag of a row for search results, and its sort rank (rows that
/// fight the player first). Team types seen in this game: 6 enemy, 7 strong
/// enemy, 26 hostile NPC, 27 invader, 28 friendly NPC / ally summon,
/// 0 / 2 neutral or friendly, 47 spirit ash.
pub fn role_of(e: &Entry) -> (&'static str, u8) {
    let n = e.english.to_ascii_lowercase();
    // Team types (Smithbox's TEAM_TYPE, checked against the characters the
    // maps place): 26 friendly NPC, 27 hostile NPC / invader, 28 and 2
    // co-op NPCs, 0 neutral, 47 spirit ash; 6, 7, 9, 11, 33, 48, 51... enemies.
    if n.contains("spirit summon") || e.team == 47 {
        ("spirit", 5)
    } else if e.boss || n.contains("(boss)") {
        ("boss", 0)
    } else if e.battle_goal.is_some_and(|g| g <= 0) {
        ("no combat", 6)
    } else if e.team == 27 {
        ("invader", 1)
    } else if matches!(e.team, 28 | 2) {
        ("ally", 3)
    } else if matches!(e.team, 26 | 0) {
        ("NPC", 4)
    } else {
        ("enemy", 1)
    }
}

/// Model and CharaInitParam to spawn a row with (catalogue built): the ones
/// the game's maps give it.
pub fn spawn_defaults(id: u32) -> Option<(u32, i32)> {
    let c = CATALOG.lock().unwrap_or_else(|e| e.into_inner());
    let i = c.binary_search_by_key(&id, |e| e.id).ok()?;
    Some((c[i].chr, c[i].chara_init))
}

/// A boss row (catalogue built).
pub fn is_boss(id: u32) -> bool {
    let c = CATALOG.lock().unwrap_or_else(|e| e.into_inner());
    c.binary_search_by_key(&id, |e| e.id).ok().is_some_and(|i| c[i].boss)
}

/// Ally rows (co-op summons, team 28 / 2) whose AI only fights when the
/// game summons them: the same character's invader row (placed first, with
/// its AI), to spawn on the ally side instead. (stand-in id, its AI or 0.)
pub fn ally_stand_in(id: u32) -> Option<(u32, u32)> {
    let c = CATALOG.lock().unwrap_or_else(|e| e.into_inner());
    let i = c.binary_search_by_key(&id, |e| e.id).ok()?;
    let ally = &c[i];
    if role_of(ally).0 != "ally" || ally.name.is_empty() {
        return None;
    }
    let name = fold(&ally.name);
    c.iter()
        .filter(|e| e.chr == ally.chr && e.hp > 1 && role_of(e).0 == "invader" && fold(&e.name) == name)
        .min_by_key(|e| rank(e))
        .map(|e| (e.id, e.think.unwrap_or(0)))
}

/// The looks (CharaInitParam: equipment and appearance of human characters)
/// the game's rows of this character use, each with where the maps place a
/// row that has it (catalogue built). Millicent with and without her
/// prosthesis, Nepheli in her different gear...
pub fn looks_of(id: u32) -> Vec<(i32, String)> {
    let c = CATALOG.lock().unwrap_or_else(|e| e.into_inner());
    let Ok(i) = c.binary_search_by_key(&id, |e| e.id) else { return Vec::new() };
    let (name, chr) = (fold(&c[i].name), c[i].chr);
    if name.is_empty() {
        return Vec::new();
    }
    let mut out: Vec<(i32, String)> = Vec::new();
    for e in c.iter().filter(|e| e.chr == chr && e.chara_init > 0 && fold(&e.name) == name) {
        let place = e.zones.iter().find_map(|z| zones().get(*z as usize)).map(|z| z.name.to_string());
        match out.iter_mut().find(|o| o.0 == e.chara_init) {
            Some(o) => {
                if o.1.is_empty() {
                    o.1 = place.unwrap_or_default();
                }
            }
            None => out.push((e.chara_init, place.unwrap_or_default())),
        }
    }
    out.sort_by_key(|o| o.0);
    out
}

/// The next looks for a character: as in the game (-1), then each of
/// looks_of in turn, then as in the game again.
pub fn next_looks(id: u32, current: i32) -> i32 {
    let looks = looks_of(id);
    match looks.iter().position(|l| l.0 == current) {
        None if current < 0 => looks.first().map_or(-1, |l| l.0),
        Some(i) if i + 1 < looks.len() => looks[i + 1].0,
        _ => -1,
    }
}

/// An ally row (co-op summon NPC, team 28 / 2) (catalogue built).
pub fn is_ally_row(id: u32) -> bool {
    let c = CATALOG.lock().unwrap_or_else(|e| e.into_inner());
    c.binary_search_by_key(&id, |e| e.id).ok().is_some_and(|i| role_of(&c[i]).0 == "ally")
}

/// A row's type tag (role_of) (catalogue built).
pub fn role_tag(id: u32) -> Option<&'static str> {
    let c = CATALOG.lock().unwrap_or_else(|e| e.into_inner());
    let i = c.binary_search_by_key(&id, |e| e.id).ok()?;
    Some(role_of(&c[i]).0)
}

/// A row's maximum health (catalogue built).
pub fn hp_of(id: u32) -> Option<i32> {
    let c = CATALOG.lock().unwrap_or_else(|e| e.into_inner());
    let i = c.binary_search_by_key(&id, |e| e.id).ok()?;
    Some(c[i].hp.min(i32::MAX as u32) as i32)
}

/// The model parts (NpcParam modelDispMask0-31) of a row, bit n = part n.
pub(crate) fn npc_mask(row: &eldenring::param::NPC_PARAM_ST) -> u32 {
    let bits = [
        row.model_disp_mask0(),
        row.model_disp_mask1(),
        row.model_disp_mask2(),
        row.model_disp_mask3(),
        row.model_disp_mask4(),
        row.model_disp_mask5(),
        row.model_disp_mask6(),
        row.model_disp_mask7(),
        row.model_disp_mask8(),
        row.model_disp_mask9(),
        row.model_disp_mask10(),
        row.model_disp_mask11(),
        row.model_disp_mask12(),
        row.model_disp_mask13(),
        row.model_disp_mask14(),
        row.model_disp_mask15(),
        row.model_disp_mask16(),
        row.model_disp_mask17(),
        row.model_disp_mask18(),
        row.model_disp_mask19(),
        row.model_disp_mask20(),
        row.model_disp_mask21(),
        row.model_disp_mask22(),
        row.model_disp_mask23(),
        row.model_disp_mask24(),
        row.model_disp_mask25(),
        row.model_disp_mask26(),
        row.model_disp_mask27(),
        row.model_disp_mask28(),
        row.model_disp_mask29(),
        row.model_disp_mask30(),
        row.model_disp_mask31()
    ];
    bits.iter().enumerate().fold(0, |m, (i, b)| if *b { m | (1 << i) } else { m })
}

/// The model parts any row of the model shows (Malenia's c2120: 0, 10, 11,
/// 12, 13, 20, 21), for the talk menu's parts page (catalogue built).
pub fn model_parts(chr: u32) -> Vec<u8> {
    let c = CATALOG.lock().unwrap_or_else(|e| e.into_inner());
    let all = c.iter().filter(|e| e.chr == chr).fold(0u32, |m, e| m | e.mask);
    (0..32u8).filter(|i| all & (1 << i) != 0).collect()
}

/// The NpcName text of a boss row's health bar (catalogue built).
pub fn boss_bar_name(id: u32) -> Option<i32> {
    let c = CATALOG.lock().unwrap_or_else(|e| e.into_inner());
    let i = c.binary_search_by_key(&id, |e| e.id).ok()?;
    (c[i].boss && c[i].boss_name_id > 0).then_some(c[i].boss_name_id)
}

/// One search hit.
#[derive(Clone, Debug)]
pub struct Hit {
    pub id: u32,
    pub chr: u32,
    /// AI to spawn with (0 = the NpcParam id itself).
    pub think: u32,
    /// The side its variant spawns on (AsSpawned: the row's own).
    pub side: crate::config::Team,
    pub label: String,
    /// Short form for the Result row's label: "Name [tag]".
    pub short: String,
}

fn fold(s: &str) -> String {
    s.chars()
        .map(|c| match c {
            'á' | 'à' | 'ä' | 'â' | 'Á' | 'À' | 'Ä' | 'Â' => 'a',
            'é' | 'è' | 'ë' | 'ê' | 'É' | 'È' | 'Ë' | 'Ê' => 'e',
            'í' | 'ì' | 'ï' | 'î' | 'Í' | 'Ì' | 'Ï' | 'Î' => 'i',
            'ó' | 'ò' | 'ö' | 'ô' | 'Ó' | 'Ò' | 'Ö' | 'Ô' => 'o',
            'ú' | 'ù' | 'ü' | 'û' | 'Ú' | 'Ù' | 'Ü' | 'Û' => 'u',
            'ñ' | 'Ñ' => 'n',
            c => c.to_ascii_lowercase(),
        })
        .collect()
}

/// What the search and the lists show.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Filter {
    /// Every row (false: one per character, fighters only).
    pub all: bool,
    /// A group of TYPES.
    pub kind: Option<usize>,
    /// An area of areas().
    pub area: Option<usize>,
    /// A zone of zones() (inside the area).
    pub zone: Option<u16>,
}

impl Filter {
    pub fn narrows(&self) -> bool {
        self.kind.is_some() || self.area.is_some() || self.zone.is_some()
    }

    fn keeps(&self, e: &Entry) -> bool {
        if e.name.is_empty() && e.english.is_empty() {
            return false;
        }
        if !self.all && !e.fighter {
            return false;
        }
        if let Some(k) = self.kind {
            if !TYPES.get(k).is_some_and(|t| t.1.contains(&role_of(e).0)) {
                return false;
            }
        }
        if let Some(z) = self.zone {
            return e.zones.contains(&z);
        }
        if let Some(a) = self.area {
            let name = areas().get(a).copied().unwrap_or("");
            return e.zones.iter().any(|z| zones().get(*z as usize).is_some_and(|z| z.area == name));
        }
        true
    }

    /// What the lists show: with "Every row", each row as the game has it;
    /// otherwise each character the filter keeps, as its variants (variants).
    fn pick<'a>(&self, rows: &'a [Entry]) -> Vec<Picked<'a>> {
        if self.all {
            return rows
                .iter()
                .filter(|e| self.keeps(e))
                .map(|e| Picked { e, tag: role_of(e).0, side: Team::AsSpawned, order: 0, rank: type_rank(e) })
                .collect();
        }
        let mut groups: std::collections::HashMap<(String, u32), Vec<&Entry>> = Default::default();
        for e in rows.iter().filter(|e| e.fighter && !e.name.is_empty()) {
            groups.entry((fold(&e.name), e.chr)).or_default().push(e);
        }
        let mut keys: Vec<(String, u32)> = Vec::new();
        let mut seen: std::collections::HashSet<(String, u32)> = Default::default();
        for e in rows.iter().filter(|e| self.keeps(e) && !e.name.is_empty()) {
            let k = (fold(&e.name), e.chr);
            if seen.insert(k.clone()) {
                keys.push(k);
            }
        }
        let mut out = Vec::new();
        for k in keys {
            if let Some(list) = groups.get(&k) {
                out.extend(variants(list));
            }
        }
        out
    }
}

/// One line of a list: a row, the tag it shows, the side it spawns on, its
/// place among the character's variants and the character's type rank.
#[derive(Clone, Copy)]
struct Picked<'a> {
    e: &'a Entry,
    tag: &'static str,
    side: Team,
    order: u8,
    rank: usize,
}

/// The best of a character's rows of one type (rank; among allies, the AI
/// most of its summon rows share first: see one_per_character).
fn best_of<'a>(list: &[&'a Entry], ally: bool) -> Option<&'a Entry> {
    let shared = |e: &Entry| -> usize {
        if !ally {
            return 0;
        }
        list.iter().filter(|o| o.team != 28 && e.think.is_some() && o.think == e.think).count()
    };
    list.iter().copied().min_by_key(|e| {
        let (friendly, unplaced, no_ai, id) = rank(e);
        (friendly, std::cmp::Reverse(shared(e)), unplaced, no_ai, id)
    })
}

/// A character's variants, each its own line: Boss (a boss), Enemy, Ally and
/// NPC. A variant the game has rows for uses its best row on its own side;
/// one it has not uses the character's best row (enemy, then boss, NPC or
/// ally) put on that side: on your side, an enemy of you and your allies, or
/// a neutral NPC. A spirit ash is only itself.
fn variants<'a>(list: &[&'a Entry]) -> Vec<Picked<'a>> {
    let of = |roles: &[&str]| -> Vec<&'a Entry> { list.iter().copied().filter(|e| roles.contains(&role_of(e).0)).collect() };
    let bosses = of(&["boss"]);
    let enemies = of(&["enemy", "invader"]);
    let allies = of(&["ally"]);
    let npcs = of(&["NPC", "no combat"]);
    let spirits = of(&["spirit"]);
    let rank = list.iter().map(|e| type_rank(e)).min().unwrap_or(TYPES.len());
    let mut out = Vec::new();
    let mut push = |e: &'a Entry, tag: &'static str, side: Team, order: u8| out.push(Picked { e, tag, side, order, rank });
    if let Some(e) = best_of(&spirits, false) {
        push(e, "spirit", Team::AsSpawned, 4);
        if bosses.is_empty() && enemies.is_empty() && allies.is_empty() && npcs.is_empty() {
            return out;
        }
    }
    let source = best_of(&enemies, false)
        .or_else(|| best_of(&bosses, false))
        .or_else(|| best_of(&npcs, false))
        .or_else(|| best_of(&allies, true));
    let Some(source) = source else { return out };
    if let Some(e) = best_of(&bosses, false) {
        push(e, "boss", Team::AsSpawned, 0);
    }
    match best_of(&enemies, false) {
        Some(e) => push(e, role_of(e).0, Team::AsSpawned, 1),
        None => push(source, "enemy", Team::Raw(crate::config::TEAM_ENEMY), 1),
    }
    match best_of(&allies, true) {
        Some(e) => push(e, "ally", Team::AsSpawned, 2),
        None => push(source, "ally", Team::Ally, 2),
    }
    match best_of(&npcs, false) {
        Some(e) => push(e, "NPC", Team::AsSpawned, 3),
        None => push(source, "NPC", Team::Neutral, 3),
    }
    out
}

/// Rows whose id, name or English name matches `query` (case and accents
/// ignored; every word must appear) and the filter. Exact ids first, then
/// names starting with the query, then the rest. An empty query lists every
/// row of the filter (when it narrows anything), by name. Returns at most
/// `max` hits and how many matched.
pub fn search(query: &str, max: usize, filter: Filter) -> (Vec<Hit>, usize) {
    let q = fold(query.trim());
    if q.is_empty() {
        if !filter.narrows() {
            return (Vec::new(), 0);
        }
        let all = list(filter);
        let n = all.len();
        return (all.into_iter().take(max).collect(), n);
    }
    let words: Vec<&str> = q.split_whitespace().collect();
    let c = CATALOG.lock().unwrap_or_else(|e| e.into_inner());
    let mut scored: Vec<(u8, Picked)> = Vec::new();
    for p in filter.pick(&c) {
        let e = p.e;
        let id = e.id.to_string();
        let name = fold(&e.name);
        let english = fold(&e.english);
        let score = if id == q {
            0
        } else if name.starts_with(&q) || english.starts_with(&q) {
            1
        } else if words.iter().all(|w| name.contains(w) || english.contains(w)) {
            2
        } else if id.starts_with(&q) {
            3
        } else {
            continue;
        };
        scored.push((score, p));
    }
    scored.sort_by(|a, b| {
        a.0.cmp(&b.0)
            .then(a.1.rank.cmp(&b.1.rank))
            .then(a.1.e.name.cmp(&b.1.e.name))
            .then(a.1.e.chr.cmp(&b.1.e.chr))
            .then(a.1.order.cmp(&b.1.order))
            .then(a.1.e.id.cmp(&b.1.e.id))
    });
    let n = scored.len();
    (scored.into_iter().take(max).map(|(_, p)| hit_of(&p)).collect(), n)
}

fn hit_of(p: &Picked) -> Hit {
    let (e, tag) = (p.e, p.tag);
    // The tag already says how it spawns ([enemy], [ally], [NPC]): no "on
    // your side" / "as an enemy" after it (shorter rows).
    let label = if e.english.is_empty() || fold(&e.english) == fold(&e.name) {
        format!("[{tag}] {} ({})", e.name, e.id)
    } else {
        format!("[{tag}] {} / {} ({})", e.name, e.english, e.id)
    };
    let short = format!("{} [{tag}]", if e.name.is_empty() { &e.english } else { &e.name });
    let think = e.think.filter(|t| *t != e.id).unwrap_or(0);
    Hit { id: e.id, chr: e.chr, think, side: p.side, label, short }
}

/// Types of character (role tags of role_of), for the filters and lists.
pub const TYPES: [(&str, &[&str]); 5] = [
    ("Bosses", &["boss"]),
    ("Enemies", &["enemy"]),
    ("Invaders and hostile NPCs", &["invader"]),
    ("Spirit ashes and allies", &["spirit", "ally"]),
    ("Other NPCs", &["NPC", "no combat"]),
];

/// Position of a row's type in TYPES (bosses first).
fn type_rank(e: &Entry) -> usize {
    let tag = role_of(e).0;
    TYPES.iter().position(|t| t.1.contains(&tag)).unwrap_or(TYPES.len())
}

/// Every row of the filter, by type (bosses, enemies, invaders, spirits,
/// other NPCs) and then by name.
pub fn list(filter: Filter) -> Vec<Hit> {
    let c = CATALOG.lock().unwrap_or_else(|e| e.into_inner());
    let mut rows = filter.pick(&c);
    rows.sort_by_cached_key(|p| {
        (p.rank, fold(if p.e.name.is_empty() { &p.e.english } else { &p.e.name }), p.e.chr, p.order, p.e.id)
    });
    rows.iter().map(hit_of).collect()
}

/// How many rows the filter shows (for the dialog's counts).
pub fn count(filter: Filter) -> usize {
    let c = CATALOG.lock().unwrap_or_else(|e| e.into_inner());
    filter.pick(&c).len()
}

/// The game's NG+ scaling SpEffect rows (7400, 7410 ... 7680) with the
/// health and physical attack they multiply by, read from the loaded params
/// (empty before they load). Sorted by health.
pub fn scaling_rows() -> Vec<(i32, f32, f32)> {
    static ROWS: Mutex<Vec<(i32, f32, f32)>> = Mutex::new(Vec::new());
    let mut rows = ROWS.lock().unwrap_or_else(|e| e.into_inner());
    if rows.is_empty() {
        let Ok(repo) = (unsafe { SoloParamRepository::instance() }) else { return Vec::new() };
        for id in (7400..=7680).step_by(10) {
            if let Some(r) = repo.get::<SpEffectParam>(id as u32) {
                rows.push((id, r.max_hp_rate(), r.physics_attack_power_rate()));
            }
        }
        rows.sort_by(|a, b| a.1.total_cmp(&b.1).then(a.0.cmp(&b.0)));
        rows.dedup_by(|a, b| a.1 == b.1 && a.2 == b.2);
    }
    rows.clone()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn community_table_is_sorted_and_named() {
        let t = community_names();
        assert!(t.len() > 6000);
        assert!(t.windows(2).all(|w| w[0].0 < w[1].0));
        assert!(t.iter().any(|(i, n)| *i == 21300014 && n.contains("Margit")));
    }

    fn entry(id: u32, name: &str, think: Option<u32>, hp: u32) -> Entry {
        Entry {
            id,
            chr: (id / 10000) % 10000,
            chara_init: -1,
            boss: false,
            boss_name_id: -1,
            mask: 0,
            name: name.into(),
            name_source: "smithbox",
            english: name.into(),
            think,
            zones: &[],
            fighter: false,
            battle_goal: think.map(|_| 1),
            useful: false,
            title: String::new(),
            kind: "enemy",
            team: 6,
            npc_type: 0,
            hp,
            runes: 0,
            threat: 0,
        }
    }

    #[test]
    fn useful_keeps_one_row_per_character() {
        let mut rows = vec![
            entry(21300033, "Margit", Some(21300000), 900),
            entry(21300000, "Margit", Some(21300000), 900),
            entry(21300014, "Margit, the Fell Omen", Some(21300014), 900),
            entry(1002000, "Patrol Dummy", Some(1), 50),
            entry(81200000, "Merciless Chariot (Base)", Some(1), 0),
            entry(36610000, "Putrid Corpse", Some(1), 300),
        ];
        mark_useful(&mut rows);
        let mut ids: Vec<u32> = rows.iter().filter(|e| e.useful).map(|e| e.id).collect();
        ids.sort();
        assert_eq!(ids, vec![21300000, 21300014]);
    }

    #[test]
    fn every_character_has_its_variants() {
        // A boss with only boss rows: boss, and the same row as an enemy, an
        // ally and a neutral NPC.
        let mut margit = vec![entry(21300014, "Margit", Some(21300014), 900)];
        margit[0].boss = true;
        let refs: Vec<&Entry> = margit.iter().collect();
        let v: Vec<(&str, Team, u32)> = variants(&refs).iter().map(|p| (p.tag, p.side, p.e.id)).collect();
        assert_eq!(
            v,
            vec![
                ("boss", Team::AsSpawned, 21300014),
                ("enemy", Team::Raw(crate::config::TEAM_ENEMY), 21300014),
                ("ally", Team::Ally, 21300014),
                ("NPC", Team::Neutral, 21300014),
            ]
        );
        // A human with rows of each type: each on its own side.
        let mut m = vec![
            entry(523480030, "Millicent", Some(523480000), 900),
            entry(543480000, "Millicent", Some(543480000), 900),
            entry(533481030, "Millicent", Some(533480000), 900),
        ];
        for (e, team) in m.iter_mut().zip([26, 27, 2]) {
            e.chr = 0;
            e.team = team;
        }
        let refs: Vec<&Entry> = m.iter().collect();
        let v: Vec<(&str, Team, u32)> = variants(&refs).iter().map(|p| (p.tag, p.side, p.e.id)).collect();
        assert_eq!(
            v,
            vec![
                ("invader", Team::AsSpawned, 543480000),
                ("ally", Team::AsSpawned, 533481030),
                ("NPC", Team::AsSpawned, 523480030),
            ]
        );
        // A spirit ash is only itself.
        let mut ash = vec![entry(121000000, "[Spirit Summon] Black Knife Tiche", Some(121000000), 900)];
        ash[0].team = 47;
        let refs: Vec<&Entry> = ash.iter().collect();
        assert_eq!(variants(&refs).len(), 1);
    }

    #[test]
    fn a_character_keeps_one_row_per_type() {
        static PLACED: [u16; 1] = [3];
        let mut rows = vec![
            entry(523480000, "Millicent", Some(523480000), 900),
            entry(523480030, "Millicent", Some(523480000), 900),
            entry(543480000, "Millicent", Some(543480000), 900),
            entry(543480040, "Millicent", Some(543480000), 900),
            entry(533480000, "Millicent", Some(533480000), 900),
            entry(533481030, "Millicent", Some(533480000), 900),
            // A friendly NPC row (28), placed: the co-op summons still win.
            entry(523480340, "Millicent", Some(523480000), 900),
            // A summon with an AI of its own (Haligtree), placed and with a
            // lower id: the AI the other summons share still wins.
            entry(533480056, "Millicent", Some(533481000), 900),
        ];
        for (e, team) in rows.iter_mut().zip([26, 26, 27, 27, 2, 2, 28, 2]) {
            e.chr = 0;
            e.team = team;
        }
        rows[1].zones = &PLACED;
        rows[5].zones = &PLACED;
        rows[6].zones = &PLACED;
        rows[7].zones = &PLACED;
        mark_useful(&mut rows);
        let mut ids: Vec<u32> = rows.iter().filter(|e| e.useful).map(|e| e.id).collect();
        ids.sort();
        // NPC and ally: the placed rows; invader: the base row.
        assert_eq!(ids, vec![523480030, 533481030, 543480000]);
    }

    #[test]
    fn boss_forms_get_their_health_bar_names() {
        static PLACED: [u16; 1] = [87];
        let mut rows = vec![
            entry(21200000, "Malenia, Blade of Miquella", Some(21200000), 2489),
            entry(21200056, "Malenia, Blade of Miquella", Some(21200000), 2489),
            entry(21202000, "Malenia, Blade of Miquella", Some(21200000), 2489),
            entry(21202056, "Malenia, Blade of Miquella", Some(21200000), 2489),
            entry(523480056, "Millicent", Some(523480000), 900),
            entry(21201000, "Malenia, Blade of Miquella", Some(21201000), 2489),
        ];
        rows[1].boss = true;
        rows[1].zones = &PLACED;
        rows[3].boss = true;
        rows[3].zones = &PLACED;
        rows[4].chr = 0;
        rows[4].boss = true; // a human boss: its model c0000 must not make others bosses
        let mut bars = std::collections::BTreeMap::new();
        bars.insert(2120, vec![(902120000, "Malenia, Blade of Miquella".to_string()), (902120001, "Malenia, Goddess of Rot".to_string())]);
        mark_bosses(&mut rows, &bars);
        let name = |id: u32| rows.iter().find(|e| e.id == id).unwrap().name.clone();
        assert_eq!(name(21200056), "Malenia, Blade of Miquella");
        assert_eq!(name(21202056), "Malenia, Goddess of Rot");
        assert_eq!(name(21202000), "Malenia, Goddess of Rot");
        assert!(rows[0].boss && rows[2].boss, "the base rows of a boss model are bosses");
        assert_eq!(rows[3].boss_name_id, 902120001);
        // Found in game by their model parts: 21201000 is her second form,
        // the 21202xxx rows a piece of her Scarlet Aeonia.
        fix_forms(&mut rows);
        let name = |id: u32| rows.iter().find(|e| e.id == id).unwrap().name.clone();
        assert_eq!(name(21201000), "Malenia, Goddess of Rot");
        assert_eq!(rows[5].boss_name_id, 902120001);
        assert!(name(21202056).contains("Scarlet Aeonia"));
        for e in rows.iter_mut() {
            e.hp = 2489;
            e.name_source = "game";
        }
        mark_useful(&mut rows);
        let useful: Vec<u32> = rows.iter().filter(|e| e.useful).map(|e| e.id).collect();
        assert!(useful.contains(&21200056) && useful.contains(&21201000), "{useful:?}");
        assert!(!useful.contains(&21202056), "{useful:?}");
    }

    #[test]
    fn humans_spawn_with_the_maps_model_and_equipment() {
        let p = placement(523480056).expect("Millicent is placed");
        assert_eq!((p.3, p.4), (0, 23483));
        let m = placement(21200056).expect("Malenia is placed");
        assert_eq!(m.3, -1, "Malenia's model is her own");
    }

    #[test]
    fn zone_data_parses() {
        assert!(zones().len() > 100, "{}", zones().len());
        assert!(areas().contains(&"Catacombs"));
        assert!(zones().iter().any(|z| z.name == "Limgrave" && z.area == "The Lands Between"));
        let p = placement(1200020).expect("placed");
        assert_eq!(p.2, 1200000);
        assert!(!zones_of_area(0).is_empty());
    }

    #[test]
    fn fold_ignores_case_and_accents() {
        assert_eq!(fold("Kalé Ñandú"), "kale nandu");
    }
}
