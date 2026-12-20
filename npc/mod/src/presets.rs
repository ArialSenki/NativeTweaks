//! Favourite characters and named presets, each in its own file next to
//! NpcSpawner.ini:
//!   NpcSpawner-favorites.ini  one per line: `NpcParamId [ThinkId] ; name`
//!   NpcSpawner-presets.ini    `[name]` sections with the spawn keys of the INI
//! Pure code (unit-tested) except `load` / `save`.

use std::sync::Mutex;

use crate::config::Config;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Favorite {
    pub id: u32,
    /// AI to spawn with (0 = the id's own).
    pub think: u32,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Preset {
    pub name: String,
    pub cfg: Config,
}

/// Most of each list (the talk menu shows a page of each).
pub const MAX_FAVORITES: usize = 40;
pub const MAX_PRESETS: usize = 30;

static FAVORITES: Mutex<Vec<Favorite>> = Mutex::new(Vec::new());
static PRESETS: Mutex<Vec<Preset>> = Mutex::new(Vec::new());

/// The spawn settings a preset keeps (the rest stays as it is).
pub fn apply_spawn(to: &mut Config, from: &Config) {
    to.npc_param_id = from.npc_param_id;
    to.chr_id = from.chr_id;
    to.think_id = from.think_id;
    to.chara_init_id = from.chara_init_id;
    to.count = from.count;
    to.distance = from.distance;
    to.placement = from.placement;
    to.formation = from.formation;
    to.face_player = from.face_player;
    to.ai = from.ai;
    to.team = from.team;
    to.neutral_team = from.neutral_team;
    to.hp_percent = from.hp_percent;
    to.max_hp = from.max_hp;
    to.infinite_hp = from.infinite_hp;
    to.invulnerable = from.invulnerable;
    to.damage_taken = from.damage_taken;
    to.boss_bar = from.boss_bar;
    to.scaling = from.scaling;
    to.size = from.size;
    to.group = from.group;
    to.fight = from.fight;
}

/// The INI lines of a preset: the spawn keys of Config::to_ini.
fn preset_lines(cfg: &Config) -> String {
    const KEYS: [&str; 23] = [
        "npcparamid", "chrid", "thinkid", "charainitid", "count", "distance", "placement", "formation",
        "faceplayer", "ai", "team", "neutralteam", "hppercent", "maxhp", "infinitehp", "invulnerable",
        "damagetaken", "bossbar", "spawnedbodiesstay", "scaling", "size", "group", "fight",
    ];
    cfg.to_ini()
        .lines()
        .filter(|l| {
            let k = l.split('=').next().unwrap_or("").trim().to_ascii_lowercase();
            !l.trim_start().starts_with(';') && l.contains('=') && KEYS.contains(&k.as_str())
        })
        .map(|l| format!("{l}\n"))
        .collect()
}

pub fn presets_to_text(presets: &[Preset]) -> String {
    let mut s = String::from(
        "; NPC Spawner presets: one [section] per preset, with the spawn keys of NpcSpawner.ini.\n\
         ; Written by the talk menu (Choose what to spawn > Presets); it can be edited by hand.\n",
    );
    for p in presets {
        s.push_str(&format!("\n[{}]\n{}", p.name.replace(['[', ']', '\n', '\r'], " "), preset_lines(&p.cfg)));
    }
    s
}

pub fn presets_from_text(text: &str) -> Vec<Preset> {
    let mut out = Vec::new();
    let mut name: Option<String> = None;
    let mut body = String::new();
    let flush = |name: &mut Option<String>, body: &mut String, out: &mut Vec<Preset>| {
        if let Some(n) = name.take() {
            let (cfg, _) = Config::parse(body);
            out.push(Preset { name: n, cfg });
        }
        body.clear();
    };
    for line in text.lines() {
        let t = line.trim();
        if t.starts_with('[') && t.ends_with(']') && t.len() > 2 {
            flush(&mut name, &mut body, &mut out);
            name = Some(t[1..t.len() - 1].trim().to_string());
        } else if name.is_some() {
            body.push_str(line);
            body.push('\n');
        }
    }
    flush(&mut name, &mut body, &mut out);
    out.truncate(MAX_PRESETS);
    out
}

pub fn favorites_to_text(favs: &[Favorite], name: &dyn Fn(u32) -> String) -> String {
    let mut s = String::from(
        "; NPC Spawner favourites: one per line, NpcParamId and optionally the ThinkId (AI) to spawn with.\n\
         ; Written by the talk menu (Choose what to spawn > Favourites); it can be edited by hand.\n",
    );
    for f in favs {
        if f.think > 0 {
            s.push_str(&format!("{} {} ; {}\n", f.id, f.think, name(f.id)));
        } else {
            s.push_str(&format!("{} ; {}\n", f.id, name(f.id)));
        }
    }
    s
}

pub fn favorites_from_text(text: &str) -> Vec<Favorite> {
    let mut out: Vec<Favorite> = Vec::new();
    for line in text.lines() {
        let line = line.split(';').next().unwrap_or("").trim();
        let mut it = line.split_whitespace();
        let Some(id) = it.next().and_then(|v| v.parse::<u32>().ok()).filter(|v| *v > 0) else { continue };
        let think = it.next().and_then(|v| v.parse::<u32>().ok()).unwrap_or(0);
        if !out.iter().any(|f| f.id == id) {
            out.push(Favorite { id, think });
        }
    }
    out.truncate(MAX_FAVORITES);
    out
}

/// A preset's default name: what, how many, side and AI.
pub fn auto_name(cfg: &Config, what: &str) -> String {
    let ai = match cfg.ai {
        crate::config::AiMode::Active => "active",
        crate::config::AiMode::Paused => "paused",
        crate::config::AiMode::Still => "still",
    };
    format!("{}{what}, {}, AI {ai}", if cfg.count > 1 { format!("{} x ", cfg.count) } else { String::new() }, cfg.team.name())
}

// ---- the lists in use (files next to NpcSpawner.ini)

fn file(name: &str) -> Option<std::path::PathBuf> {
    crate::dll_dir().map(|d| d.join(name))
}

/// Reads both files (once, at start-up).
pub fn load() {
    if let Some(text) = file("NpcSpawner-favorites.ini").and_then(|p| std::fs::read_to_string(p).ok()) {
        *FAVORITES.lock().unwrap_or_else(|e| e.into_inner()) = favorites_from_text(&text);
    }
    if let Some(text) = file("NpcSpawner-presets.ini").and_then(|p| std::fs::read_to_string(p).ok()) {
        *PRESETS.lock().unwrap_or_else(|e| e.into_inner()) = presets_from_text(&text);
    }
}

fn save_favorites(favs: &[Favorite]) {
    if let Some(p) = file("NpcSpawner-favorites.ini") {
        let text = favorites_to_text(favs, &|id| crate::describe_id_pub(id));
        if let Err(e) = std::fs::write(p, text) {
            crate::log(format!("could not save the favourites: {e}"));
        }
    }
}

fn save_presets(presets: &[Preset]) {
    if let Some(p) = file("NpcSpawner-presets.ini") {
        if let Err(e) = std::fs::write(p, presets_to_text(presets)) {
            crate::log(format!("could not save the presets: {e}"));
        }
    }
}

pub fn favorites() -> Vec<Favorite> {
    FAVORITES.lock().unwrap_or_else(|e| e.into_inner()).clone()
}

pub fn is_favorite(id: u32) -> bool {
    FAVORITES.lock().unwrap_or_else(|e| e.into_inner()).iter().any(|f| f.id == id)
}

/// Adds the character to the favourites, or removes it. True when added.
pub fn toggle_favorite(id: u32, think: u32) -> bool {
    let mut favs = FAVORITES.lock().unwrap_or_else(|e| e.into_inner());
    let added = if let Some(i) = favs.iter().position(|f| f.id == id) {
        favs.remove(i);
        false
    } else {
        if favs.len() >= MAX_FAVORITES {
            favs.remove(0);
        }
        favs.push(Favorite { id, think });
        true
    };
    save_favorites(&favs);
    added
}

pub fn presets() -> Vec<Preset> {
    PRESETS.lock().unwrap_or_else(|e| e.into_inner()).clone()
}

/// Saves `cfg` as a preset (a preset with the same name is replaced).
pub fn add_preset(name: String, cfg: Config) {
    let mut ps = PRESETS.lock().unwrap_or_else(|e| e.into_inner());
    ps.retain(|p| p.name != name);
    if ps.len() >= MAX_PRESETS {
        ps.remove(0);
    }
    ps.push(Preset { name, cfg });
    save_presets(&ps);
}

pub fn delete_preset(i: usize) -> Option<String> {
    let mut ps = PRESETS.lock().unwrap_or_else(|e| e.into_inner());
    let removed = (i < ps.len()).then(|| ps.remove(i).name);
    save_presets(&ps);
    removed
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::config::{AiMode, Placement, Team};

    #[test]
    fn presets_round_trip() {
        let mut a = Config::default();
        a.npc_param_id = 21000830;
        a.think_id = 21000030;
        a.count = 3;
        a.placement = Placement::Random;
        a.team = Team::Ally;
        a.ai = AiMode::Still;
        a.hp_percent = 50;
        a.invulnerable = true;
        a.damage_taken = 25;
        a.size = 150;
        a.group = 2;
        a.fight = crate::config::Fight::AWithYou;
        let b = Config { npc_param_id: 46604142, ..Config::default() };
        let list = vec![Preset { name: "Black Knife x3".into(), cfg: a }, Preset { name: "Dragon".into(), cfg: b }];
        let back = presets_from_text(&presets_to_text(&list));
        assert_eq!(back.len(), 2);
        assert_eq!(back[0].name, "Black Knife x3");
        let mut c = Config::default();
        apply_spawn(&mut c, &back[0].cfg);
        let mut want = Config::default();
        apply_spawn(&mut want, &a);
        assert_eq!(c, want);
        assert_eq!(back[1].cfg.npc_param_id, 46604142);
    }

    #[test]
    fn favorites_round_trip() {
        let favs = vec![Favorite { id: 21000830, think: 21000030 }, Favorite { id: 46604142, think: 0 }];
        let text = favorites_to_text(&favs, &|id| format!("npc {id}"));
        assert_eq!(favorites_from_text(&text), favs);
        // Duplicates and junk lines are skipped.
        assert_eq!(favorites_from_text("5\n5 7\nabc\n0\n"), vec![Favorite { id: 5, think: 0 }]);
    }
}
