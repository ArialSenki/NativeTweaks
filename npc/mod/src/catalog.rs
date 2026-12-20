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
    /// The game's area scaling of the row (NpcParam spEffectID3, a SpEffect
    /// that multiplies health): SpEffect id, health and attack rates.
    pub area: Option<(i32, f32, f32)>,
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
/// The area scaling SpEffect a row carries (its spEffectID3 in every row
/// the game scales: Margit 21300014 has 7030, x1.66 health), when it changes
/// health.
fn area_scaling(repo: &SoloParamRepository, id: i32) -> Option<(i32, f32, f32)> {
    let r = repo.get::<SpEffectParam>(u32::try_from(id).ok().filter(|i| *i > 0)?)?;
    let (hp, atk) = (r.max_hp_rate(), r.physics_attack_power_rate());
    (hp > 0.0 && (hp - 1.0).abs() > 0.001).then_some((id, hp, atk))
}

/// Health a row spawns with: its NpcParam health times its area scaling.
pub fn scaled_hp(e: &Entry) -> u32 {
    match e.area {
        Some((_, hp, _)) => (e.hp as f32 * hp).round() as u32,
        None => e.hp,
    }
}

/// Where the game places a row and how strong it is, for list rows:
/// "4174 HP - Stormveil Castle +2". Empty when there is nothing to say.
pub fn place_and_health(e: &Entry) -> String {
    // Health first: the talk menu cuts long rows (seen in game 22-11).
    let mut parts = Vec::new();
    if e.hp > 1 {
        parts.push(format!("{} HP", scaled_hp(e)));
    }
    if let Some(first) = e.zones.first().and_then(|z| zones().get(*z as usize)) {
        let more = e.zones.len() - 1;
        parts.push(if more > 0 { format!("{} +{more}", first.name) } else { first.name.to_string() });
    }
    parts.join(" - ")
}

/// Every zone of a row and its area scaling, for a spawned character's page.
pub fn details_of(id: u32) -> Option<(String, String)> {
    let c = CATALOG.lock().unwrap_or_else(|e| e.into_inner());
    let e = &c[c.binary_search_by_key(&id, |e| e.id).ok()?];
    let names: Vec<&str> = e.zones.iter().filter_map(|z| zones().get(*z as usize)).map(|z| z.name).collect();
    // At most four zones: the row is one line.
    let place = match names.len() {
        0 => "not placed in the game's maps".to_string(),
        1..=4 => names.join(", "),
        n => format!("{} +{}", names[..4].join(", "), n - 4),
    };
    let strength = match e.area {
        // "4174 (base 2521, area scaling x1.66, attack x1.50)": the talk menu
        // translates each part inside the brackets (lang::tr_row).
        Some((_, hp, atk)) => format!("{} (base {}, area scaling x{hp:.2}, attack x{atk:.2})", scaled_hp(e), e.hp),
        None => format!("{} (no area scaling)", e.hp),
    };
    Some((place, strength))
}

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
            area: area_scaling(repo, row.sp_effect_id3()),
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
    let shown: Vec<Picked> = scored.into_iter().take(max).map(|(_, p)| p).collect();
    (hits_of(&shown), n)
}

// ---- names as the lists show them
//
// A row's name and its community (English) name often say the same thing
// twice ("Dryleaf Dane / Dryleaf Dane (Co-op) (Ancient Ruins of Rauh - North
// Church of the Bud)"). The lists show the name once, with what the English
// name adds as short qualifiers after it: "Dryleaf Dane (North Church of the
// Bud)". Only the text shown changes; the search still reads both names.

/// A qualifier after a name: "(Boss)" or " - Castle Ensis". Square
/// brackets in the community names ("[Boss]", "[Spirit Summon]") are read as
/// parentheses: in a row only the tag is in brackets ("[boss] ...").
#[derive(Clone, Debug, PartialEq)]
enum Qual {
    Paren(String),
    Dash(String),
}

impl Qual {
    fn text(&self) -> &str {
        match self {
            Qual::Paren(t) | Qual::Dash(t) => t,
        }
    }

    fn with_text(&self, t: String) -> Qual {
        match self {
            Qual::Paren(_) => Qual::Paren(t),
            Qual::Dash(_) => Qual::Dash(t),
        }
    }

    fn render(&self) -> String {
        match self {
            Qual::Paren(t) => format!(" ({t})"),
            Qual::Dash(t) => format!(" - {t}"),
        }
    }
}

/// Text that is only qualifiers: "(a) [b] - c (d)". None when anything else
/// is in it (words that change the name: "Giant Red Bear" is not "Red Bear").
fn parse_quals(s: &str) -> Option<Vec<Qual>> {
    let mut out = Vec::new();
    let mut rest = s.trim();
    while !rest.is_empty() {
        let (open, close) = match rest.as_bytes()[0] {
            b'(' => ('(', ')'),
            b'[' => ('[', ']'),
            // "{Godskin Duo)": a typo of the community names.
            b'{' => ('{', ')'),
            // "-Passive Battle State-": the game's way to mark a state.
            b'-' if rest.len() > 2 && !rest[1..].starts_with([' ', '-']) => {
                let body = &rest[1..];
                let end = body.find('-').filter(|i| body[i + 1..].is_empty() || body[i + 1..].starts_with(' '))?;
                let t = body[..end].trim();
                if t.is_empty() {
                    return None;
                }
                out.push(Qual::Paren(t.to_string()));
                rest = body[end + 1..].trim_start();
                continue;
            }
            b'-' if rest.starts_with("- ") => {
                // Up to the next qualifier.
                let body = &rest[2..];
                let end = [" (", " [", " - "].iter().filter_map(|m| body.find(m)).min().unwrap_or(body.len());
                let t = body[..end].trim();
                if t.is_empty() {
                    return None;
                }
                out.push(Qual::Dash(t.to_string()));
                rest = body[end..].trim_start();
                continue;
            }
            _ => return None,
        };
        let mut depth = 0;
        let mut end = None;
        for (i, c) in rest.char_indices() {
            if c == open || (open == '{' && c == '(') {
                depth += 1;
            } else if c == close || (open == '{' && c == '}') {
                depth -= 1;
                if depth == 0 {
                    end = Some(i);
                    break;
                }
            }
        }
        let end = end?;
        let t = rest[1..end].trim();
        if !t.is_empty() {
            out.push(Qual::Paren(t.to_string()));
        }
        rest = rest[end + 1..].trim_start();
    }
    Some(out)
}

/// A name and its qualifiers: "Wandering Noble (Gravesite Plain) - Castle
/// Ensis" is "Wandering Noble" and two qualifiers. Names without any keep
/// everything as the name. Bracketed words before the name ("[Spirit
/// Summon] Mimic Tear") are qualifiers too, put first.
fn split_name(s: &str) -> (&str, Vec<Qual>) {
    let mut lead = Vec::new();
    let mut s = s;
    while let Some(r) = s.strip_prefix('[') {
        let Some(end) = r.find(']') else { break };
        let (t, rest) = (r[..end].trim(), r[end + 1..].trim_start());
        if t.is_empty() || t.contains('[') || rest.is_empty() {
            break;
        }
        lead.push(Qual::Paren(t.to_string()));
        s = rest;
    }
    for (i, _) in s.char_indices() {
        let r = &s[i..];
        if i > 0 && [" (", " [", " {", " -"].iter().any(|m| r.starts_with(m)) {
            if let Some(q) = parse_quals(r) {
                lead.extend(q);
                return (&s[..i], lead);
            }
        }
    }
    (s, lead)
}

/// Words of a name, folded, without punctuation and "'s" ("Malenia's" is
/// "malenia"): to see that two names say the same in another order or form.
fn words(s: &str) -> std::collections::BTreeSet<String> {
    fold(s)
        .split(|c: char| !c.is_alphanumeric())
        .filter(|w| !w.is_empty() && *w != "s")
        .map(str::to_string)
        .collect()
}

/// Every word of `a` is in `b`, in any order, allowing one wrong letter in
/// words of four letters or more ("Count Ymir, Hight Priest" in the
/// community names is "Count Ymir, High Priest").
fn same_words(a: &str, b: &str) -> bool {
    let wb = words(b);
    let close = |x: &str, y: &str| -> bool {
        let (x, y): (Vec<char>, Vec<char>) = (x.chars().collect(), y.chars().collect());
        if x.len().min(y.len()) < 4 || x.len().abs_diff(y.len()) > 1 {
            return false;
        }
        // One edit: skip the first difference in the longer (or both).
        let n = x.iter().zip(&y).take_while(|(p, q)| p == q).count();
        let (xs, ys) = (&x[n..], &y[n..]);
        xs.get(1..) == ys.get(1..) || xs.get(1..) == Some(ys) || Some(xs) == ys.get(1..)
    };
    words(a).iter().all(|w| wb.contains(w) || wb.iter().any(|v| close(w, v)))
}

/// The parts of a zone's name: "Siofra River / Nokron" is "Siofra River"
/// and "Nokron"; "Leyndell, Royal Capital" is "Leyndell" and "Royal
/// Capital".
fn zone_parts(z: &str) -> impl Iterator<Item = &str> {
    z.split([',', '/']).flat_map(|p| p.split(" - ")).map(str::trim).filter(|p| !p.is_empty())
}

/// Folded zone and area names (and the parts of a zone's name), to tell a
/// place qualifier.
fn place_names() -> &'static std::collections::HashSet<String> {
    static P: std::sync::OnceLock<std::collections::HashSet<String>> = std::sync::OnceLock::new();
    P.get_or_init(|| {
        zones()
            .iter()
            .flat_map(|z| std::iter::once(z.name).chain(zone_parts(z.name)))
            .map(fold)
            .chain(areas().iter().map(|a| fold(a)))
            .collect()
    })
}

/// "Gravesite Plain", "Southwest Gravesite Plain": a region the game's maps
/// name, which a qualifier can leave out when it says a place inside it.
fn is_region(s: &str) -> bool {
    let f = fold(s.trim());
    let f = ["northwest ", "northeast ", "southwest ", "southeast ", "north ", "south ", "east ", "west ", "central "]
        .iter()
        .find_map(|p| f.strip_prefix(p))
        .map_or(f.clone(), str::to_string);
    // "Foot of the Jagged Peak": a part of a region the maps name.
    place_names().iter().any(|p| f == *p || f.ends_with(&format!(" {p}")))
}

/// "phase 2", "Phase 2", "2nd phase", "second form": the short "(phase 2)".
fn stage_of(s: &str) -> Option<String> {
    let f = fold(s.trim());
    let w: Vec<&str> = f.split_whitespace().collect();
    let num = |x: &str| -> Option<u32> {
        let n = ["", "first", "second", "third", "fourth", "fifth"].iter().position(|o| *o == x).map(|n| n as u32);
        n.or_else(|| x.trim_end_matches(|c: char| c.is_ascii_alphabetic()).parse().ok().filter(|_| x.chars().next().is_some_and(|c| c.is_ascii_digit())))
    };
    let kinds = ["phase", "form", "stage"];
    match w.as_slice() {
        [k, n] if kinds.contains(k) => Some(format!("{k} {}", num(n)?)),
        [n, k] if kinds.contains(k) => Some(format!("{k} {}", num(n)?)),
        _ => None,
    }
}

/// Qualifiers worth showing after `core` in a row tagged `tag` whose zone
/// (shown after the health) is `zone`:
///  - the name is not repeated inside them ("X - Phase 2 X" is "X (phase 2)");
///  - "phase 2", "2nd phase"... are "(phase 2)";
///  - "(Gravesite Plain - Western Nameless Mausoleum)" and "(Gravesite Plain)
///    - Castle Ensis" say only the place: "(Western Nameless Mausoleum)";
///  - none that says what the tag says ("(Boss)" in a [boss] row) or the zone
///    the row shows anyway;
///  - each once.
fn simplify(core: &str, quals: Vec<Qual>, tag: &str, zone: Option<&str>) -> Vec<Qual> {
    simplify_places(core, quals, tag, zone).0
}

/// simplify, and whether a qualifier it keeps names a place (a region the
/// maps name, or a place it said inside one: "(Western Nameless
/// Mausoleum)"; a list row then need not show its zone, fit_row).
fn simplify_places(core: &str, quals: Vec<Qual>, tag: &str, zone: Option<&str>) -> (Vec<Qual>, bool) {
    let core_f = fold(core.trim());
    let mut q: Vec<Qual> = Vec::new();
    let mut place: Vec<bool> = Vec::new();
    for x in quals {
        let mut t = x.text().to_string();
        // The name inside its own qualifier ("Phase 2 X"), as whole words:
        // not inside a longer word or a place named after it ("(Lamenter's
        // Gaol)" of "Lamenter" is a place, not "'s Gaol").
        if !core_f.is_empty() && !is_region(&t) {
            let ft = fold(&t);
            // (Chinese and Japanese text has no spaces between words.)
            let letter = |c: char| c.is_alphanumeric() && (c as u32) < 0x2E80;
            let whole = |i: usize| {
                let before = ft[..i].chars().next_back();
                let after = ft[i + core_f.len()..].chars().next();
                !before.is_some_and(letter) && !after.is_some_and(|c| letter(c) || c == '\'' || c == '’')
            };
            if let Some(i) = ft.find(&core_f).filter(|i| whole(*i)) {
                let cut: String = t.chars().take(fold(&t)[..i].chars().count()).collect();
                let after: String = t.chars().skip(cut.chars().count() + core_f.chars().count()).collect();
                t = format!("{} {}", cut.trim(), after.trim())
                    .trim_matches(|c: char| c.is_whitespace() || c == '-' || c == ',' || c == ':')
                    .to_string();
                if t.is_empty() {
                    continue;
                }
            }
        }
        if let Some(s) = stage_of(&t) {
            q.push(Qual::Paren(s));
            place.push(false);
            continue;
        }
        let mut is_place = is_region(&t);
        // "(Region - Place)": the place.
        if let Some((a, b)) = t.split_once(" - ") {
            if is_region(a) && !b.trim().is_empty() {
                t = b.trim().to_string();
                is_place = true;
            }
        }
        // "(Region) - Place": "(Place)".
        if let (Qual::Dash(_), Some(Qual::Paren(prev))) = (&x, q.last()) {
            if is_region(prev) {
                q.pop();
                q.push(Qual::Paren(t));
                // (Its place flag stays: true.)
                continue;
            }
        }
        q.push(x.with_text(t));
        place.push(is_place);
    }
    let said_by_tag: &[&str] = match tag {
        "boss" => &["boss"],
        "invader" => &["invader"],
        "NPC" => &["npc"],
        "ally" => &["co-op"],
        "spirit" => &["spirit summon", "spirit ash", "spirit"],
        _ => &[],
    };
    // The zone in any form ("Leyndell - Royal Capital" is "Leyndell, Royal
    // Capital"), or a part of it: "(Siofra River)" in a row whose zone is
    // "Siofra River / Nokron".
    let zone_names: Vec<String> = zone.map_or(Vec::new(), |z| std::iter::once(z).chain(zone_parts(z)).map(fold).collect());
    let zone: Vec<_> = zone_names.iter().map(|z| words(z)).collect();
    let mut out: Vec<Qual> = Vec::new();
    let mut places = false;
    for (mut x, is_place) in q.into_iter().zip(place) {
        // "(Gael Tunnel Boss)" in a row whose zone is "Gael Tunnel":
        // "(Boss)".
        let ft = fold(x.text());
        if let Some(rest) = zone_names.iter().find_map(|z| ft.strip_prefix(&format!("{z} "))) {
            let n = rest.chars().count();
            let t: String = x.text().chars().skip(x.text().chars().count() - n).collect();
            x = x.with_text(t.trim().to_string());
        }
        let f = fold(x.text());
        if said_by_tag.contains(&f.as_str()) || zone.contains(&words(x.text())) {
            continue;
        }
        if !out.iter().any(|o| fold(o.text()) == f) {
            places |= is_place;
            out.push(x);
        }
    }
    (out, places)
}

/// A name and its qualifiers, one space between words ("Tree Sentinel
/// (Leyndell)" has two in the community names).
fn render(core: &str, quals: &[Qual]) -> String {
    let mut s = core.trim().to_string();
    for q in quals {
        s.push_str(&q.render());
    }
    s.split_whitespace().collect::<Vec<_>>().join(" ")
}

/// The name a list row shows (without the tag, id and health): the row's
/// name once (the game's, in the game's language) and what its English name
/// adds as short qualifiers. An English name that is another name
/// ("Malenia, Goddess of Rot" / "Malenia, Blade of Miquella"; a game in
/// another language) is left out: the talk menu cuts long rows (seen in game
/// 23-11 at 800 px), and returned apart: hit_of adds it only to tell two
/// rows apart. The search reads both names either way. Also returned:
/// whether a qualifier of the name names a place (fit_row).
/// `tag`: the row's tag ("" = none); `zone`: the zone shown after it.
fn names_of(e: &Entry, tag: &str, zone: Option<&str>) -> (String, Option<String>, bool) {
    let name = if e.name.is_empty() { e.english.as_str() } else { e.name.as_str() };
    let (core, mut quals) = split_name(name);
    let mut other: Option<&str> = None;
    let english = e.english.as_str();
    let (fname, fenglish) = (fold(name), fold(english));
    if !english.is_empty() && !fname.contains(&fenglish) && !same_words(english, name) {
        // The English name with the name taken out: only qualifiers left?
        let fcore = fold(core);
        let rest = fenglish.find(&fcore).filter(|_| !fcore.trim().is_empty()).and_then(|i| {
            // fold keeps one char per char: the same span in the English name.
            let start = fenglish[..i].chars().count();
            let len = fcore.chars().count();
            let before: String = english.chars().take(start).collect();
            let after: String = english.chars().skip(start + len).collect();
            parse_quals(&format!("{before} {after}"))
        });
        match rest {
            Some(r) => {
                for q in r {
                    if !quals.contains(&q) {
                        quals.push(q);
                    }
                }
            }
            None => other = Some(english),
        }
    }
    let (quals, places) = simplify_places(core, quals, tag, zone);
    let s = render(core, &quals);
    let other = other.map(|o| {
        let (ocore, oquals) = split_name(o);
        render(ocore, &simplify(ocore, oquals, tag, zone))
    });
    (s, other, places)
}

/// A row's English (community) name when it is another name than the one
/// the lists show, for a spawned character's page (catalogue built).
pub fn other_name(id: i32) -> Option<String> {
    let c = CATALOG.lock().unwrap_or_else(|e| e.into_inner());
    let e = &c[c.binary_search_by_key(&(id as u32), |e| e.id).ok()?];
    names_of(e, "", None).1
}

/// The width a list row may take, in characters. The talk menu shows about
/// 798 px of a row at 800 px wide; its font is proportional: rows measured
/// in game (23-11, r159-test15 screenshots) take 9.4 to 10.4 px per
/// character, so the densest (capitals, digits: "[NPC] Demi-Human
/// Swordmaster Onze (Boss) (58100980) - 7442 HP - Belurat Gaol") fit 76
/// characters. Two characters of margin: 74.
pub const ROW_FIT: usize = 74;

/// A row's width for ROW_FIT, in characters, its health counted with at
/// least five digits (human NPCs have 10000 and more in game).
fn row_width(head: &str, hp: Option<&str>, zone: Option<&str>) -> usize {
    let mut w = head.chars().count();
    if let Some(h) = hp {
        let digits = h.chars().take_while(|c| c.is_ascii_digit()).count();
        w += 3 + h.chars().count() + 5usize.saturating_sub(digits);
    }
    if let Some(z) = zone {
        w += 3 + z.chars().count();
    }
    w
}

/// "[tag] name (id) - health - zone", made to fit ROW_FIT when it can, in
/// this order: no zone when a qualifier of the name already names a place;
/// the zone's last part ("Leyndell, Royal Capital": "Royal Capital"); the
/// zone cut with "…"; then, in a [boss] row, the community words the tag
/// already says ("Healthbar", "(Miniboss)"). The name and the id are never
/// cut; a spawned character's page shows every zone.
/// `keep_zone`: a row that would read like another without its zone (hits_of)
/// keeps some of it, even past ROW_FIT.
fn fit_row(tag: &str, name: &str, id: u32, hp: Option<String>, zone: Option<String>, places: bool, keep_zone: bool) -> String {
    let head = format!("[{tag}] {name} ({id})");
    let hp = hp.as_deref();
    let join = |head: &str, zone: Option<&str>| {
        let mut s = head.to_string();
        for part in [hp, zone].into_iter().flatten() {
            s.push_str(" - ");
            s.push_str(part);
        }
        s
    };
    let fits = |head: &str, zone: Option<&str>| row_width(head, hp, zone) <= ROW_FIT;
    let Some(zone) = zone else { return join(&head, None) };
    if fits(&head, Some(&zone)) {
        return join(&head, Some(&zone));
    }
    if places && !keep_zone {
        return join(&head, None);
    }
    // "Leyndell, Royal Capital +2": "Royal Capital +2".
    let (place, more) = match zone.rsplit_once(" +") {
        Some((p, m)) if m.chars().all(|c| c.is_ascii_digit()) => (p, format!(" +{m}")),
        _ => (zone.as_str(), String::new()),
    };
    let last = [" - ", ", "].iter().filter_map(|s| place.rfind(s).map(|i| i + s.len())).max().map_or(place, |i| &place[i..]);
    let short = format!("{last}{more}");
    if fits(&head, Some(&short)) {
        return join(&head, Some(&short));
    }
    // Cut with "…" (its "+2" kept), when three characters of it or more fit.
    let room = ROW_FIT.saturating_sub(row_width(&head, hp, None) + 3 + 1 + more.chars().count());
    if room >= 3 {
        let cut: String = last.chars().take(room).collect::<String>().trim_end().to_string();
        return join(&head, Some(&format!("{cut}…{more}")));
    }
    if keep_zone {
        // Its first letters, which tell it from another row's zone.
        let cut: String = last.chars().take(3).collect::<String>().trim_end().to_string();
        return join(&head, Some(&if cut.chars().count() < last.chars().count() { format!("{cut}…{more}") } else { short }));
    }
    let mut name = name.to_string();
    if tag == "boss" {
        for w in [" (Miniboss)", " Healthbar"] {
            name = name.replacen(w, "", 1);
        }
    }
    join(&format!("[{tag}] {name} ({id})"), None)
}

/// The first zone a row's label shows (place_and_health).
fn shown_zone(e: &Entry) -> Option<&'static str> {
    e.zones.first().and_then(|z| zones().get(*z as usize)).map(|z| z.name)
}

/// A row's name for a spawned character's rows and page: the list row's name
/// without the tag, the English name or the zone (catalogue built).
pub fn short_name(id: i32) -> Option<String> {
    let c = CATALOG.lock().unwrap_or_else(|e| e.into_inner());
    let e = &c[c.binary_search_by_key(&(id as u32), |e| e.id).ok()?];
    Some(short_name_of(e)).filter(|n| !n.is_empty())
}

/// The rows of a list. Two rows that would read the same (but for their id)
/// keep what tells them apart: first every qualifier but the zone the row
/// shows anyway (Messmer the Impaler's two boss rows, one of them "(Boss)" in
/// its English name), then that zone too, then the English name too
/// ("Malenia, Goddess of Rot / Malenia, Blade of Miquella").
fn hits_of(rows: &[Picked]) -> Vec<Hit> {
    let key = |h: &Hit| h.label.replacen(&format!(" ({})", h.id), "", 1);
    let mut hits: Vec<Hit> = rows.iter().map(|p| hit_of(p, 0)).collect();
    for level in 1..=3 {
        let mut seen: std::collections::HashMap<String, usize> = Default::default();
        for h in &hits {
            *seen.entry(key(h)).or_default() += 1;
        }
        // The rows that read the same, by what they read, and what they
        // would read one level up.
        let mut groups: std::collections::HashMap<String, Vec<(usize, Hit)>> = Default::default();
        for (i, (h, p)) in hits.iter().zip(rows).enumerate() {
            if seen[&key(h)] > 1 {
                groups.entry(key(h)).or_default().push((i, hit_of(p, level)));
            }
        }
        // A level that tells none of them apart is not taken: it would only
        // add words the row already shows ("Crab (Siofra River) - Siofra
        // River / Nokron").
        for (_, g) in groups {
            if g.iter().any(|(_, n)| key(n) != key(&g[0].1)) {
                for (i, n) in g {
                    hits[i] = n;
                }
            }
        }
    }
    hits
}

/// One list row. `level` 0: short; 1: every qualifier, even those the tag
/// already says, but the zone the row shows; 2: the zone too; 3: and the
/// English name when it is another name (hits_of).
fn hit_of(p: &Picked, level: u8) -> Hit {
    let (e, tag) = (p.e, p.tag);
    // The tag already says how it spawns ([enemy], [ally], [NPC]): no "on
    // your side" / "as an enemy" after it (shorter rows).
    // Where the game has it and the health it spawns with (AaaBbb3334),
    // made to fit the talk menu (fit_row).
    let (name, other, places) = match level {
        0 => names_of(e, tag, shown_zone(e)),
        1 => names_of(e, "", shown_zone(e)),
        _ => names_of(e, "", None),
    };
    let name = match other {
        Some(o) if level > 2 => format!("{name} / {o}"),
        _ => name,
    };
    let hp = (e.hp > 1).then(|| format!("{} HP", scaled_hp(e)));
    let zone = shown_zone(e).map(|z| match e.zones.len() - 1 {
        0 => z.to_string(),
        more => format!("{z} +{more}"),
    });
    // (Two rows that would read the same keep their zones: level > 0.)
    let label = fit_row(tag, &name, e.id, hp, zone, places, level > 0);
    let short = match short_name_of(e) {
        n if n.is_empty() => format!("{} [{tag}]", e.english),
        n => format!("{n} [{tag}]"),
    };
    let think = e.think.filter(|t| *t != e.id).unwrap_or(0);
    Hit { id: e.id, chr: e.chr, think, side: p.side, label, short }
}

/// short_name of an entry ("" when it has no name).
fn short_name_of(e: &Entry) -> String {
    if e.name.is_empty() {
        return String::new();
    }
    let (core, quals) = split_name(&e.name);
    render(core, &simplify(core, quals, "", None))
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
    hits_of(&rows)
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
mod offline;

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
            area: None,
        }
    }

    #[test]
    fn list_rows_show_area_health() {
        let mut e = entry(21300014, "Margit", None, 2521);
        assert_eq!(place_and_health(&e), "2521 HP");
        e.area = Some((7030, 1.656, 1.495));
        assert_eq!(scaled_hp(&e), 4175);
        assert_eq!(place_and_health(&e), "4175 HP");
        e.hp = 1;
        assert_eq!(place_and_health(&e), "");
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

    /// A list row of `e` tagged `tag`, as list() shows it.
    fn label(e: &Entry, tag: &'static str) -> String {
        hit_of(&Picked { e, tag, side: Team::AsSpawned, order: 0, rank: 0 }, 0).label
    }

    fn named(id: u32, name: &str, english: &str) -> Entry {
        let mut e = entry(id, name, Some(id), 900);
        e.english = english.into();
        e.name_source = "game";
        e
    }

    #[test]
    fn a_phase_does_not_repeat_the_name() {
        for english in [
            "Godrick the Grafted (Phase 2)",
            "Godrick the Grafted - Phase 2 Godrick the Grafted",
            "Godrick the Grafted (Godrick the Grafted, 2nd phase)",
            "Godrick the Grafted [Second Phase]",
        ] {
            let e = named(10001000, "Godrick the Grafted", english);
            assert_eq!(label(&e, "boss"), "[boss] Godrick the Grafted (phase 2) (10001000) - 900 HP", "{english}");
        }
        // The boss forms mark_bosses names keep their short suffix.
        let e = named(10002000, "Abductor Virgin (form 2)", "Abductor Virgin");
        assert_eq!(label(&e, "boss"), "[boss] Abductor Virgin (form 2) (10002000) - 900 HP");
        assert_eq!(stage_of("phase two"), None);
        assert_eq!(stage_of("3rd form").as_deref(), Some("form 3"));
    }

    #[test]
    fn long_rows_fit_the_talk_menu() {
        let hp = |s: &str| Some(s.to_string());
        let zone = |s: &str| Some(s.to_string());
        // Fits: as it is.
        assert_eq!(
            fit_row("boss", "Margit, the Fell Omen", 21300014, hp("4175 HP"), zone("Stormhill"), false, false),
            "[boss] Margit, the Fell Omen (21300014) - 4175 HP - Stormhill"
        );
        // 1. The name already names a place: no zone.
        assert_eq!(
            fit_row("enemy", "Knight of the Solitary Gaol (Western Nameless Mausoleum)", 524240080, hp("14285 HP"), zone("Gravesite Plain"), true, false),
            "[enemy] Knight of the Solitary Gaol (Western Nameless Mausoleum) (524240080) - 14285 HP"
        );
        // 2. The zone's last part.
        assert_eq!(
            fit_row("enemy", "Guardian Golem (Leyndell)", 46600034, hp("19389 HP"), zone("Leyndell, Royal Capital"), false, false),
            "[enemy] Guardian Golem (Leyndell) (46600034) - 19389 HP - Royal Capital"
        );
        // 3. The zone cut (health counted with five digits).
        let r = fit_row("boss", "Beastman of Farum Azula (Cleaver)", 39702072, hp("250 HP"), zone("Crumbling Farum Azula"), false, false);
        assert_eq!(r, "[boss] Beastman of Farum Azula (Cleaver) (39702072) - 250 HP - Crumblin…");
        assert_eq!(r.chars().count() + 2, ROW_FIT);
        // Its other zones stay counted.
        let r = fit_row("boss", "Beastman of Farum Azula (Cleaver)", 39702072, hp("250 HP"), zone("Crumbling Farum Azula +2"), false, false);
        assert_eq!(r, "[boss] Beastman of Farum Azula (Cleaver) (39702072) - 250 HP - Crumb… +2");
        // 4. Still too long: a [boss] row loses the community words its tag says;
        // other rows keep them. The name and the id are never cut.
        let name = "Dragonkin Soldier of Nokstella Healthbar (Miniboss) (Unscaled)";
        assert_eq!(
            fit_row("boss", name, 46500960, hp("2239 HP"), zone("Ainsel River / Lake of Rot"), false, false),
            "[boss] Dragonkin Soldier of Nokstella (Unscaled) (46500960) - 2239 HP"
        );
        assert_eq!(
            fit_row("enemy", name, 46500960, hp("2239 HP"), zone("Ainsel River / Lake of Rot"), false, false),
            format!("[enemy] {name} (46500960) - 2239 HP")
        );
    }

    #[test]
    fn the_english_name_shows_only_what_it_adds() {
        let rauh = zones().iter().position(|z| z.name == "Rauh Base").unwrap() as u16;
        let zs: &'static [u16] = Box::leak(Box::new([rauh]));
        let mut e = named(534250094, "Dryleaf Dane", "Dryleaf Dane (Co-op) (Ancient Ruins of Rauh - North Church of the Bud)");
        e.zones = zs;
        // The tag says co-op, the region is the zone's: the place only.
        // (Its zone left out to fit the talk menu: the place it names is enough.)
        assert_eq!(label(&e, "ally"), "[ally] Dryleaf Dane (North Church of the Bud) (534250094) - 900 HP");
        // Another tag keeps what the row is in the game.
        // (Too long for the talk menu with its zone: the place it names is
        // enough, fit_row.)
        assert_eq!(label(&e, "enemy"), "[enemy] Dryleaf Dane (Co-op) (North Church of the Bud) (534250094) - 900 HP");
        // Contained, in another order or with a typo of the community names.
        for (name, english) in [
            ("Abductor Virgin (form 2)", "Abductor Virgin"),
            ("Swordhand of Night Jolán", "Swordhand of Night Jolan"),
            ("Beastman of Farum Azula (Throwing Knife)", "Azula Beastman"),
            ("Count Ymir, High Priest", "Count Ymir, Hight Priest"),
        ] {
            let e = named(1, name, english);
            assert_eq!(label(&e, "enemy"), format!("[enemy] {name} (1) - 900 HP"));
        }
        // Words before the name: "(Tarnished) Red Bear (Boss)".
        let e = named(524210095, "Red Bear", "(Tarnished) Red Bear (Boss) (Gravesite Plain - Northern Nameless Mausoleum)");
        assert_eq!(label(&e, "boss"), "[boss] Red Bear (Tarnished) (Northern Nameless Mausoleum) (524210095) - 900 HP");
        // Another name: left out (one name per row), unless two rows would
        // read the same.
        let e = named(21201000, "Malenia, Goddess of Rot", "Malenia, Blade of Miquella");
        assert_eq!(label(&e, "boss"), "[boss] Malenia, Goddess of Rot (21201000) - 900 HP");
        let e = named(39700072, "Beastman of Farum Azula", "Azula Beastman (Dagger)");
        assert_eq!(label(&e, "boss"), "[boss] Beastman of Farum Azula (39700072) - 900 HP");
        // A game in another language: its own name only.
        let e = named(524180090, "针骑士蕾妲", "Needle Knight Leda (NPC) (Scadu Altus - Highroad Cross)");
        assert_eq!(label(&e, "NPC"), "[NPC] 针骑士蕾妲 (524180090) - 900 HP");
        assert_eq!(names_of(&e, "", None).1.as_deref(), Some("Needle Knight Leda (NPC) (Highroad Cross)"));
        // A Smithbox name: the zone it repeats goes, "(Region) - Place" is "(Place)".
        let castle = zones().iter().position(|z| z.name == "Stormveil Castle").unwrap() as u16;
        let mut e = entry(43110914, "Godrick Soldier (Stormveil Castle)", Some(1), 300);
        e.zones = Box::leak(Box::new([castle]));
        assert_eq!(label(&e, "enemy"), "[enemy] Godrick Soldier (43110914) - 300 HP - Stormveil Castle");
        let e = entry(63202082, "Wandering Noble (Gravesite Plain) - Castle Ensis", Some(1), 85);
        assert_eq!(label(&e, "enemy"), "[enemy] Wandering Noble (Castle Ensis) (63202082) - 85 HP");
        // Words that change the name are not qualifiers: another name.
        let e = named(1, "Red Bear", "Giant Red Bear");
        assert_eq!(label(&e, "enemy"), "[enemy] Red Bear (1) - 900 HP");
    }

    #[test]
    fn rows_that_would_read_the_same_keep_what_tells_them_apart() {
        let storehouse = zones().iter().position(|z| z.name == "Specimen Storehouse").unwrap() as u16;
        let zs: &'static [u16] = Box::leak(Box::new([storehouse]));
        let mut a = named(51900090, "Messmer the Impaler", "Messmer the Impaler (Boss)");
        let mut b = named(51900099, "Messmer the Impaler", "Messmer the Impaler");
        let mut c = named(51900199, "Messmer the Impaler", "Messmer the Impaler (Specimen Storehouse)");
        for e in [&mut a, &mut b, &mut c] {
            e.zones = zs;
        }
        let rows: Vec<Picked> = [&a, &b, &c].iter().map(|e| Picked { e, tag: "boss", side: Team::AsSpawned, order: 0, rank: 0 }).collect();
        let labels: Vec<String> = hits_of(&rows).into_iter().map(|h| h.label).collect();
        assert_eq!(
            labels,
            vec![
                // (Too long for the talk menu: their zones cut, fit_row.)
                "[boss] Messmer the Impaler (Boss) (51900090) - 900 HP - Specimen Storeh…",
                "[boss] Messmer the Impaler (51900099) - 900 HP - Specimen Storehouse",
                "[boss] Messmer the Impaler (Specimen Storehouse) (51900199) - 900 HP - Spe…",
            ]
        );
        // Alone, each one is short.
        assert_eq!(label(&a, "boss"), "[boss] Messmer the Impaler (51900090) - 900 HP - Specimen Storehouse");
        // Told apart only by their English names: those come back.
        let g = named(21201000, "Malenia, Goddess of Rot", "Malenia, Blade of Miquella");
        let h = named(21201100, "Malenia, Goddess of Rot", "Malenia, Goddess of Rot");
        let rows: Vec<Picked> = [&g, &h].iter().map(|e| Picked { e, tag: "boss", side: Team::AsSpawned, order: 0, rank: 0 }).collect();
        let labels: Vec<String> = hits_of(&rows).into_iter().map(|h| h.label).collect();
        assert_eq!(
            labels,
            vec![
                "[boss] Malenia, Goddess of Rot / Malenia, Blade of Miquella (21201000) - 900 HP",
                "[boss] Malenia, Goddess of Rot (21201100) - 900 HP",
            ]
        );
    }

    /// The one test that fills the shared catalogue (tests run in parallel).
    #[test]
    fn a_zone_in_the_name_is_not_repeated() {
        // "Miranda Sprout (Siofra River)" placed in "Siofra River / Nokron":
        // the zone says it.
        let mut e = entry(44810064, "Miranda Sprout (Siofra River)", Some(44810064), 119);
        assert_eq!(zones()[92].name, "Siofra River / Nokron");
        e.zones = &[92];
        assert_eq!(label(&e, "boss"), "[boss] Miranda Sprout (44810064) - 119 HP - Siofra River / Nokron");
        // "(Gael Tunnel Boss)" in Gael Tunnel: "(Boss)", said by the tag.
        let mut e = entry(49100940, "Magma Wyrm (Gael Tunnel Boss)", Some(49100940), 2968);
        assert_eq!(zones()[63].name, "Gael Tunnel");
        e.zones = &[63];
        assert_eq!(label(&e, "boss"), "[boss] Magma Wyrm (49100940) - 2968 HP - Gael Tunnel");
        assert_eq!(label(&e, "enemy"), "[enemy] Magma Wyrm (Boss) (49100940) - 2968 HP - Gael Tunnel");
        // Two rows told apart only by it keep it.
        let mut a = entry(22710064, "Crab (Siofra River)", Some(22710064), 28);
        let mut b = entry(22710065, "Crab", Some(22710065), 28);
        (a.zones, b.zones) = (&[92], &[92]);
        let rows = [Picked { e: &a, tag: "enemy", side: Team::AsSpawned, order: 0, rank: 0 }, Picked { e: &b, tag: "enemy", side: Team::AsSpawned, order: 0, rank: 0 }];
        let labels: Vec<String> = hits_of(&rows).into_iter().map(|h| h.label).collect();
        assert_eq!(
            labels,
            ["[enemy] Crab (Siofra River) (22710064) - 28 HP - Siofra River / Nokron", "[enemy] Crab (22710065) - 28 HP - Siofra River / Nokron"]
        );
        // Rows the same in every way do not get it back for nothing.
        b.name = a.name.clone();
        b.english = a.english.clone();
        let rows = [Picked { e: &a, tag: "enemy", side: Team::AsSpawned, order: 0, rank: 0 }, Picked { e: &b, tag: "enemy", side: Team::AsSpawned, order: 0, rank: 0 }];
        assert!(hits_of(&rows).iter().all(|h| h.label.starts_with("[enemy] Crab (")
            && !h.label.contains("(Siofra River)")), "{:?}", hits_of(&rows).iter().map(|h| &h.label).collect::<Vec<_>>());
    }

    #[test]
    fn only_the_tag_is_in_square_brackets() {
        // "[Boss]" of the community names reads like the rest: "(Boss)".
        let mut e = entry(63101093, "Fallingstar Beast (Scaduview) - Hinterland [Boss]", Some(63101093), 1893);
        assert_eq!(label(&e, "enemy"), "[enemy] Fallingstar Beast (Hinterland) (Boss) (63101093) - 1893 HP");
        assert_eq!(label(&e, "boss"), "[boss] Fallingstar Beast (Hinterland) (63101093) - 1893 HP");
        // "[Spirit Summon] Mimic Tear": the [spirit] tag says it.
        e = entry(100000010, "[Spirit Summon] Mimic Tear", Some(100000010), 900);
        assert_eq!(label(&e, "spirit"), "[spirit] Mimic Tear (100000010) - 900 HP");
        assert_eq!(label(&e, "enemy"), "[enemy] Mimic Tear (Spirit Summon) (100000010) - 900 HP");
        // Other marks of the community names and the game: "{" for "(", a
        // state between dashes, two spaces.
        e = entry(35600172, "Godskin Apostle {Godskin Duo)", Some(35600172), 1016);
        assert_eq!(label(&e, "boss"), "[boss] Godskin Apostle (Godskin Duo) (35600172) - 1016 HP");
        e = entry(47709910, "Gargoyle (Greatsword) -Passive Battle State-", Some(47709910), 1745);
        assert_eq!(label(&e, "enemy"), "[enemy] Gargoyle (Greatsword) (Passive Battle State) (47709910) - 1745 HP");
        e = entry(32510034, "Tree Sentinel  (Leyndell)", Some(32510034), 1745);
        assert_eq!(label(&e, "enemy"), "[enemy] Tree Sentinel (Leyndell) (32510034) - 1745 HP");
        // Hyphenated names stay whole.
        e = entry(43500000, "Demi-Human Chief", Some(43500000), 900);
        assert_eq!(label(&e, "enemy"), "[enemy] Demi-Human Chief (43500000) - 900 HP");
    }

    #[test]
    fn a_place_named_after_the_character_is_not_cut() {
        // "Lamenter (Boss) (Lamenter's Gaol)": the name is in the place, which
        // is a place, not "('s Gaol)".
        let mut e = entry(524270084, "Lamenter (Boss) (Lamenter's Gaol)", Some(524270084), 1551);
        assert_eq!(label(&e, "enemy"), "[enemy] Lamenter (Boss) (Lamenter's Gaol) (524270084) - 1551 HP");
        // Placed there: the zone says it.
        assert_eq!(zones()[105].name, "Lamenter's Gaol");
        e.zones = &[105];
        assert_eq!(label(&e, "boss"), "[boss] Lamenter (524270084) - 1551 HP - Lamenter's Gaol");
        // Inside a longer word or before "'s", the name is not taken out
        // either; as whole words it still is.
        let e = named(10003000, "Rat", "Rat (Rats' Nest) (Ratking)");
        assert_eq!(label(&e, "enemy"), "[enemy] Rat (Rats' Nest) (Ratking) (10003000) - 900 HP");
        let e = named(10004000, "Malenia", "Malenia (Malenia's Ghost)");
        assert_eq!(label(&e, "enemy"), "[enemy] Malenia (Malenia's Ghost) (10004000) - 900 HP");
        let e = named(10005000, "Rennala", "Rennala (Rennala phase 2)");
        assert_eq!(label(&e, "boss"), "[boss] Rennala (phase 2) (10005000) - 900 HP");
    }

    #[test]
    fn spawned_page_and_search_use_both_names() {
        let mut rows = vec![
            entry(71000950, "Ancient Hero of Zamor (Mountaintops of the Giants) - Giant-Conquering Hero's Grave [Boss]", Some(71000950), 900),
            named(39700072, "Beastman of Farum Azula", "Azula Beastman"),
            named(524180090, "针骑士蕾妲", "Needle Knight Leda (NPC)"),
        ];
        rows.sort_by_key(|e| e.id);
        mark_useful(&mut rows);
        let before = std::mem::replace(&mut *CATALOG.lock().unwrap(), rows);
        let short = short_name(71000950);
        let others = (other_name(71000950), other_name(39700072), other_name(524180090));
        let find = |q: &str| -> Vec<(u32, String)> {
            search(q, 20, Filter { all: true, ..Default::default() }).0.into_iter().map(|h| (h.id, h.label)).collect()
        };
        let (by_english, by_name, by_id) = (find("azula beastman"), find("needle knight"), find("524180090"));
        *CATALOG.lock().unwrap() = before;
        // A spawned character's rows: its short name; its page: the other name.
        assert_eq!(short.as_deref(), Some("Ancient Hero of Zamor (Giant-Conquering Hero's Grave) (Boss)"));
        // ("Azula Beastman" says nothing "Beastman of Farum Azula" does not.)
        assert_eq!(others, (None, None, Some("Needle Knight Leda (NPC)".to_string())));
        // The search finds a row by the name it does not show.
        assert_eq!(by_english, vec![(39700072, "[enemy] Beastman of Farum Azula (39700072) - 900 HP".to_string())]);
        assert_eq!(by_name, vec![(524180090, "[enemy] 针骑士蕾妲 (524180090) - 900 HP".to_string())]);
        assert_eq!(by_id.len(), 1);
    }
}
